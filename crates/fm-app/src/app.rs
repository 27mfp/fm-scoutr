//! The window: the save list, the import progress and the players table.
//!
//! Everything that can take longer than a frame — reading saves, importing one, decoding the
//! player rows — runs on its own thread and reports back through one channel that a single
//! gpui task drains. That keeps the import's minute off the UI thread without moving any reader
//! or store logic into the app. Filtering runs on the UI thread because it is one FTS5 query
//! and one pass over the rows already in memory.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Instant, SystemTime};

use fm_core::SaveInfo;
use fm_core::backup::{self, Backup};
use fm_store::{
    CatalogRow, CatalogTable, PlayerRow, Progress, Snapshot, View as CatalogView,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, IntoElement, KeyBinding, Render,
    SharedString, Subscription, WeakEntity, Window, div, prelude::*, px, relative,
};
use gpui_component::input::InputState;
use gpui_component::table::Table;
use gpui_component::{
    ActiveTheme, Disableable, Sizable, button::Button, button::ButtonVariants, h_flex, v_flex,
};

#[cfg(test)]
mod ui_tests;

use crate::catalog_table::{self, CatalogTableState};
use crate::compare_view::{self, CompareRead, KeysState, PairState, Picker};
use crate::filters::{FilterFields, PlayerFilter, PlayerView, csv_line, CSV_HEADER, slug};
use crate::labels;
use crate::players_table::{self, PlayerTableState};
use crate::saves::{self, SaveEntry};
use crate::saves_list::{self, Group};
use crate::saves_view::{self, SavesView};
use crate::squad_view;
use crate::tables_view::{self, TableState, TablesView};

/// How often the window looks for work finished on another thread. Fast enough that each
/// imported table's progress line appears as it lands, cheap enough to cost nothing while idle.
/// How often the save folders are stamped, which is cheap enough to do while a reader works and
/// short enough that a save written in the game shows up while they are still looking at the window.
const WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(3);

const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(40);

/// The upper bound on uids an FTS5 name search may return; a snapshot holds well under this.
const MAX_SEARCH_MATCHES: u32 = 200_000;

/// What a worker thread reports to the window.
enum Worker {
    Save(SaveEntry),
    SavesDone { count: usize, ms: f64 },
    Snapshots(Vec<Snapshot>),
    SnapshotsFailed(String),
    Import(Progress),
    Imported(Snapshot),
    ImportFailed(String),
    Players {
        save_id: i64,
        rows: Vec<PlayerRow>,
        ms: f64,
    },
    PlayersFailed {
        save_id: i64,
        error: String,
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
    SaveList(Vec<SaveEntry>),
    /// The squad of the club the save's human manager runs, read out of the save file.
    Squad {
        save: PathBuf,
        club: Option<String>,
        rows: Vec<squad_view::SquadRow>,
        summary: String,
        ms: f64,
    },
    SquadFailed {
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
}

/// The table the window is showing. The two catalog views read the store's browsable rows; the
/// players view keeps its own decoded rows because it filters on more than a name, and the saves
/// view lists copies of the save rather than rows of any kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Players,
    Catalog(CatalogView),
    Compare,
    Saves,
    Tables,
    Squad,
}

impl View {
    /// The switcher's label, and the heading above the table.
    fn label(self) -> &'static str {
        match self {
            View::Players => "Players",
            View::Catalog(CatalogView::Clubs) => "Clubs",
            View::Catalog(CatalogView::Staff) => "Staff",
            View::Compare => "Compare",
            View::Saves => "Saves",
            View::Tables => "Tables",
            View::Squad => "Squad",
        }
    }

    /// What the table's rows are called, one per row: for counts and empty messages.
    fn noun(self) -> &'static str {
        match self {
            View::Players => "players",
            View::Catalog(CatalogView::Clubs) => "clubs",
            View::Catalog(CatalogView::Staff) => "staff",
            View::Compare => "tables",
            View::Saves => "backups",
            View::Tables => "rows",
            View::Squad => "squad players",
        }
    }

    /// The same word for a single row, which the table's empty message needs.
    fn row_noun(self) -> &'static str {
        match self {
            View::Players => "player",
            View::Catalog(CatalogView::Clubs) => "club",
            View::Catalog(CatalogView::Staff) => "staff",
            View::Compare => "table",
            View::Saves => "backup",
            View::Tables => "row",
            View::Squad => "player",
        }
    }

    /// The export's file-name suffix.
    fn slug(self) -> &'static str {
        match self {
            View::Players => "players",
            View::Catalog(CatalogView::Clubs) => "clubs",
            View::Catalog(CatalogView::Staff) => "staff",
            View::Compare => "compare",
            View::Saves => "saves",
            View::Tables => "tables",
            View::Squad => "squad",
        }
    }

    /// The views a reader can pick, in the order the switcher lists them.
    const ALL: [View; 7] = [
        View::Players,
        View::Catalog(CatalogView::Clubs),
        View::Catalog(CatalogView::Staff),
        View::Compare,
        View::Saves,
        View::Tables,
        View::Squad,
    ];
}

struct ImportState {
    completed: usize,
    total: usize,
    table: String,
    rows: usize,
    lines: Vec<String>,
    error: Option<String>,
}

enum LoadState {
    Empty,
    Loading,
    Ready { save_id: i64, ms: f64 },
    Failed(String),
}

/// The filter inputs, created once with the window so their focus and edit history survive
/// redraws.
struct Inputs {
    search: Entity<InputState>,
    club: Entity<InputState>,
    position: Entity<InputState>,
    ca_min: Entity<InputState>,
    ca_max: Entity<InputState>,
    pa_min: Entity<InputState>,
    pa_max: Entity<InputState>,
}

impl Inputs {
    fn new(window: &mut Window, cx: &mut Context<FmScout>) -> Self {
        Self {
            search: cx.new(|cx| InputState::new(window, cx).placeholder("Name, FTS5")),
            club: cx.new(|cx| InputState::new(window, cx).placeholder("Any club")),
            position: cx.new(|cx| InputState::new(window, cx).placeholder("ST, DC…")),
            ca_min: cx.new(|cx| InputState::new(window, cx).placeholder("min")),
            ca_max: cx.new(|cx| InputState::new(window, cx).placeholder("max")),
            pa_min: cx.new(|cx| InputState::new(window, cx).placeholder("min")),
            pa_max: cx.new(|cx| InputState::new(window, cx).placeholder("max")),
        }
    }

    fn states(&self) -> [&Entity<InputState>; 7] {
        [
            &self.search,
            &self.club,
            &self.position,
            &self.ca_min,
            &self.ca_max,
            &self.pa_min,
            &self.pa_max,
        ]
    }

    fn texts(&self, cx: &App) -> [String; 7] {
        self.states().map(|state| state.read(cx).value().to_string())
    }
}

pub struct FmScout {
    started: Instant,
    catalog_path: PathBuf,
    catalog_error: Option<String>,
    saves: Vec<SaveEntry>,
    scanning: bool,
    /// The careers whose saves are folded away, by the name their containers carry.
    collapsed: HashSet<String>,
    snapshots: Vec<Snapshot>,
    selected: Option<usize>,
    import: Option<ImportState>,
    view: View,
    players: Rc<Vec<PlayerView>>,
    visible: Rc<Vec<u32>>,
    table: Option<Entity<PlayerTableState>>,
    players_state: LoadState,
    loaded_for: Option<i64>,
    catalog_rows: Rc<Vec<CatalogRow>>,
    catalog_visible: Rc<Vec<u32>>,
    catalog_table: Option<Entity<CatalogTableState>>,
    catalog_state: LoadState,
    catalog_headers: &'static [&'static str],
    catalog_loaded: Option<(i64, CatalogView)>,
    catalog_search_error: Option<String>,
    compare: compare_view::CompareView,
    squad: squad_view::SquadView,
    saves_pane: SavesView,
    tables: TablesView,
    inputs: Inputs,
    filter: PlayerFilter,
    filter_error: Option<String>,
    search_error: Option<String>,
    export: Option<Result<String, String>>,
    events: Receiver<Worker>,
    sender: Sender<Worker>,
    _subscriptions: Vec<Subscription>,
}

impl FmScout {
    pub fn new(
        catalog_path: PathBuf,
        started: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (sender, events) = mpsc::channel();
        let inputs = Inputs::new(window, cx);
        let subscriptions = inputs
            .states()
            .into_iter()
            .map(|state| {
                cx.subscribe(state, |this, _, event: &gpui_component::input::InputEvent, cx| {
                    if matches!(event, gpui_component::input::InputEvent::Change) {
                        this.refilter(cx);
                    }
                })
            })
            .collect();
        let mut this = Self {
            started,
            catalog_path,
            catalog_error: None,
            saves: Vec::new(),
            scanning: true,
            collapsed: HashSet::new(),
            snapshots: Vec::new(),
            selected: None,
            import: None,
            view: View::Players,
            players: Rc::new(Vec::new()),
            visible: Rc::new(Vec::new()),
            table: None,
            players_state: LoadState::Empty,
            loaded_for: None,
            catalog_rows: Rc::new(Vec::new()),
            catalog_visible: Rc::new(Vec::new()),
            catalog_table: None,
            catalog_state: LoadState::Empty,
            catalog_headers: &[],
            catalog_loaded: None,
            catalog_search_error: None,
            compare: compare_view::CompareView::new(),
            squad: squad_view::SquadView::new(),
            saves_pane: SavesView::new(),
            tables: TablesView::new(),
            inputs,
            filter: PlayerFilter::default(),
            filter_error: None,
            search_error: None,
            export: None,
            events,
            sender,
            _subscriptions: subscriptions,
        };
        this.start_snapshots_scan();
        this.start_save_scan();
        this.start_save_watch();
        this.start_polling(cx);
        this
    }

    /// Read the catalog's committed snapshots off the UI thread. A missing catalog file is not
    /// an error: it only means nothing has been imported yet.
    fn start_snapshots_scan(&mut self) {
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
                println!("fm-scout: catalog left as written: {error}");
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

    fn start_save_scan(&mut self) {
        let sender = self.sender.clone();
        let started = self.started;
        thread::spawn(move || {
            saves::log_roots();
            let count = saves::discover(|entry| {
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
    fn start_save_watch(&self) {
        let sender = self.sender.clone();
        thread::spawn(move || {
            let mut known = saves::stamps();
            loop {
                thread::sleep(WATCH_INTERVAL);
                let found = saves::stamps();
                if !saves::stamps_differ(&known, &found) {
                    continue;
                }
                known = found;
                let mut entries = Vec::new();
                saves::discover(|entry| entries.push(entry));
                if sender.send(Worker::SaveList(entries)).is_err() {
                    break;
                }
            }
        });
    }

    /// Drain worker events every poll interval for as long as the window exists.
    fn start_polling(&self, cx: &mut Context<Self>) {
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

    fn apply(&mut self, events: Vec<Worker>, cx: &mut Context<Self>) {
        for event in events {
            match event {
                Worker::Save(entry) => {
                    if self.saves.is_empty() {
                        println!(
                            "fm-scout: first save listed {:.1} ms after launch: {}",
                            self.started.elapsed().as_secs_f64() * 1000.0,
                            saves::describe(&entry)
                        );
                    }
                    self.saves.push(entry);
                }
                Worker::SaveList(entries) => {
                    // The selection follows its file: a save that is still there stays selected
                    // even if the list around it was reordered or grew.
                    let selected = self.selected_entry().map(|entry| entry.path.clone());
                    println!(
                        "fm-scout: save folders changed: {} saves{}",
                        entries.len(),
                        selected
                            .as_ref()
                            .map(|path| format!(", holding the selection {}", path.display()))
                            .unwrap_or_default()
                    );
                    self.saves = entries;
                    self.selected = selected
                        .and_then(|path| self.saves.iter().position(|entry| entry.path == path))
                        .or_else(|| (!self.saves.is_empty()).then_some(0));
                    self.refresh_save_time();
                    self.load_selected_snapshot();
                    self.start_tables(cx);
                    self.start_squad(cx);
                    cx.notify();
                }
                Worker::SavesDone { count, ms } => {
                    self.scanning = false;
                    println!(
                        "fm-scout: save list ready {:.1} ms after launch ({count} saves; discovery took {ms:.1} ms)",
                        self.started.elapsed().as_secs_f64() * 1000.0
                    );
                    if self.selected.is_none() {
                        self.select(0, cx);
                    }
                }
                Worker::Snapshots(snapshots) => {
                    self.snapshots = snapshots;
                    if self.selected.is_some() {
                        self.load_selected_snapshot();
                        // A prune can delete the snapshot a browsable view is showing, which
                        // arrives here as a snapshot list it is no longer in.
                        self.load_catalog_rows();
                    }
                    self.start_compare(cx);
                    self.start_squad(cx);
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
                            progress.completed, progress.total, progress.table, progress.rows,
                            progress.seconds
                        ));
                        if import.lines.len() > 8 {
                            import.lines.remove(0);
                        }
                    }
                }
                Worker::Imported(snapshot) => {
                    println!(
                        "fm-scout: imported {} as snapshot {} {:.1} ms after launch",
                        snapshot.save_name,
                        snapshot.id,
                        self.started.elapsed().as_secs_f64() * 1000.0
                    );
                    self.import = None;
                    self.catalog_error = None;
                    self.snapshots.retain(|known| known.id != snapshot.id);
                    self.snapshots.push(snapshot);
                    // The file can have been written while the import ran, which is a re-import
                    // the identity area should say is due again.
                    self.refresh_save_time();
                    self.load_selected_snapshot();
                    self.start_compare(cx);
                    self.start_squad(cx);
                }
                Worker::ImportFailed(error) => {
                    println!("fm-scout: import failed: {error}");
                    if let Some(import) = self.import.as_mut() {
                        import.error = Some(error);
                    }
                }
                Worker::Players { save_id, rows, ms } => {
                    if Some(save_id) == self.selected_snapshot_id() {
                        println!(
                            "fm-scout: {} player rows read from snapshot {save_id} in {ms:.0} ms",
                            rows.len()
                        );
                        self.players = Rc::new(rows.into_iter().map(PlayerView::new).collect());
                        self.table = None;
                        self.players_state = LoadState::Ready { save_id, ms };
                        self.refilter(cx);
                    }
                }
                Worker::PlayersFailed { save_id, error } => {
                    println!("fm-scout: reading snapshot {save_id} failed: {error}");
                    if Some(save_id) == self.selected_snapshot_id() {
                        self.players_state = LoadState::Failed(error);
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
                            "fm-scout: {} rows of {} read from snapshot {save_id} in {ms:.0} ms",
                            table.rows.len(),
                            view
                        );
                        self.catalog_headers = table.headers;
                        self.catalog_rows = Rc::new(table.rows);
                        self.catalog_table = None;
                        self.catalog_state = LoadState::Ready { save_id, ms };
                        self.refilter(cx);
                    }
                }
                Worker::CatalogRowsFailed {
                    view,
                    save_id,
                    error,
                } => {
                    println!("fm-scout: reading {view} of snapshot {save_id} failed: {error}");
                    if Some(save_id) == self.selected_snapshot_id()
                        && self.catalog_loaded == Some((save_id, view))
                    {
                        self.catalog_state = LoadState::Failed(error);
                    }
                }
                Worker::Compared { old, new, read, ms } => {
                    match &read {
                        CompareRead::Tables(diff) => println!(
                            "fm-scout: compared snapshots {old} and {new} in {ms:.0} ms: {} tables differ",
                            compare_view::changed_tables(diff)
                        ),
                        CompareRead::Keys { table, rows } => println!(
                            "fm-scout: {} differing {table} keys of snapshots {old} and {new} read in {ms:.0} ms",
                            rows.len()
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
                            "fm-scout: reading the differing {table} keys of snapshots {old} and {new} failed: {error}"
                        ),
                        None => println!(
                            "fm-scout: comparing snapshots {old} and {new} failed: {error}"
                        ),
                    }
                    self.compare.failed(old, new, table, error);
                }
                Worker::Squad {
                    save,
                    club,
                    rows,
                    summary,
                    ms,
                } => {
                    println!(
                        "fm-scout: read {} players of {} from {} in {ms:.0} ms: {summary}",
                        rows.len(),
                        club.as_deref().unwrap_or("no named club"),
                        save.display()
                    );
                    self.squad.finish(&save, club, rows, summary);
                }
                Worker::SquadFailed { save, error } => {
                    println!(
                        "fm-scout: reading the squad from {} failed: {error}",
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
                        "fm-scout: read {table} from {} in {ms:.0} ms: {summary}",
                        save.display()
                    );
                    self.tables.finish(&save, table, season, rows, summary);
                }
                Worker::Seasons { save, years, ms } => {
                    println!(
                        "fm-scout: {} seasons of {} from {} in {ms:.0} ms: {years:?}",
                        years.len(),
                        tables_view::SEASON_TABLE,
                        save.display()
                    );
                    self.tables.take_seasons(&save, years);
                }
                Worker::TableFailed { save, table, error } => {
                    println!(
                        "fm-scout: reading {table} from {} failed: {error}",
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
                    println!("fm-scout: {line}");
                    // The folder gained a copy and may have lost its oldest, so it is read
                    // again rather than guessed at from the run's own report.
                    self.read_backup_folder(cx);
                }
                Worker::BackupFailed { save, error } => {
                    let line = self.saves_pane.backup_failed(&save, error);
                    println!("fm-scout: {line}");
                }
                Worker::Restored { save, backup, ms } => {
                    let line = self.saves_pane.restored(&save, &backup, ms);
                    println!("fm-scout: {line}");
                }
                Worker::RestoreFailed {
                    save,
                    backup,
                    error,
                } => {
                    let line = self.saves_pane.restore_failed(&save, &backup, error);
                    println!("fm-scout: {line}");
                }
                Worker::Pruned {
                    snapshots,
                    before,
                    after,
                    ms,
                } => {
                    let line = self.saves_pane.pruned(snapshots, before, after, ms);
                    println!("fm-scout: {line}");
                    // A pruned snapshot changes which save the views can load, so the catalog's
                    // list is read again; that arm re-picks Compare's pair as well.
                    self.start_snapshots_scan();
                }
                Worker::PruneFailed(error) => {
                    let line = self.saves_pane.prune_failed(error);
                    println!("fm-scout: {line}");
                }
            }
        }
        cx.notify();
    }

    fn selected_entry(&self) -> Option<&SaveEntry> {
        self.selected.and_then(|index| self.saves.get(index))
    }

    fn selected_snapshot(&self) -> Option<&Snapshot> {
        let id = self.selected_snapshot_id()?;
        self.snapshots.iter().find(|snapshot| snapshot.id == id)
    }

    fn selected_snapshot_id(&self) -> Option<i64> {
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
    fn refresh_save_time(&mut self) {
        let Some(index) = self.selected else {
            return;
        };
        let Some(entry) = self.saves.get_mut(index) else {
            return;
        };
        entry.modified = saves::file_time(&entry.path);
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.saves.get(index).is_none() {
            return;
        }
        self.selected = Some(index);
        self.refresh_save_time();
        if let Some(entry) = self.saves.get(index) {
            // The identity read's cost, which the identity area no longer shows.
            println!(
                "fm-scout: showing {} · identity read in {:.1} ms",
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
        cx.notify();
    }

    fn clear_players(&mut self) {
        self.players = Rc::new(Vec::new());
        self.visible = Rc::new(Vec::new());
        self.table = None;
        self.players_state = LoadState::Empty;
        self.loaded_for = None;
        self.export = None;
    }

    /// Follow the selection into the catalog: load the snapshot the selected save was imported
    /// as, or say there is none.
    fn load_selected_snapshot(&mut self) {
        let Some(save_id) = self.selected_snapshot_id() else {
            self.clear_players();
            self.clear_catalog();
            return;
        };
        if self.loaded_for == Some(save_id) {
            return;
        }
        self.clear_players();
        self.loaded_for = Some(save_id);
        self.players_state = LoadState::Loading;
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let event = match fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| catalog.players(save_id))
            {
                Ok(rows) => Worker::Players {
                    save_id,
                    rows,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::PlayersFailed {
                    save_id,
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
    }

    /// Drop the browsable rows, so a view can never show another save's clubs or staff.
    fn clear_catalog(&mut self) {
        self.catalog_rows = Rc::new(Vec::new());
        self.catalog_visible = Rc::new(Vec::new());
        self.catalog_table = None;
        self.catalog_state = LoadState::Empty;
        self.catalog_headers = &[];
        self.catalog_loaded = None;
        self.catalog_search_error = None;
    }

    /// Switch the table under the identity. A catalog view reads its rows on first sight, and
    /// keeps them when the reader switches back and forth.
    fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        if self.view == view {
            return;
        }
        self.view = view;
        self.export = None;
        self.load_catalog_rows();
        self.start_compare(cx);
        self.start_squad(cx);
        self.start_saves(cx);
        self.start_tables(cx);
        self.refilter(cx);
        cx.notify();
    }

    /// Read the selected save's clubs or staff off the UI thread, once per save and view.
    fn load_catalog_rows(&mut self) {
        let View::Catalog(view) = self.view else {
            return;
        };
        let Some(save_id) = self.selected_snapshot_id() else {
            self.clear_catalog();
            return;
        };
        if self.catalog_loaded == Some((save_id, view)) {
            return;
        }
        self.clear_catalog();
        self.catalog_loaded = Some((save_id, view));
        self.catalog_state = LoadState::Loading;
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let event = match fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| view.read(&catalog, save_id))
            {
                Ok(table) => Worker::CatalogRows {
                    view,
                    save_id,
                    table,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::CatalogRowsFailed {
                    view,
                    save_id,
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
    }

    /// Read the pair the Compare tab shows off the UI thread, once per pair. Only that tab
    /// reads comparisons, so a caller never has to look at the view first.
    fn start_compare(&mut self, cx: &mut Context<Self>) {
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
    fn start_compare_keys(&mut self, table: &'static str, cx: &mut Context<Self>) {
        let Some((old, new)) = self.compare.select_table(table) else {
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
                    read: CompareRead::Keys { table, rows },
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
    fn step_compare(&mut self, picker: Picker, delta: i32, cx: &mut Context<Self>) {
        if self.compare.step(&self.snapshots, picker, delta) {
            self.start_compare(cx);
        } else {
            cx.notify();
        }
    }

    /// The snapshots a prune would delete, counted by the store. The catalog is opened read-only
    /// so a mistyped path cannot be made into an empty catalog by counting it.
    fn prunable(&self) -> Result<Vec<Snapshot>, String> {
        fm_store::Catalog::open_read_only(&self.catalog_path)
            .and_then(|catalog| catalog.prunable(saves_view::PRUNE_KEEP, None))
            .map_err(|error| error.to_string())
    }

    /// Point the Saves pane at the selected save. Leaving the tab and coming back keeps what was
    /// read; selecting another save re-reads it.
    fn start_saves(&mut self, cx: &mut Context<Self>) {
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
    fn read_backup_folder(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let save = entry.path.clone();
        let root = backup::root();
        let listing = backup::list_save(&save, &root).map_err(|error| error.to_string());
        self.saves_pane.folder(listing, &root);
        cx.notify();
    }

    /// Point the Tables pane at the selected save and read the table its picker marks, out of
    /// the save file itself. Decoding a big table costs a second and the history table several,
    /// so the read always runs on a worker and the pane keeps its rows between visits.
    fn start_tables(&mut self, cx: &mut Context<Self>) {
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

    /// Read the squad of the club the save's human manager runs, off the UI thread.
    ///
    /// Two reads, both from the save file: `managed-clubs` names the club (one row), and
    /// `players::read_club` writes that club's rows and nobody else's. The decode is what the
    /// players table pays either way; writing 107 lines instead of 77,205 is what the club
    /// filter buys.
    fn start_squad(&mut self, cx: &mut Context<Self>) {
        if self.view != View::Squad {
            return;
        }
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let save = entry.path.clone();
        if !self.squad.begin(&save) {
            return;
        }
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let read = fm_core::Container::open(&save).and_then(|container| {
                let info = SaveInfo::read(&container)?;
                let named = fm_core::tables::read_limited(&container, &info, "managed-clubs", 1)?;
                let club = named
                    .as_ref()
                    .and_then(|read| read.rows.first())
                    .and_then(|row| squad_view::club(row));
                let Some((club_uid, club_name)) = club else {
                    return Ok((None, Vec::new(), String::new()));
                };
                let started = Instant::now();
                let json = fm_core::players::read_club(&container, &info, club_uid)?;
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                let rows = squad_view::rows(&json);
                let summary = format!(
                    "{} players of club {club_uid}, read out of the save in {ms:.0} ms",
                    rows.len()
                );
                Ok((Some(club_name), rows, summary))
            });
            let event = match read {
                Ok((club, rows, summary)) => Worker::Squad {
                    save,
                    club,
                    rows,
                    summary,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                },
                Err(error) => Worker::SquadFailed {
                    save,
                    error: error.to_string(),
                },
            };
            let _ = sender.send(event);
        });
        cx.notify();
    }

    /// Read one table of one save, capped at the rows the pane can show and narrowed to the
    /// season the pane picked where the table carries one.
    fn read_table(&mut self, table: &'static str, save: &Path, cx: &mut Context<Self>) {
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
            let read = fm_core::Container::open(&save).and_then(|container| {
                let info = SaveInfo::read(&container)?;
                if walk {
                    let walking = Instant::now();
                    let years = fm_core::tables::seasons(&container, &info, table);
                    let ms = walking.elapsed().as_secs_f64() * 1000.0;
                    let years = match years {
                        Ok(years) => years,
                        Err(error) => {
                            println!(
                                "fm-scout: walking the seasons of {} failed: {error}",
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
                fm_core::tables::read_filtered(
                    &container,
                    &info,
                    table,
                    season,
                    tables_view::ROW_CAP,
                )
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
    fn pick_table(&mut self, table: &'static str, cx: &mut Context<Self>) {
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
    fn pick_season(&mut self, season: Option<u16>, cx: &mut Context<Self>) {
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
    fn select_table_row(&mut self, index: usize, cx: &mut Context<Self>) {
        self.tables.select_row(index);
        cx.notify();
    }

    /// Take a copy of the selected save. A save is 70–160 MB, so the copy runs on a worker and
    /// the window keeps working while it is written.
    fn start_backup(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        if self.saves_pane.backup_action().running() {
            return;
        }
        let save = entry.path.clone();
        let sender = self.sender.clone();
        self.saves_pane.backing_up();
        println!("fm-scout: backing up {}", save.display());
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
    fn restore_backup(&mut self, backup: PathBuf, cx: &mut Context<Self>) {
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
    fn start_restore(&mut self, backup: PathBuf, force: bool, cx: &mut Context<Self>) {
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
            "fm-scout: restoring {} over {}{}",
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
    fn start_prune(&mut self, cx: &mut Context<Self>) {
        if self.saves_pane.prune_action().running() {
            return;
        }
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        self.saves_pane.pruning();
        println!("fm-scout: pruning the catalog at {}", path.display());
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
    fn start_prune_dry_run(&mut self, cx: &mut Context<Self>) {
        let listing = self.prunable();
        let line = self.saves_pane.dry_run(listing);
        println!("fm-scout: {line}");
        cx.notify();
    }

    fn start_import(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        if self.import.is_some() {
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
            completed: 0,
            total: fm_core::tables::IMPLEMENTED.len(),
            table: String::from("opening the save"),
            rows: 0,
            lines: Vec::new(),
            error: None,
        });
        println!("fm-scout: importing {}", save.display());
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

    /// Order the Tables list by one of the fields its lines lead with. The pane keeps the
    /// order; this only turns the click into one.
    fn sort_table_rows(&mut self, column: usize, cx: &mut Context<Self>) {
        self.tables.sort_by(column);
        cx.notify();
    }

    /// Rebuild the visible indices of whichever table is showing.
    fn refilter(&mut self, cx: &mut Context<Self>) {
        match self.view {
            View::Players => self.refilter_players(cx),
            View::Catalog(view) => self.refilter_catalog(view, cx),
            View::Compare => {}
            View::Saves => {}
            View::Tables => {}
            View::Squad => {}
        }
    }

    /// The browsable views filter on the one search box: a name, answered by the catalog's FTS5
    /// index for that table's own kind.
    fn refilter_catalog(&mut self, view: CatalogView, cx: &mut Context<Self>) {
        let search = &self.inputs.texts(cx)[0];
        let search = search.trim();
        let visible: Vec<u32> = if search.is_empty() {
            self.catalog_search_error = None;
            (0..self.catalog_rows.len() as u32).collect()
        } else {
            match self.catalog_matches(view, search) {
                Some(uids) => self
                    .catalog_rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| uids.contains(&row.uid))
                    .map(|(index, _)| index as u32)
                    .collect(),
                None => Vec::new(),
            }
        };
        self.catalog_visible = Rc::new(visible);
        if let Some(table) = self.catalog_table.clone() {
            let visible = self.catalog_visible.clone();
            table.update(cx, |state, cx| {
                // The delegate keeps the sort it holds: a search reorders what it keeps.
                state.delegate_mut().show(visible);
                state.refresh(cx);
            });
        }
        cx.notify();
    }

    /// The uids one browsable view's name search keeps. A failed query keeps no rows rather
    /// than every row, so a broken catalog cannot pass for an unfiltered table.
    fn catalog_matches(&mut self, view: CatalogView, search: &str) -> Option<HashSet<i64>> {
        let Some(save_id) = self.selected_snapshot_id() else {
            self.catalog_search_error =
                Some(String::from("the name search needs an imported snapshot"));
            return Some(HashSet::new());
        };
        match fm_store::Catalog::open_read_only(&self.catalog_path).and_then(|catalog| {
            catalog.search_kind(save_id, view.table(), search, MAX_SEARCH_MATCHES)
        }) {
            Ok(uids) => {
                self.catalog_search_error = None;
                Some(uids.into_iter().collect())
            }
            Err(error) => {
                self.catalog_search_error = Some(format!("the name search failed: {error}"));
                Some(HashSet::new())
            }
        }
    }

    fn refilter_players(&mut self, cx: &mut Context<Self>) {
        let [search, club, position, ca_min, ca_max, pa_min, pa_max] = self.inputs.texts(cx);
        let filter = match PlayerFilter::parse(FilterFields {
            search: &search,
            club: &club,
            position: &position,
            ca_min: &ca_min,
            ca_max: &ca_max,
            pa_min: &pa_min,
            pa_max: &pa_max,
        }) {
            Ok(filter) => filter,
            Err(error) => {
                self.filter_error = Some(error);
                cx.notify();
                return;
            }
        };
        self.filter = filter;
        self.filter_error = None;
        let search = self.filter.search.clone();
        let matched = if search.is_empty() {
            self.search_error = None;
            None
        } else {
            self.name_matches(&search)
        };
        self.visible = Rc::new(self.filter.apply(&self.players, matched.as_ref()));
        if let Some(table) = self.table.clone() {
            let visible = self.visible.clone();
            table.update(cx, |state, cx| {
                // The delegate keeps the sort it holds: a filter reorders what it keeps.
                state.delegate_mut().show(visible);
                state.refresh(cx);
            });
        }
        cx.notify();
    }

    /// The uids the FTS5 name search keeps. A failed query keeps no rows rather than every row,
    /// so a broken catalog cannot pass for an unfiltered table.
    fn name_matches(&mut self, search: &str) -> Option<HashSet<i64>> {
        let Some(save_id) = self.selected_snapshot_id() else {
            self.search_error = Some(String::from("the name search needs an imported snapshot"));
            return Some(HashSet::new());
        };
        match fm_store::Catalog::open_read_only(&self.catalog_path)
            .and_then(|catalog| catalog.search_players(save_id, search, MAX_SEARCH_MATCHES))
        {
            Ok(uids) => {
                self.search_error = None;
                Some(uids.into_iter().collect())
            }
            Err(error) => {
                self.search_error = Some(format!("the name search failed: {error}"));
                Some(HashSet::new())
            }
        }
    }

    /// Write the visible rows to a CSV beside the catalog, with the same columns as the table.
    fn export_csv(&mut self, cx: &mut Context<Self>) {
        let result = self.write_csv();
        match &result {
            Ok(message) => println!("fm-scout: {message}"),
            Err(error) => println!("fm-scout: CSV export failed: {error}"),
        }
        self.export = Some(result);
        cx.notify();
    }

    fn write_csv(&self) -> Result<String, String> {
        let directory = self
            .catalog_path
            .parent()
            .map(|parent| parent.join("exports"))
            .unwrap_or_else(|| PathBuf::from("exports"));
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
        let name = self
            .selected_entry()
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        let path = directory.join(format!("{}-{}.csv", slug(&name), self.view.slug()));
        let (header, lines) = match self.view {
            View::Players => (
                String::from(CSV_HEADER),
                self.visible
                    .iter()
                    .filter_map(|&index| self.players.get(index as usize))
                    .map(|player| csv_line(&player.row))
                    .collect::<Vec<_>>(),
            ),
            View::Catalog(_) => (
                catalog_table::csv_header(self.catalog_headers),
                self.catalog_visible
                    .iter()
                    .filter_map(|&index| self.catalog_rows.get(index as usize))
                    .map(|row| catalog_table::csv_line(self.catalog_headers, row))
                    .collect::<Vec<_>>(),
            ),
            // The Compare pane lists differences rather than rows of its own, and only the two
            // table views offer an export; the arm keeps the match exhaustive.
            View::Compare | View::Squad => (String::new(), Vec::new()),
            // The Saves pane lists copies rather than rows, and offers no export either.
            View::Saves => (String::new(), Vec::new()),
            // The Tables pane reads the save file rather than the catalog, so it has no
            // catalog rows to write; it offers no export.
            View::Tables => (String::new(), Vec::new()),
        };
        let mut csv = String::with_capacity(lines.len() * 48 + header.len());
        csv.push_str(&header);
        csv.push('\n');
        for line in &lines {
            csv.push_str(line);
            csv.push('\n');
        }
        let exported = lines.len();
        std::fs::write(&path, csv).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(format!("Exported {exported} rows to {}", path.display()))
    }

    fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let groups = saves_list::group_saves(&self.saves);
        let mut blocks: Vec<AnyElement> = Vec::new();
        for (position, group) in groups.iter().enumerate() {
            let open = !self.collapsed.contains(&group.name);
            blocks.push(self.render_group_header(position, group, open, cx));
            if open {
                for index in &group.saves {
                    let entry = &self.saves[*index];
                    blocks.push(self.render_save_row(
                        *index,
                        entry,
                        &group.name,
                        selected == Some(*index),
                        cx,
                    ));
                }
            }
        }
        let list: AnyElement = if blocks.is_empty() {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(if self.scanning {
                    "Reading saves…"
                } else {
                    "No .fm saves in the searched folders."
                })
                .into_any_element()
        } else {
            v_flex().gap_1().children(blocks).into_any_element()
        };
        v_flex()
            .w(px(340.))
            .h_full()
            .flex_shrink_0()
            .gap_3()
            .p_3()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("fm-scout"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Football Manager saves and their catalog"),
                    ),
            )
            .child(
                div()
                    .id("saves")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(list),
            )
            .child(self.render_catalog_state(cx))
    }

    /// A career's heading: its name, what its saves are, and a click that folds them away.
    fn render_group_header(
        &self,
        position: usize,
        group: &Group,
        open: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = group.name.clone();
        let heading = saves_list::group_heading(group, &self.saves);
        let marker = if open { "▾" } else { "▸" };
        let toggled = name.clone();
        let shown = name.clone();
        v_flex()
            .id(("career", position))
            .debug_selector(move || format!("career-{name}"))
            .gap_0p5()
            .px_2()
            .pt_2()
            .pb_1()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if !this.collapsed.remove(&toggled) {
                    this.collapsed.insert(toggled.clone());
                }
                cx.notify();
            }))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(marker),
                    )
                    .child(
                        div()
                            .text_sm()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(shown),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .pl(px(16.))
                    .text_color(cx.theme().muted_foreground)
                    .child(heading),
            )
            .into_any_element()
    }

    fn render_save_row(
        &self,
        index: usize,
        entry: &SaveEntry,
        career: &str,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = v_flex()
            .id(("save", index))
            .debug_selector(move || format!("save-{index}"))
            .gap_0p5()
            .px_2()
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.select(index, cx);
            }))
            .child(
                div()
                    .text_sm()
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(saves_list::row_name(entry, career)),
            )
            .child(
                // Wrapped rather than cut: in a narrow sidebar the two facts are worth two
                // lines, and a truncated date reads as a different date.
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(saves_list::save_line(entry)),
            );
        if let Some(error) = &entry.error {
            row = row.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        if selected {
            row = row.bg(cx.theme().list_active);
        }
        row.into_any_element()
    }

    fn render_catalog_state(&self, cx: &Context<Self>) -> AnyElement {
        let status: AnyElement = if let Some(error) = &self.catalog_error {
            div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element()
        } else {
            // The identity above already says whether this save is imported and how old that
            // snapshot is; the footer is where the catalog itself is named, and nowhere else.
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(self.catalog_path.display().to_string())
                .into_any_element()
        };
        v_flex()
            .gap_1()
            .pt_3()
            .border_t_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Catalog"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.catalog_path.display().to_string()),
            )
            .child(status)
            .into_any_element()
    }

    fn render_main(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = match self.selected_entry() {
            Some(entry) => {
                let entry = entry.clone();
                self.render_selected(entry, window, cx)
            }
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child("Select a save on the left.")
                .into_any_element(),
        };
        v_flex()
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .p_4()
            .gap_3()
            .child(content)
    }

    fn render_selected(
        &mut self,
        entry: SaveEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let identity: AnyElement = match &entry.info {
            Some(info) => self.render_identity(&entry, info, cx),
            None => v_flex()
                .gap_1()
                .child(
                    div()
                        .text_lg()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(entry.error.clone().unwrap_or_else(|| String::from("unreadable"))),
                )
                .into_any_element(),
        };
        let mut content = v_flex().flex_1().min_h(px(0.)).gap_3().child(identity);
        if self.import.is_some() {
            content = content.child(self.render_import(cx));
        }
        let body: AnyElement = match self.view {
            View::Players => self.render_players(window, cx),
            View::Catalog(_) => self.render_catalog_view(window, cx),
            View::Compare => self.render_compare(cx),
            View::Saves => self.render_saves(cx),
            View::Tables => self.render_tables(window, cx),
            View::Squad => self.render_squad(window, cx),
        };
        content
            .child(self.render_import_action(cx))
            .child(self.render_view_switcher(cx))
            .child(body)
            .into_any_element()
    }

    fn render_identity(
        &self,
        entry: &SaveEntry,
        info: &SaveInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let date = info
            .game_date
            .map(|date| date.to_string())
            .unwrap_or_else(|| String::from("date unreadable"));
        let snapshot = self.selected_snapshot();
        let mut identity = v_flex()
            .gap_1()
            .child(
                div()
                    .text_2xl()
                    .truncate()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(entry.name.clone()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{}  ·  {}  ·  saved {}",
                        date,
                        saves_view::bytes_label(entry.size_bytes),
                        saves::last_saved_label(entry.modified)
                    )),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(saves_list::catalog_line(snapshot, SystemTime::now())),
            );
        // The one warning worth a line: this reader borrows another build's layouts. A build it
        // carries layouts for needs no line at all. Everything else about the read — the build,
        // the database version, how long it took, which tables are ported — is in the log.
        if !info.known_build {
            identity = identity.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("build {}  ·  layouts borrowed", info.build)),
            );
        }
        // The save was written after the snapshot was imported, so the catalog holds an older
        // save than the file does. The import button below is the one that fixes it.
        if let Some(written) =
            snapshot.and_then(|snapshot| saves_list::written_since_import(entry, snapshot))
        {
            identity = identity.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().warning)
                    .child(written.line()),
            );
        }
        identity.into_any_element()
    }

    fn render_import_action(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let imported = self.selected_snapshot_id();
        let importing = self.import.is_some();
        let label = match (imported, importing) {
            (_, true) => String::from("Importing…"),
            (Some(_), false) => String::from("Re-import"),
            (None, false) => String::from("Import"),
        };
        Button::new("import")
            .outline()
            .label(label)
            .disabled(importing)
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.start_import(cx);
            }))
    }

    fn render_import(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(import) = &self.import else {
            return div().into_any_element();
        };
        let fraction = if import.total == 0 {
            0.0
        } else {
            import.completed as f32 / import.total as f32
        };
        let status: AnyElement = match &import.error {
            Some(error) => div()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Import stopped: {error}"))
                .into_any_element(),
            None => div()
                .text_sm()
                .child(format!(
                    "{}/{} tables  ·  {}  ·  {} rows in the last table",
                    import.completed, import.total, import.table, import.rows
                ))
                .into_any_element(),
        };
        v_flex()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Import"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("read from the save, committed with the snapshot"),
                    ),
            )
            .child(
                div()
                    .h(px(6.))
                    .w_full()
                    .rounded_full()
                    .bg(cx.theme().muted)
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction.clamp(0.02, 1.0)))
                            .rounded_full()
                            .bg(cx.theme().primary),
                    ),
            )
            .child(status)
            .child(
                div()
                    .id("import-lines")
                    .max_h(px(110.))
                    .overflow_y_scroll()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(import.lines.join("\n")),
            )
            .into_any_element()
    }

    /// The five tabs, as tabs. The players view is the one the app opened on, and every view
    /// reads the snapshot the selected save was imported as, but the Saves tab, which acts on
    /// the save itself.
    fn render_view_switcher(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // Seven tabs do not fit one line in a narrow window, and a clipped tab is a tab a
        // reader cannot click, so the row wraps instead.
        let mut row = h_flex().gap_1().items_center().flex_wrap();
        for view in View::ALL {
            let active = self.view == view;
            // The showing table is filled, the others ghosted, which is the pair this
            // component styles as selected and unselected tabs.
            let button = if active {
                Button::new(view.slug()).small().primary()
            } else {
                Button::new(view.slug()).small().ghost()
            };
            row = row.child(
                div().debug_selector(move || format!("tab-{}", view.slug())).child(
                    button.label(view.label()).on_click(cx.listener(
                        move |this, _: &ClickEvent, _window, cx| {
                            this.set_view(view, cx);
                        },
                    )),
                ),
            );
        }
        row.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Alt+1-7 switch tabs"),
        )
        .into_any_element()
    }

    /// One browsable view: its heading and count, the name search, and the virtualized table.
    fn render_catalog_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let noun = self.view.noun();
        let total = self.catalog_rows.len();
        let visible = self.catalog_visible.len();
        let summary = match &self.catalog_state {
            LoadState::Ready { save_id, ms } => format!(
                "{} from snapshot {save_id}, read in {ms:.0} ms",
                catalog_table::count_label(visible, total, noun)
            ),
            _ => self.catalog_headers.join(" · "),
        };
        let status: AnyElement = if let Some(error) = &self.catalog_search_error {
            div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element()
        } else if let Some(export) = &self.export {
            div()
                .text_xs()
                .text_color(match export {
                    Ok(_) => cx.theme().muted_foreground,
                    Err(_) => cx.theme().danger,
                })
                .child(export.clone().unwrap_or_else(|error| error))
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let body: AnyElement = match &self.catalog_state {
            LoadState::Empty => {
                let message = if self.selected_snapshot_id().is_some() {
                    "Reading the imported rows…"
                } else {
                    "No imported snapshot for this save. Import it to list its clubs and staff."
                };
                div()
                    .p_3()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(message)
                    .into_any_element()
            }
            LoadState::Loading => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Reading the rows from the catalog…")
                .into_any_element(),
            LoadState::Failed(error) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the rows: {error}"))
                .into_any_element(),
            LoadState::Ready { .. } => self.render_catalog_table(window, cx),
        };
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.view.label()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(summary),
                    )
                    .child(
                        Button::new("catalog-export")
                            .outline()
                            .small()
                            .label("Export CSV")
                            .disabled(self.catalog_visible.is_empty())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.export_csv(cx);
                            })),
                    ),
            )
            .child(
                h_flex().gap_2().items_end().child(labeled_input(
                    "Search names (FTS5)",
                    &self.inputs.search,
                    260.,
                    cx,
                )),
            )
            .child(status)
            .child(body)
            .into_any_element()
    }

    fn render_catalog_table(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut body: AnyElement = div()
            .p_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("No rows.")
            .into_any_element();
        if !self.catalog_rows.is_empty() {
            if self.catalog_table.is_none() {
                let headers = self.catalog_headers;
                let rows = self.catalog_rows.clone();
                let visible = self.catalog_visible.clone();
                let noun = self.view.row_noun();
                self.catalog_table = Some(cx.new(|cx| {
                    catalog_table::state(headers, rows, visible, noun, window, cx)
                }));
            }
            let table = self
                .catalog_table
                .clone()
                .expect("the catalog table state was just created");
            // The virtual list needs a measured, pixel-tall parent, as the players table does.
            let height = (window.viewport_size().height - px(430.)).max(px(200.));
            body = v_flex()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .child(
                    div()
                        .h(height)
                        .w_full()
                        .child(Table::new(&table).stripe(true).bordered(false)),
                )
                .into_any_element();
        }
        div().flex_1().min_h(px(0.)).child(body).into_any_element()
    }

    /// The Compare pane: the pair its two pickers hold, one row per table either snapshot
    /// imported, and the keys of the picked table. The pair, the list and the picked row live
    /// in [`compare_view`], so leaving the tab and coming back shows what was read.
    fn render_compare(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ready = match self.compare.state() {
            PairState::Ready { diff } => Some(diff.clone()),
            _ => None,
        };
        let failed = match self.compare.state() {
            PairState::Failed { error } => Some(error.clone()),
            _ => None,
        };
        if matches!(self.compare.state(), PairState::NeedsTwo) {
            return div()
                .debug_selector(|| String::from("compare-pane"))
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(compare_view::NEEDS_TWO)
                .into_any_element();
        }
        let summary = match ready {
            Some(ref diff) => compare_view::pair_line(diff),
            None if failed.is_some() => String::new(),
            None => String::from("reading the pair from the catalog…"),
        };
        let counts = ready
            .as_ref()
            .map(|diff| compare_view::summary_line(diff))
            .unwrap_or_default();
        let body: AnyElement = match (ready, failed) {
            (Some(diff), _) => self.render_compare_tables(&diff, cx),
            (None, Some(error)) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Comparison stopped: {error}"))
                .into_any_element(),
            (None, None) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Comparing the two snapshots…")
                .into_any_element(),
        };
        let mut heading = h_flex()
            .gap_3()
            .items_center()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Compare"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary),
            );
        if !counts.is_empty() {
            heading = heading.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(counts),
            );
        }
        v_flex()
            .debug_selector(|| String::from("compare-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(heading)
            .child(self.render_compare_pickers(cx))
            .child(body)
            .into_any_element()
    }

    /// The two pickers. Each steps through the catalog's snapshots, newest first, and never onto
    /// the snapshot the other picker holds, so the pair is always two different snapshots.
    fn render_compare_pickers(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let old = self.compare.picker_label(&self.snapshots, Picker::Old);
        let new = self.compare.picker_label(&self.snapshots, Picker::New);
        h_flex()
            .gap_6()
            .items_start()
            .child(self.render_compare_picker("Older snapshot", old, Picker::Old, cx))
            .child(self.render_compare_picker("Newer snapshot", new, Picker::New, cx))
            .into_any_element()
    }

    fn render_compare_picker(
        &self,
        label: &'static str,
        value: String,
        picker: Picker,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // With two snapshots the pickers hold the only two there are, and a step could only land
        // on the snapshot the other one holds.
        let stuck = self.snapshots.len() < 3;
        let (older, newer) = match picker {
            Picker::Old => ("compare-old-older", "compare-old-newer"),
            Picker::New => ("compare-new-older", "compare-new-newer"),
        };
        v_flex()
            .flex_1()
            .min_w(px(0.))
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(label),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .w_full()
                    .child(
                        Button::new(older)
                            .small()
                            .ghost()
                            .label("‹ older")
                            .disabled(stuck)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.step_compare(picker, 1, cx);
                            })),
                    )
                    .child(
                        div()
                            .text_sm()
                            .truncate()
                            .flex_1()
                            .min_w(px(0.))
                            .child(value),
                    )
                    .child(
                        Button::new(newer)
                            .small()
                            .ghost()
                            .label("newer ›")
                            .disabled(stuck)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.step_compare(picker, -1, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    /// The summary table, then the picked table's differing keys.
    fn render_compare_tables(
        &self,
        diff: &Rc<fm_store::SnapshotDiff>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut header = h_flex().gap_2().px_2().py_1();
        for (column, label) in compare_view::TABLE_HEADERS.iter().enumerate() {
            header = header.child(
                compare_cell(*label, column)
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            );
        }
        let mut rows = v_flex().gap_1().p_1().child(header);
        for (index, table) in diff
            .tables
            .iter()
            .filter(|table| table.old_imported || table.new_imported)
            .enumerate()
        {
            let name = table.table;
            let selected = self.compare.selected() == Some(name);
            let mut cells = h_flex().gap_2();
            for (column, text) in compare_view::table_cells(table).into_iter().enumerate() {
                cells = cells.child(compare_cell(text, column));
            }
            let row = v_flex()
                .id(("compare-table", index))
                .gap_1()
                .px_1()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(cx.theme().list_hover))
                .child(cells)
                .when_some(compare_view::table_note(table), |row, note| {
                    row.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(note),
                    )
                })
                .when(selected, |row| row.bg(cx.theme().list_active))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.start_compare_keys(name, cx);
                }));
            rows = rows.child(row);
        }
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_3()
            .child(
                div()
                    .id("compare-tables")
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .child(rows),
            )
            .child(self.render_compare_keys(diff, cx))
            .into_any_element()
    }

    /// The picked table's differing keys, changed first, then added, then removed — the order
    /// the store returns them in.
    fn render_compare_keys(
        &self,
        diff: &fm_store::SnapshotDiff,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.compare.keys() {
            KeysState::None => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Every row above is one table; select one to list the keys that differ.")
                .into_any_element(),
            KeysState::Loading { table } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(format!("Reading the differing {table} keys…"))
                .into_any_element(),
            KeysState::Keyless { note } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(note.clone())
                .into_any_element(),
            KeysState::Failed { table, error } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!(
                    "The differing {table} keys could not be read: {error}"
                ))
                .into_any_element(),
            KeysState::Ready { table, rows } => {
                let listed = diff.tables.iter().find(|known| known.table == *table);
                let columns = listed.map(|known| known.key).unwrap_or(&[]);
                let total = listed.map(compare_view::listed_keys).unwrap_or(0);
                let mut list = v_flex().gap_2().p_1();
                for line in compare_view::key_lines(rows, columns) {
                    let colour = match line.change {
                        "added" => cx.theme().success,
                        "removed" => cx.theme().danger,
                        _ => cx.theme().warning,
                    };
                    let mut entry = v_flex().gap_0p5().child(
                        h_flex()
                            .gap_3()
                            .items_start()
                            .text_xs()
                            .child(div().w(px(64.)).text_color(colour).child(line.change))
                            .child(div().w(px(240.)).truncate().child(line.name))
                            .child(
                                div()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(line.key),
                            ),
                    );
                    for field in &line.fields {
                        entry = entry.child(
                            div()
                                .pl(px(76.))
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(field.clone()),
                        );
                    }
                    list = list.child(entry);
                }
                v_flex()
                    .flex_1()
                    .min_h(px(140.))
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("Differing {table} keys")),
                            )
                            .when_some(
                                compare_view::cap_line(rows.len(), total),
                                |heading, cap| {
                                    heading.child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(cap),
                                    )
                                },
                            ),
                    )
                    .child(
                        div()
                            .id("compare-keys")
                            .flex_1()
                            .overflow_y_scroll()
                            .child(list),
                    )
                    .into_any_element()
            }
        }
    }

    /// The Saves pane: this save's backup folder, the copy a click takes, the copies it already
    /// holds, and the catalog's prune. Every action here runs on a worker thread, so the pane
    /// starts one, disables its own buttons while it runs, and reports what came back.
    fn render_saves(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let folder = self.saves_pane.folder_label();
        let folder_error = self.saves_pane.folder_error().map(String::from);
        let backups = self.saves_pane.backups().to_vec();
        let backup_action = self.saves_pane.backup_action().clone();
        let restore_action = self.saves_pane.restore_action().clone();
        let prune_action = self.saves_pane.prune_action().clone();
        let confirm = self.saves_pane.confirm().cloned();
        let prunable = self.saves_pane.prunable().to_vec();
        let prunable_error = self.saves_pane.prunable_error().map(String::from);
        let prunable_bytes = saves_view::prunable_bytes(&prunable);
        let restoring = restore_action.running();

        let mut rows = v_flex().gap_1();
        for (index, backup) in backups.iter().enumerate() {
            let path = backup.path.clone();
            rows = rows.child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .child(
                        div()
                            .text_sm()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .child(saves_view::backup_row(backup)),
                    )
                    .child(
                        Button::new(("restore", index))
                            .small()
                            .outline()
                            .label("Restore")
                            .disabled(restoring)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.restore_backup(path.clone(), cx);
                            })),
                    ),
            );
            // The question hangs under the row it is about, so the two dates and the copy they
            // name are read together.
            let Some(asked) = confirm.as_ref().filter(|asked| asked.backup == backup.path) else {
                continue;
            };
            let path = backup.path.clone();
            rows = rows.child(
                v_flex()
                    .gap_1()
                    .px_2()
                    .pb_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().warning)
                            .child(asked.question()),
                    )
                    .child(
                        Button::new(("restore-anyway", index))
                            .small()
                            .danger()
                            .label("Restore anyway")
                            .disabled(restoring)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.start_restore(path.clone(), true, cx);
                            })),
                    ),
            );
        }
        let list: AnyElement = if backups.is_empty() {
            div()
                .px_2()
                .py_1()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("No copies of this save yet; Back up writes the first one.")
                .into_any_element()
        } else {
            div()
                .id("backup-rows")
                .max_h(px(260.))
                .overflow_y_scroll()
                .child(rows)
                .into_any_element()
        };

        let backups_section = v_flex()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Backups"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .flex_1()
                            .min_w(px(0.))
                            .text_color(cx.theme().muted_foreground)
                            .child(folder),
                    )
                    .child(
                        Button::new("backup")
                            .outline()
                            .small()
                            .label("Back up")
                            .disabled(backup_action.running())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.start_backup(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(saves_view::backup_effect(backup::DEFAULT_KEEP)),
            )
            .when_some(folder_error, |section, error| {
                section.child(div().text_xs().text_color(cx.theme().danger).child(error))
            })
            .child(action_line(
                &backup_action,
                "Backing up: copying the save into its backup folder…",
                "Backup stopped",
                cx,
            ))
            .child(list)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(saves_view::RESTORE_EFFECT),
            )
            .child(action_line(
                &restore_action,
                "Restoring: replacing the save with the copy…",
                "Restore stopped",
                cx,
            ));

        let mut doomed = v_flex().gap_0p5();
        for line in saves_view::snapshot_lines(&prunable) {
            doomed = doomed.child(
                div()
                    .text_xs()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(line),
            );
        }
        let prune_section = v_flex()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Prune catalog"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .flex_1()
                            .min_w(px(0.))
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{}  ·  {} of rows across every save",
                                saves_view::count_of(prunable.len(), "snapshot"),
                                saves_view::bytes_label(prunable_bytes),
                            )),
                    )
                    .child(
                        Button::new("prune")
                            .small()
                            .outline()
                            .label("Prune")
                            .disabled(prune_action.running() || prunable.is_empty())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.start_prune(cx);
                            })),
                    )
                    .child(
                        Button::new("prune-dry-run")
                            .small()
                            .ghost()
                            .label("Dry run")
                            .disabled(prune_action.running())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.start_prune_dry_run(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(saves_view::prune_effect(
                        saves_view::PRUNE_KEEP,
                        prunable.len(),
                        prunable_bytes,
                    )),
            )
            .when_some(prunable_error, |section, error| {
                section.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(format!("The catalog could not be counted: {error}")),
                )
            })
            .child(action_line(
                &prune_action,
                "Pruning: deleting the snapshots and vacuuming the catalog…",
                "Prune stopped",
                cx,
            ))
            .when(!prunable.is_empty(), |section| {
                section.child(
                    div()
                        .id("prunable")
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .child(doomed),
                )
            });

        v_flex()
            .id("saves-pane")
            .debug_selector(|| String::from("saves-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_3()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Saves"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("copies of the selected save, and the catalog's retention"),
                    ),
            )
            .child(backups_section)
            .child(prune_section)
            .into_any_element()
    }

    /// The Tables pane: the picked table's name, the read's own summary line, one line per row
    /// and, under it, the detail of the row that was clicked. The rows come out of the save file
    /// rather than the catalog, so nothing has to be imported first.
    /// The Squad tab: the club the manager runs, its players, and the whole profile of the one
    /// clicked. The list is the club's, not the first team's — the club field holds every team
    /// it runs — so each row carries its team slot.
    fn render_squad(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let club = self.squad.club().map(str::to_owned);
        let summary = String::from(self.squad.summary());
        let reading = self.squad.is_reading();
        let error = self.squad.error().map(str::to_owned);
        let mut heading = h_flex().gap_3().items_center().child(
            div()
                .text_lg()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(club.clone().unwrap_or_else(|| String::from("Squad"))),
        );
        if !summary.is_empty() {
            heading = heading.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary),
            );
        }
        let body: AnyElement = match (error, reading, club) {
            (Some(error), _, _) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Squad read stopped: {error}"))
                .into_any_element(),
            (None, _, None) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(squad_view::NO_CLUB)
                .into_any_element(),
            (None, true, _) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Reading the club and its players out of the save…")
                .into_any_element(),
            (None, false, Some(_)) => self.render_squad_rows(window, cx),
        };
        v_flex()
            .debug_selector(|| String::from("squad-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(heading)
            .child(body)
            .into_any_element()
    }

    /// The squad's rows above, the open player's profile below.
    fn render_squad_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<squad_view::SquadRow> = self.squad.rows().to_vec();
        if rows.is_empty() {
            return div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("The club this save names holds no players in it.")
                .into_any_element();
        }
        let opened = self.squad.opened().map(|row| row.uid);
        // A narrow window keeps the columns a squad list is read for and drops the two that are
        // a glance rather than a question, so nothing has to be cut to fit.
        let width = window.bounds().size.width;
        let columns: Vec<usize> = if width < px(760.) {
            vec![0, 1, 2, 3, 4]
        } else {
            (0..squad_view::HEADERS.len()).collect()
        };
        let widths: [f32; 7] = [230., 52., 90., 52., 52., 96., 56.];
        let mut header = h_flex().gap_2().px_2().py_1();
        for column in &columns {
            header = header.child(
                div()
                    .w(px(widths[*column]))
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(squad_view::HEADERS[*column]),
            );
        }
        let mut list = v_flex()
            .id("squad-list")
            .debug_selector(|| String::from("squad-list"))
            .gap_1()
            .p_1()
            .max_h(px(420.))
            .overflow_y_scroll()
            .child(header);
        let shown = rows.len().min(squad_view::CAP);
        for (index, row) in rows.iter().take(shown).enumerate() {
            let selected = opened == Some(row.uid);
            let mut cells = h_flex().gap_2().items_center();
            for column in &columns {
                cells = cells.child(
                    div()
                        .w(px(widths[*column]))
                        .truncate()
                        .text_sm()
                        .child(row.cells[*column].clone()),
                );
            }
            list = list.child(
                div()
                    .id(("squad-row", index))
                    .debug_selector(move || format!("squad-row-{index}"))
                    .cursor_pointer()
                    .when(selected, |this| this.bg(cx.theme().secondary))
                    .child(cells)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.squad.open(index);
                        cx.notify();
                    })),
            );
        }
        let profile: AnyElement = match self.squad.opened() {
            Some(row) => {
                let mut block = v_flex()
                    .id("squad-profile")
                    .debug_selector(|| String::from("squad-profile"))
                    .flex_1()
                    .min_h(px(0.))
                    .gap_1()
                    .p_2()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("{} · every field the save holds", row.name)),
                    );
                for line in squad_view::profile_lines(&row.json) {
                    block = block.child(
                        div()
                            .text_xs()
                            .pl(px(12. * line.depth as f32))
                            .child(line.text),
                    );
                }
                block.into_any_element()
            }
            None => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Click a player to open every field of his row.")
                .into_any_element(),
        };
        if rows.len() > shown {
            list = list.child(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "the list holds the first {shown} of {} players",
                        rows.len()
                    )),
            );
        }
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(list)
            .child(profile)
            .into_any_element()
    }

    fn render_tables(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let table = self.tables.table();
        let reading = self.tables.is_reading();
        let summary = match self.tables.state() {
            TableState::Ready { data } => data.summary.clone(),
            TableState::Reading { table } => format!("reading {table} out of the save file…"),
            TableState::Idle | TableState::Failed { .. } => String::new(),
        };
        let mut picker = h_flex()
            .debug_selector(|| String::from("tables-picker"))
            .gap_1()
            .flex_wrap();
        for (index, name) in fm_core::tables::IMPLEMENTED.iter().enumerate() {
            let name: &'static str = name;
            let picked = name == table;
            // Picking a table decodes it, which takes the worker a second: while one read runs
            // every picker button is disabled rather than queueing reads behind each other.
            let button = if picked {
                Button::new(("pick-table", index)).small().primary()
            } else {
                Button::new(("pick-table", index)).small().ghost()
            };
            // The buttons are what a reader picks a table by, so they carry the table's name in
            // the window's words; the line above the list keeps the name the save file and the
            // CLI use, because that is the name a reader would type.
            picker = picker.child(
                div().debug_selector(move || format!("table-{name}")).child(
                    button
                        .label(labels::label(name))
                        .disabled(reading)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.pick_table(name, cx);
                        })),
                ),
            );
        }
        // Only the one table whose rows carry a season gets a season row: for the other thirty
        // a picker would be a control that changes nothing.
        let season_picker =
            (table == tables_view::SEASON_TABLE).then(|| self.render_season_picker(reading, cx));
        let body: AnyElement = match self.tables.state() {
            TableState::Idle => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(format!("No {table} rows read from this save yet."))
                .into_any_element(),
            TableState::Reading { table } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(format!("Reading {table} from the save…"))
                .into_any_element(),
            TableState::Failed { error, .. } => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Table read stopped: {error}"))
                .into_any_element(),
            TableState::Ready { data } => self.render_table_rows(window, data.clone(), cx),
        };
        v_flex()
            .debug_selector(|| String::from("tables-pane"))
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Tables"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .flex_1()
                            .min_w(px(0.))
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{table}  ·  read straight out of the save file, not the catalog"
                            )),
                    ),
            )
            .child(picker)
            .when_some(season_picker, |pane, row| pane.child(row))
            .child(
                div()
                    .text_xs()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary),
            )
            .child(body)
            .into_any_element()
    }

    /// The history table's season picker: the save's own in-game year first, then every season
    /// the table holds, newest first, then all of them at once. A click re-reads the table with
    /// that season, which the summary line above the list then says.
    fn render_season_picker(&self, reading: bool, cx: &mut Context<Self>) -> AnyElement {
        let picked = self.tables.season();
        let own = self.tables.save_year();
        let mut choices: Vec<Option<u16>> = Vec::new();
        if let Some(year) = own {
            choices.push(Some(year));
        }
        for &year in self.tables.seasons().unwrap_or_default() {
            if Some(year) != own {
                choices.push(Some(year));
            }
        }
        // Every season at once, after the years a reader might pick instead.
        choices.push(None);
        let mut row = h_flex()
            .debug_selector(|| String::from("season-picker"))
            .gap_1()
            .items_center()
            .flex_wrap()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Season"),
            );
        for (index, choice) in choices.into_iter().enumerate() {
            let selector = match choice {
                Some(year) => format!("season-{year}"),
                None => String::from("season-all"),
            };
            let label = match choice {
                Some(year) => year.to_string(),
                None => String::from(tables_view::ALL_SEASONS),
            };
            // As with the table picker, every season button is disabled while a read runs
            // rather than queueing reads behind each other.
            let button = if choice == picked {
                Button::new(("pick-season", index)).small().primary()
            } else {
                Button::new(("pick-season", index)).small().ghost()
            };
            row = row.child(div().debug_selector(move || selector.clone()).child(
                button.label(label).disabled(reading).on_click(cx.listener(
                    move |this, _: &ClickEvent, _window, cx| {
                        this.pick_season(choice, cx);
                    },
                )),
            ));
        }
        row.into_any_element()
    }

    /// One table's rows, numbered with their leading fields, and the detail of the row that was
    /// clicked: every field it holds, in the JSON's own order.
    fn render_table_rows(
        &self,
        window: &mut Window,
        data: Rc<tables_view::TableData>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if data.rows.is_empty() {
            // A table read with a season can be empty of that season and full of others, so the
            // line names the season it was read with rather than the whole save.
            let table = self.tables.table();
            let message = match self.tables.season() {
                Some(year) => {
                    format!(
                        "{table} holds no rows for season {year}; the summary above is the read."
                    )
                }
                None => format!(
                    "{table} holds no rows in this save; the summary above is the whole read."
                ),
            };
            return div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(message)
                .into_any_element();
        }
        let selected = self.tables.selected();
        // The list has no columns to click, so its header row is the fields its lines lead
        // with: a click orders the rows by one of them, the same click the other tables take.
        let fields = data.headers();
        let sort = self.tables.sort();
        // The first 52px belong to the row numbers below, so the header names start where
        // the first field of a line starts.
        let mut headers = h_flex()
            .gap_2()
            .items_center()
            .px_2()
            .py_1()
            .child(div().w(px(52.)));
        for (column, field) in fields.iter().enumerate() {
            let heading = sort.heading(column, &labels::label(field));
            headers = headers.child(
                div()
                    .id(("table-sort", column))
                    .debug_selector(move || format!("table-sort-{column}"))
                    .text_xs()
                    .truncate()
                    .cursor_pointer()
                    .text_color(cx.theme().muted_foreground)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.sort_table_rows(column, cx);
                    }))
                    .child(heading),
            );
        }
        let mut list = v_flex().gap_0p5().p_1();
        for position in self.tables.order(&data) {
            let row = &data.rows[position];
            let index = row.index;
            let open = selected == Some(index);
            let mut line = v_flex()
                .id(("table-row", index))
                .gap_0p5()
                .px_2()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(cx.theme().list_hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.select_table_row(index, cx);
                }))
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .w(px(52.))
                                .text_color(cx.theme().muted_foreground)
                                .child(row.index.to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .child(row.line.clone()),
                        ),
                );
            if let Some(note) = &row.note {
                line = line.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().warning)
                        .child(note.clone()),
                );
            }
            if open {
                line = line.bg(cx.theme().list_active);
            }
            list = list.child(line);
        }
        let cap = tables_view::cap_note(data.rows.len(), tables_view::ROW_CAP);
        let detail: AnyElement = match selected.and_then(|index| data.row(index)) {
            None => div()
                .p_3()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Click a row to see every field it holds.")
                .into_any_element(),
            Some(row) => {
                let mut detail = v_flex().gap_0p5().p_2().child(
                    div()
                        .text_xs()
                        .pb_1()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!("row {} of {}", row.index, data.rows.len())),
                );
                if let Some(note) = &row.note {
                    detail = detail.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().warning)
                            .child(note.clone()),
                    );
                }
                // One level of nesting is one indent, so a club's fields read as the club's.
                for field in &row.fields {
                    detail = detail.child(
                        div()
                            .text_xs()
                            .pl(px(tables_view::INDENT * field.depth as f32))
                            .child(field.text.clone()),
                    );
                }
                if let Some(raw) = &row.raw {
                    detail = detail.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(raw.clone()),
                    );
                }
                detail.into_any_element()
            }
        };
        // The list is given a pixel height, as every scroll container in this window is: a
        // percentage height leaves it with no viewport until the next layout.
        let height = (window.viewport_size().height - px(560.)).max(px(180.));
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .when(!fields.is_empty(), |body| body.child(headers))
            .child(
                div()
                    .id("table-rows")
                    .h(height)
                    .w_full()
                    .overflow_y_scroll()
                    .child(list),
            )
            .when_some(cap, |body, note| {
                body.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(note),
                )
            })
            .child(
                div()
                    .id("table-detail")
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .rounded_md()
                    .bg(cx.theme().group_box)
                    .overflow_y_scroll()
                    .child(detail),
            )
            .into_any_element()
    }

    fn render_players(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let total = self.players.len();
        let visible = self.visible.len();
        let summary = match &self.players_state {
            LoadState::Ready { save_id, ms } => format!(
                "{} from snapshot {save_id}, read in {ms:.0} ms",
                players_table::count_label(visible, total)
            ),
            _ => String::from("name · club · position · age · CA · PA"),
        };
        let status: AnyElement = if let Some(error) = &self.filter_error {
            div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element()
        } else if let Some(error) = &self.search_error {
            div()
                .text_xs()
                .text_color(cx.theme().danger)
                .child(error.clone())
                .into_any_element()
        } else if let Some(export) = &self.export {
            div()
                .text_xs()
                .text_color(match export {
                    Ok(_) => cx.theme().muted_foreground,
                    Err(_) => cx.theme().danger,
                })
                .child(export.clone().unwrap_or_else(|error| error))
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let body: AnyElement = match &self.players_state {
            LoadState::Empty => {
                let message = if self.selected_snapshot_id().is_some() {
                    "Reading the imported players…"
                } else {
                    "No imported snapshot for this save. Import it to list its players."
                };
                div()
                    .p_3()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(message)
                    .into_any_element()
            }
            LoadState::Loading => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Decoding the player rows from the catalog…")
                .into_any_element(),
            LoadState::Failed(error) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the players: {error}"))
                .into_any_element(),
            LoadState::Ready { .. } => self.render_table(window, cx),
        };
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Players"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(summary),
                    )
                    .child(
                        Button::new("export")
                            .outline()
                            .small()
                            .label("Export CSV")
                            .disabled(self.visible.is_empty())
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.export_csv(cx);
                            })),
                    ),
            )
            .child(self.render_filter_bar(cx))
            .child(status)
            .child(body)
            .into_any_element()
    }

    fn render_filter_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let inputs = &self.inputs;
        h_flex()
            .flex_wrap()
            .gap_2()
            .items_end()
            .child(labeled_input("Search names (FTS5)", &inputs.search, 210., cx))
            .child(labeled_input("Club", &inputs.club, 190., cx))
            .child(labeled_input("Position", &inputs.position, 100., cx))
            .child(labeled_input("CA min", &inputs.ca_min, 64., cx))
            .child(labeled_input("CA max", &inputs.ca_max, 64., cx))
            .child(labeled_input("PA min", &inputs.pa_min, 64., cx))
            .child(labeled_input("PA max", &inputs.pa_max, 64., cx))
            .into_any_element()
    }

    fn render_table(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut body: AnyElement = div()
            .p_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("No player rows.")
            .into_any_element();
        if !self.players.is_empty() {
            if self.table.is_none() {
                let players = self.players.clone();
                let visible = self.visible.clone();
                self.table = Some(cx.new(|cx| players_table::state(players, visible, window, cx)));
            }
            let table = self
                .table
                .clone()
                .expect("the player table state was just created");
            // The virtual list sizes itself from a measured, pixel-tall parent: a percentage
            // height leaves it with no viewport until the next layout, so the table gets the
            // window's height less the header, filter and identity above it.
            let height = (window.viewport_size().height - px(400.)).max(px(200.));
            body = v_flex()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .child(
                    div()
                        .h(height)
                        .w_full()
                        .child(Table::new(&table).stripe(true).bordered(false)),
                )
                .into_any_element();
        }
        div().flex_1().min_h(px(0.)).child(body).into_any_element()
    }
}

/// The summary table's column widths: the table's name, then its eight counts.
const COMPARE_WIDTHS: [f32; 9] = [168., 86., 86., 86., 86., 86., 86., 86., 86.];

/// One cell of the Compare pane's summary table, in its column's width and alignment.
fn compare_cell(text: impl Into<SharedString>, column: usize) -> Div {
    let cell = div()
        .w(px(COMPARE_WIDTHS[column]))
        .truncate()
        .child(text.into());
    if column == 0 { cell } else { cell.text_right() }
}

/// One section's line for its action: what it is doing, what it refused, or what it did.
fn action_line(
    action: &saves_view::Action,
    running: &'static str,
    prefix: &str,
    cx: &Context<FmScout>,
) -> AnyElement {
    if action.running() {
        return div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(running)
            .into_any_element();
    }
    let Some(outcome) = action.outcome() else {
        return div().into_any_element();
    };
    let summary = match outcome.failed {
        true => format!("{prefix}: {}", outcome.summary),
        false => String::from(outcome.summary),
    };
    let mut block = v_flex().gap_0p5().child(
        div()
            .text_xs()
            .text_color(match outcome.failed {
                true => cx.theme().danger,
                false => cx.theme().foreground,
            })
            .child(summary),
    );
    for detail in outcome.details {
        block = block.child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(detail.clone()),
        );
    }
    block.into_any_element()
}

fn labeled_input(
    label: &'static str,
    state: &Entity<InputState>,
    width: f32,
    cx: &Context<FmScout>,
) -> AnyElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(gpui_component::input::Input::new(state).w(px(width)))
        .into_any_element()
}

gpui::actions!(
    fm_scout,
    [
        ShowPlayers,
        ShowClubs,
        ShowStaff,
        ShowCompare,
        ShowSaves,
        ShowTables,
        ShowSquad
    ]
);

/// Bind the table shortcuts. They are actions rather than a key handler on the window so they
/// fire wherever the focus sits: a key handler only sees keys once a node on the focus path
/// listens for them, and a search box takes the focus the moment it is clicked.
pub fn bind_switcher_keys(cx: &mut App, view: WeakEntity<FmScout>) {
    cx.bind_keys([
        KeyBinding::new("alt-1", ShowPlayers, None),
        KeyBinding::new("alt-2", ShowClubs, None),
        KeyBinding::new("alt-3", ShowStaff, None),
        KeyBinding::new("alt-4", ShowCompare, None),
        KeyBinding::new("alt-5", ShowSaves, None),
        KeyBinding::new("alt-6", ShowTables, None),
        KeyBinding::new("alt-7", ShowSquad, None),
    ]);
    let players = view.clone();
    cx.on_action(move |_: &ShowPlayers, cx| {
        let _ = players.update(cx, |this, cx| this.set_view(View::Players, cx));
    });
    let clubs = view.clone();
    cx.on_action(move |_: &ShowClubs, cx| {
        let _ = clubs.update(cx, |this, cx| {
            this.set_view(View::Catalog(CatalogView::Clubs), cx)
        });
    });
    let staff = view.clone();
    cx.on_action(move |_: &ShowStaff, cx| {
        let _ = staff.update(cx, |this, cx| {
            this.set_view(View::Catalog(CatalogView::Staff), cx)
        });
    });
    let compare = view.clone();
    cx.on_action(move |_: &ShowCompare, cx| {
        let _ = compare.update(cx, |this, cx| this.set_view(View::Compare, cx));
    });
    let tables = view.clone();
    let squad = view.clone();
    cx.on_action(move |_: &ShowSaves, cx| {
        let _ = view.update(cx, |this, cx| this.set_view(View::Saves, cx));
    });
    cx.on_action(move |_: &ShowTables, cx| {
        let _ = tables.update(cx, |this, cx| this.set_view(View::Tables, cx));
    });
    cx.on_action(move |_: &ShowSquad, cx| {
        let _ = squad.update(cx, |this, cx| this.set_view(View::Squad, cx));
    });
}

impl Render for FmScout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .items_start()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_sidebar(cx))
            .child(self.render_main(window, cx))
    }
}

/// Which column a table is ordered by, and which way it runs.
///
/// A header click walks one column through the three: the table's own order, then ascending,
/// then descending, then the table's own order again. The state belongs to the pane — the
/// delegate of a virtualized table, the [`TablesView`] of the list — so a filter change keeps
/// the order while a new row set, which rebuilds that state, starts from the table's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sort {
    column: Option<usize>,
    descending: bool,
}

impl Sort {
    /// The column the list is ordered by, or `None` when it stands in the table's own order.
    pub fn column(self) -> Option<usize> {
        self.column
    }

    /// What a click on one header asks for: a new column sorted ascending, the column already
    /// sorted the other way round, and the table's own order once both directions are spent.
    pub fn cycle(self, column: usize) -> Self {
        match (self.column == Some(column), self.descending) {
            (false, _) => Self {
                column: Some(column),
                descending: false,
            },
            (true, false) => Self {
                column: Some(column),
                descending: true,
            },
            (true, true) => Self::default(),
        }
    }

    /// A column's header as the window writes it: the column's name, and an arrow where it
    /// stands. A column holding no sort is named plainly, so one arrow in a header row says
    /// which column the order follows.
    pub fn heading(self, column: usize, name: &str) -> String {
        match self.arrow(column) {
            Some(arrow) => format!("{name} {arrow}"),
            None => name.to_owned(),
        }
    }

    /// The arrow a column's header carries: `Some("▲")` ascending, `Some("▼")` descending,
    /// `None` for a column the order does not follow.
    pub fn arrow(self, column: usize) -> Option<&'static str> {
        match (self.column == Some(column), self.descending) {
            (false, _) => None,
            (true, false) => Some("▲"),
            (true, true) => Some("▼"),
        }
    }

    /// The rows one table already holds, in the order this sort asks for — no query and no
    /// read: `indices` is the pane's own filtered list, and `keys` holds one key per index,
    /// aligned with it, `None` where the row has no value in the column.
    ///
    /// The sort is stable, so two rows with the same value keep the table's own order whichever
    /// way the column runs.
    pub fn order<Index: Copy>(self, indices: &[Index], keys: &[Option<String>]) -> Vec<Index> {
        if self.column.is_none() {
            return indices.to_vec();
        }
        debug_assert_eq!(
            indices.len(),
            keys.len(),
            "a sort needs one key per row it orders"
        );
        let mut ordered: Vec<(Index, Option<&str>)> = indices
            .iter()
            .copied()
            .zip(keys.iter().map(Option::as_deref))
            .collect();
        ordered.sort_by(|left, right| compare_cells(left.1, right.1, self.descending));
        ordered.into_iter().map(|(index, _)| index).collect()
    }
}

/// Compare two values as a table writes them, the way `descending` asks for: as numbers where
/// both read as numbers — CA 9 before CA 10 rather than `"10"` before `"9"` — and otherwise by
/// their case- and accent-folded text, the folding the name search also uses.
///
/// A row with no value comes last in either direction, so an empty cell never leads a list and
/// a reader looking for the rows that *do* have a value finds them together.
pub fn compare_cells(left: Option<&str>, right: Option<&str>, descending: bool) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => {
            let ordering = compare_values(left, right);
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Two values as one table compares them.
fn compare_values(left: &str, right: &str) -> Ordering {
    match (whole_number(left), whole_number(right)) {
        (Some(left), Some(right)) => left.cmp(&right),
        _ => crate::filters::fold(left).cmp(&crate::filters::fold(right)),
    }
}

/// A cell read as a whole number, which is what makes a numeric column sort numerically. Text
/// that is not entirely a number is not a number here: `12 cm` and an empty cell stay text.
fn whole_number(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sort state a click on `column` reaches after `clicks` clicks of it.
    fn clicked(column: usize, clicks: usize) -> Sort {
        let mut sort = Sort::default();
        for _ in 0..clicks {
            sort = sort.cycle(column);
        }
        sort
    }

    fn keys(values: [&str; 4]) -> Vec<Option<String>> {
        values
            .iter()
            .map(|value| match *value {
                "" => None,
                value => Some(String::from(value)),
            })
            .collect()
    }

    #[test]
    fn a_header_walks_from_the_tables_own_order_through_both_directions() {
        let sort = Sort::default();
        assert_eq!(sort.column(), None);
        assert_eq!(sort.heading(1, "Club"), "Club");

        let sort = sort.cycle(1);
        assert_eq!(sort.column(), Some(1));
        assert_eq!(sort.heading(1, "Club"), "Club ▲");

        let sort = sort.cycle(1);
        assert_eq!(sort.column(), Some(1));
        assert_eq!(sort.heading(1, "Club"), "Club ▼");

        let sort = sort.cycle(1);
        assert_eq!(
            sort.column(),
            None,
            "the third click left the column sorted"
        );
        assert_eq!(sort.heading(1, "Club"), "Club");
    }

    #[test]
    fn a_click_on_another_column_starts_that_columns_ascending_sort() {
        let sort = clicked(3, 2).cycle(1);
        assert_eq!(sort.column(), Some(1));
        assert_eq!(
            sort.heading(3, "Age"),
            "Age",
            "the column that held the sort still carries an arrow"
        );
        assert_eq!(sort.heading(1, "Club"), "Club ▲");
    }

    #[test]
    fn numbers_are_compared_as_numbers_in_both_directions() {
        let indices = [0, 1, 2, 3];
        let keys = keys(["9", "10", "100", "1"]);
        assert_eq!(clicked(0, 1).order(&indices, &keys), [3, 0, 1, 2]);
        assert_eq!(
            clicked(0, 2).order(&indices, &keys),
            [2, 1, 0, 3],
            "descending compared the cells as text"
        );
    }

    #[test]
    fn a_row_with_no_value_comes_last_whichever_way_the_sort_runs() {
        let indices = [0, 1, 2, 3];
        let keys = keys(["10", "", "9", ""]);
        assert_eq!(
            clicked(0, 1).order(&indices, &keys),
            [2, 0, 1, 3],
            "an ascending sort put a row with no value before one with a value"
        );
        assert_eq!(
            clicked(0, 2).order(&indices, &keys),
            [0, 2, 1, 3],
            "a descending sort led with a row that has no value"
        );
    }

    #[test]
    fn text_is_compared_case_and_accent_folded_and_ties_keep_the_tables_own_order() {
        let indices = [7, 3, 5, 1];
        let keys = keys(["Álvarez", "bo", "alvarez", "Zoe"]);
        assert_eq!(
            clicked(0, 1).order(&indices, &keys),
            [7, 5, 3, 1],
            "the fold or the stable order is wrong"
        );
        assert_eq!(
            clicked(0, 2).order(&indices, &keys),
            [1, 3, 7, 5],
            "reversing the sort reversed equal rows as well"
        );
    }

    #[test]
    fn a_column_with_no_sort_leaves_the_rows_where_the_table_put_them() {
        let indices = [4, 0, 9, 2];
        let keys = keys(["b", "a", "c", ""]);
        assert_eq!(Sort::default().order(&indices, &keys), [4, 0, 9, 2]);
    }

    #[test]
    fn a_value_that_is_not_entirely_a_number_is_compared_as_text() {
        assert_eq!(
            compare_cells(Some("12 cm"), Some("3 cm"), false),
            Ordering::Less
        );
        assert_eq!(
            compare_cells(Some(" 007 "), Some("7"), false),
            Ordering::Equal
        );
        assert_eq!(compare_cells(None, None, false), Ordering::Equal);
    }
}
