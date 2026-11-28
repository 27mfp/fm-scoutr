//! The window: the save list, the import progress and the players table.
//!
//! Everything that can take longer than a frame — reading saves, importing one, decoding the
//! player rows — runs on its own thread and reports back through one channel that a single
//! gpui task drains. That keeps the import's minute off the UI thread without moving any reader
//! or store logic into the app. The name query runs on a worker; the window filters the rows
//! already in memory when the matching uids arrive.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Instant, SystemTime};

use fm_core::SaveInfo;
use fm_core::backup::{self, Backup};
use fm_store::{CatalogRow, CatalogTable, PlayerRow, Progress, Snapshot, View as CatalogView};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, IntoElement, KeyBinding, PathPromptOptions,
    Render, SharedString, Subscription, WeakEntity, Window, div, prelude::*, px, relative,
};
use gpui_component::Icon;
use gpui_component::input::InputState;
use gpui_component::table::{Table, TableEvent};
use gpui_component::{
    ActiveTheme, Disableable, Sizable, Theme, ThemeMode, button::Button, button::ButtonVariants,
    h_flex, v_flex,
};

#[cfg(test)]
mod ui_tests;

pub(crate) mod player_profile_data;
mod render;
mod sidebar_animation;

use player_profile_data::ProfileSection;

use crate::catalog_table::{self, CatalogTableState};
use crate::compare_view::{self, CompareRead, KeysState, PairState, Picker};
use crate::filters::{CSV_HEADER, FilterFields, PlayerFilter, PlayerView, csv_line, slug};
use crate::graphics::Graphics;
use crate::icons::Glyph;
use crate::labels;
use crate::player_compare::{ComparePlayer, PlayerComparison};
use crate::player_edit::{self, EditStatus, PlayerEdit};
use crate::players_table::{self, PlayerTableState};
use crate::preferences::{self, Preferences};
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

const NAME_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(200);

/// The upper bound on uids an FTS5 name search may return; a snapshot holds well under this.
const MAX_SEARCH_MATCHES: u32 = 200_000;

/// What a worker reports after writing a verified copy.
struct PlayerEditOutcome {
    output: PathBuf,
    journal: Option<PathBuf>,
    edits: usize,
    ms: f64,
}

struct BulkEditOutcome {
    output: PathBuf,
    journal: Option<PathBuf>,
    edits: usize,
    players: usize,
    ms: f64,
}

/// What a worker thread reports to the window.
enum Worker {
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
    /// A staged player edit wrote a verified copy, or the journal could not be applied.
    PlayerEditApplied {
        uid: u32,
        result: Result<PlayerEditOutcome, String>,
    },
    PlayerEditUndone {
        uid: u32,
        result: Result<PlayerEditOutcome, String>,
    },
    /// A bulk preset wrote a verified copy.
    BulkApplied {
        save: PathBuf,
        result: Result<BulkEditOutcome, String>,
    },
    BulkUndone {
        save: PathBuf,
        result: Result<BulkEditOutcome, String>,
    },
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
    save: PathBuf,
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
    Ready,
    Failed(String),
}

/// The debounced name query: one in flight per table, keyed by the snapshot it searches.
struct NameSearch {
    request: u64,
    save_id: i64,
    kind: &'static str,
    text: String,
    matches: Option<HashSet<i64>>,
    _debounce: gpui::Task<()>,
}

/// A player profile belongs to an imported snapshot, not the current live save file.
/// The lightweight table row is available instantly; the full archived JSON arrives later.
#[derive(Clone)]
struct OpenPlayerProfile {
    save_id: i64,
    ordinal: i64,
    row: PlayerRow,
    detail: PlayerProfileLoad,
}

#[derive(Clone)]
enum PlayerProfileLoad {
    Loading,
    Ready(String),
    Failed(String),
}

/// The tables share a viewport with the save sidebar. Using the full window width makes the
/// name/club columns too wide and hides useful CA/PA values in a half-screen window.
pub(crate) fn sidebar_width(window: &Window, collapsed: bool) -> f32 {
    let width = f32::from(window.viewport_size().width);
    if collapsed {
        return 60.;
    }
    if width < 780. {
        220.
    } else if width < 1050. {
        280.
    } else {
        340.
    }
}

pub(crate) fn table_available_width(window: &Window, collapsed: bool) -> f32 {
    (f32::from(window.viewport_size().width) - sidebar_width(window, collapsed) - 40.).max(320.)
}

/// Apply the display-only theme and zoom preferences at startup and after a settings change.
///
/// The UI scale is applied twice on purpose: `set_rem_size` scales rem-based component spacing,
/// and the theme's font sizes scale text that components set in pixels. Neither touches the
/// game's calendar, the catalog or any save byte.
pub(crate) fn apply_appearance(preferences: &Preferences, window: &mut Window, cx: &mut App) {
    use crate::preferences::ThemeChoice;

    let mode = match preferences.theme {
        ThemeChoice::System => ThemeMode::from(window.appearance()),
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark => ThemeMode::Dark,
    };
    Theme::change(mode, Some(window), cx);
    let scale = preferences.ui_scale.clamp(
        crate::preferences::MIN_UI_SCALE,
        crate::preferences::MAX_UI_SCALE,
    ) as f32;
    window.set_rem_size(px(16.0 * scale));
    let theme = Theme::global_mut(cx);
    theme.font_size = px(16.0 * scale);
    theme.mono_font_size = px(13.0 * scale);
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
    age_min: Entity<InputState>,
    age_max: Entity<InputState>,
    wage_max: Entity<InputState>,
    contract_before: Entity<InputState>,
    value_max: Entity<InputState>,
    familiarity_min: Entity<InputState>,
}

impl Inputs {
    fn new(window: &mut Window, cx: &mut Context<FmScoutr>) -> Self {
        Self {
            search: cx.new(|cx| InputState::new(window, cx).placeholder("Search by name")),
            club: cx.new(|cx| InputState::new(window, cx).placeholder("Any club")),
            position: cx.new(|cx| InputState::new(window, cx).placeholder("ST, DC…")),
            ca_min: cx.new(|cx| InputState::new(window, cx).placeholder("min")),
            ca_max: cx.new(|cx| InputState::new(window, cx).placeholder("max")),
            pa_min: cx.new(|cx| InputState::new(window, cx).placeholder("min")),
            pa_max: cx.new(|cx| InputState::new(window, cx).placeholder("max")),
            age_min: cx.new(|cx| InputState::new(window, cx).placeholder("min")),
            age_max: cx.new(|cx| InputState::new(window, cx).placeholder("max")),
            wage_max: cx.new(|cx| InputState::new(window, cx).placeholder("raw max")),
            contract_before: cx.new(|cx| {
                InputState::new(window, cx).placeholder("Contract ends before YYYY-MM-DD")
            }),
            value_max: cx.new(|cx| InputState::new(window, cx).placeholder("raw max")),
            familiarity_min: cx.new(|cx| InputState::new(window, cx).placeholder("1–20")),
        }
    }

    fn states(&self) -> [&Entity<InputState>; 13] {
        [
            &self.search,
            &self.club,
            &self.position,
            &self.ca_min,
            &self.ca_max,
            &self.pa_min,
            &self.pa_max,
            &self.age_min,
            &self.age_max,
            &self.wage_max,
            &self.contract_before,
            &self.value_max,
            &self.familiarity_min,
        ]
    }

    fn texts(&self, cx: &App) -> [String; 13] {
        self.states()
            .map(|state| state.read(cx).value().to_string())
    }
}

struct SaveWatch {
    folders: Sender<PathBuf>,
    thread: thread::Thread,
}

pub struct FmScoutr {
    started: Instant,
    catalog_path: PathBuf,
    catalog_error: Option<String>,
    saves: Vec<SaveEntry>,
    scanning: bool,
    save_watch: SaveWatch,
    save_folder_pending: bool,
    save_folder_error: Option<String>,
    /// The careers whose saves are folded away, by the name their containers carry.
    collapsed: HashSet<String>,
    snapshots: Vec<Snapshot>,
    selected: Option<usize>,
    /// The metadata captured when the reader requested removal (never a mutable index).
    remove_pending: Option<SaveEntry>,
    remove_running: Option<PathBuf>,
    remove_message: Option<Result<String, String>>,
    sidebar_collapsed: bool,
    sidebar_animation: sidebar_animation::SidebarAnimation,
    show_settings: bool,
    show_advanced_settings: bool,
    display_preferences: Preferences,
    display_preferences_path: PathBuf,
    display_preferences_error: Option<String>,
    import: Option<ImportState>,
    /// The save revision an automatic import already attempted, so a failed import is not retried
    /// every time the folder watcher reports the same file.
    auto_import_attempt: Option<(PathBuf, Option<SystemTime>)>,
    view: View,
    graphics: Rc<Graphics>,
    graphics_ready: bool,
    graphics_folder: Option<PathBuf>,
    graphics_error: Option<String>,
    players: Rc<Vec<PlayerView>>,
    /// Player row uid to the game's person uid, for portraits outside the players table.
    person_uids: HashMap<i64, i64>,
    /// A folder change arrived while a scan was running; run it again when that one ends.
    rescan_pending: bool,
    visible: Rc<Vec<u32>>,
    table: Option<Entity<PlayerTableState>>,
    player_table_subscription: Option<Subscription>,
    player_profile: Option<OpenPlayerProfile>,
    player_profile_all_fields: bool,
    player_profile_section: ProfileSection,
    /// The player chosen for a comparison, and the pair once the second one is picked.
    compare_candidate: Option<ComparePlayer>,
    player_comparison: Option<PlayerComparison>,
    compare_error: Option<String>,
    /// The staged edit of the player currently open, if any.
    player_edit: Option<PlayerEdit>,
    edit_error: Option<String>,
    /// The squad preset awaiting confirmation, and the last bulk outcome for this save.
    bulk_pending: Option<String>,
    bulk_confirm_borrowed: bool,
    bulk_first_team_only: bool,
    bulk_outcome: Option<Result<BulkEditOutcome, String>>,
    bulk_running: bool,
    bulk_save: Option<PathBuf>,
    players_state: LoadState,
    loaded_for: Option<i64>,
    /// The source file and stamp for the last managed-club read. Late results for another
    /// career or an older file revision must never highlight the current career's players.
    managed_club_source: Option<(PathBuf, Option<SystemTime>)>,
    managed_club: Option<(u32, String)>,
    highlight_my_club: bool,
    catalog_rows: Rc<Vec<CatalogRow>>,
    catalog_visible: Rc<Vec<u32>>,
    catalog_table: Option<Entity<CatalogTableState>>,
    catalog_state: LoadState,
    catalog_headers: &'static [&'static str],
    catalog_loaded: Option<(i64, CatalogView)>,
    compare: compare_view::CompareView,
    squad: squad_view::SquadView,
    saves_pane: SavesView,
    tables: TablesView,
    inputs: Inputs,
    show_ability_filters: bool,
    show_more_filters: bool,
    /// The Players filter that keeps only the human manager's club.
    my_club_filter: bool,
    filter: PlayerFilter,
    filter_error: Option<String>,
    search_error: Option<String>,
    name_search: Option<NameSearch>,
    name_request: u64,
    export: Option<Result<String, String>>,
    events: Receiver<Worker>,
    sender: Sender<Worker>,
    _subscriptions: Vec<Subscription>,
}

impl FmScoutr {
    pub fn new(
        catalog_path: PathBuf,
        started: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_save_roots(catalog_path, started, window, cx, saves::roots)
    }

    fn with_save_roots(
        catalog_path: PathBuf,
        started: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
        roots: fn() -> Vec<PathBuf>,
    ) -> Self {
        let (sender, events) = mpsc::channel();
        let inputs = Inputs::new(window, cx);
        let subscriptions = inputs
            .states()
            .into_iter()
            .map(|state| {
                cx.subscribe(
                    state,
                    |this, _, event: &gpui_component::input::InputEvent, cx| {
                        if matches!(event, gpui_component::input::InputEvent::Change) {
                            this.refilter(cx);
                        }
                    },
                )
            })
            .collect();
        // Headless UI tests use a sibling of their scratch catalog, never the user's real
        // preferences. Tests run in parallel and must not overwrite the desktop's settings.
        #[cfg(test)]
        let display_preferences_path = catalog_path.with_extension("display.json");
        #[cfg(not(test))]
        let display_preferences_path = preferences::config_path();
        let display_preferences = preferences::load_from(&display_preferences_path);
        let mut this = Self {
            started,
            catalog_path,
            catalog_error: None,
            saves: Vec::new(),
            scanning: true,
            save_watch: Self::start_save_watch(sender.clone(), roots),
            save_folder_pending: false,
            save_folder_error: None,
            collapsed: HashSet::new(),
            snapshots: Vec::new(),
            selected: None,
            remove_pending: None,
            remove_running: None,
            remove_message: None,
            sidebar_collapsed: false,
            sidebar_animation: sidebar_animation::SidebarAnimation::default(),
            show_settings: false,
            show_advanced_settings: false,
            display_preferences,
            display_preferences_path,
            display_preferences_error: None,
            import: None,
            auto_import_attempt: None,
            view: View::Players,
            graphics: Rc::new(Graphics::default()),
            graphics_ready: false,
            graphics_folder: crate::graphics::configured_folder(),
            graphics_error: None,
            players: Rc::new(Vec::new()),
            person_uids: HashMap::new(),
            rescan_pending: false,
            visible: Rc::new(Vec::new()),
            table: None,
            player_table_subscription: None,
            player_profile: None,
            player_profile_all_fields: false,
            player_profile_section: ProfileSection::default(),
            compare_candidate: None,
            player_comparison: None,
            compare_error: None,
            player_edit: None,
            edit_error: None,
            bulk_pending: None,
            bulk_confirm_borrowed: false,
            bulk_first_team_only: true,
            bulk_outcome: None,
            bulk_running: false,
            bulk_save: None,
            players_state: LoadState::Empty,
            loaded_for: None,
            managed_club_source: None,
            managed_club: None,
            highlight_my_club: true,
            catalog_rows: Rc::new(Vec::new()),
            catalog_visible: Rc::new(Vec::new()),
            catalog_table: None,
            catalog_state: LoadState::Empty,
            catalog_headers: &[],
            catalog_loaded: None,
            compare: compare_view::CompareView::new(),
            squad: squad_view::SquadView::new(),
            saves_pane: SavesView::new(),
            tables: TablesView::new(),
            inputs,
            show_ability_filters: false,
            show_more_filters: false,
            my_club_filter: false,
            filter: PlayerFilter::default(),
            filter_error: None,
            search_error: None,
            name_search: None,
            name_request: 0,
            export: None,
            events,
            sender,
            _subscriptions: subscriptions,
        };
        this.start_snapshots_scan();
        this.start_graphics_scan();
        this.start_save_scan(roots);
        this.start_polling(cx);
        apply_appearance(&this.display_preferences, window, cx);
        this
    }

    fn start_graphics_scan(&self) {
        let sender = self.sender.clone();
        let folder = self.graphics_folder.clone();
        thread::spawn(move || {
            let graphics = Graphics::scan(folder.as_deref());
            let _ = sender.send(Worker::Graphics(graphics));
        });
    }

    fn choose_graphics_folder(&mut self, cx: &mut Context<Self>) {
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use this folder".into()),
        });
        cx.spawn(async move |this, cx| {
            match selected.await {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        let _ = this.update(cx, |this, cx| {
                            match crate::graphics::save_folder(&path) {
                                Ok(()) => {
                                    this.graphics_folder = Some(path);
                                    this.graphics_ready = false;
                                    this.graphics_error = None;
                                    this.start_graphics_scan();
                                }
                                Err(error) => {
                                    this.graphics_error =
                                        Some(format!("Can't save graphics folder: {error}"));
                                }
                            }
                            cx.notify();
                        });
                    }
                }
                Ok(Err(error)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.graphics_error = Some(format!("Couldn't open folder picker: {error}"));
                        cx.notify();
                    });
                }
                _ => {} // Cancelled: leave the current selection in place.
            }
        })
        .detach();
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

    fn start_save_scan(&mut self, roots: fn() -> Vec<PathBuf>) {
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
    fn start_save_watch(sender: Sender<Worker>, roots: fn() -> Vec<PathBuf>) -> SaveWatch {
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

    fn choose_save_folder(&mut self, cx: &mut Context<Self>) {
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

    fn scan_save_folder(&mut self, folder: PathBuf) {
        if self.save_watch.folders.send(folder).is_ok() {
            self.save_folder_pending = true;
            self.save_watch.thread.unpark();
        } else {
            self.save_folder_error = Some(String::from("Could not scan the selected folder."));
        }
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
                Worker::Compared { old, new, read, ms } => {
                    match &read {
                        CompareRead::Tables(diff) => println!(
                            "fm-scoutr: compared snapshots {old} and {new} in {ms:.0} ms: {} tables differ",
                            compare_view::changed_tables(diff)
                        ),
                        CompareRead::Keys { table, rows } => println!(
                            "fm-scoutr: {} differing {table} keys of snapshots {old} and {new} read in {ms:.0} ms",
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
                    club,
                    rows,
                    summary,
                    ms,
                } => {
                    println!(
                        "fm-scoutr: read {} players of {} from {} in {ms:.0} ms: {summary}",
                        rows.len(),
                        club.as_deref().unwrap_or("no named club"),
                        save.display()
                    );
                    self.squad.finish(&save, club, rows, summary);
                }
                Worker::SquadFailed { save, error } => {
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
                    if let Some(edit) = self
                        .player_edit
                        .as_mut()
                        .filter(|edit| edit.uid == uid)
                    {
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
                    if let Some(edit) = self
                        .player_edit
                        .as_mut()
                        .filter(|edit| edit.uid == uid)
                    {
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
                Worker::BulkApplied { save, result } => {
                    self.bulk_running = false;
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
    fn start_managed_club(&mut self, cx: &mut Context<Self>) {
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
                    let container = fm_core::Container::open(&save)?;
                    let info = SaveInfo::read(&container)?;
                    let table =
                        fm_core::tables::read_limited(&container, &info, "managed-clubs", 1)?;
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

    /// Change only the delegate's highlight, not the table state: column widths, sort order,
    /// viewport and filtering must stay exactly as the reader left them.
    fn update_my_club_highlight(&mut self, cx: &mut Context<Self>) {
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
    fn ask_remove_save(&mut self, cx: &mut Context<Self>) {
        if self.remove_running.is_some() || self.import.is_some() {
            return;
        }
        self.remove_pending = self.selected_entry().cloned();
        self.remove_message = None;
        cx.notify();
    }

    fn start_remove_save(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.remove_pending.take() else {
            return;
        };
        if self.remove_running.is_some()
            || self.import.is_some()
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

    fn clear_players(&mut self) {
        self.players = Rc::new(Vec::new());
        self.person_uids.clear();
        self.visible = Rc::new(Vec::new());
        self.table = None;
        self.player_table_subscription = None;
        self.player_profile = None;
        self.compare_candidate = None;
        self.player_comparison = None;
        self.compare_error = None;
        self.player_edit = None;
        self.edit_error = None;
        self.my_club_filter = false;
        self.players_state = LoadState::Empty;
        self.loaded_for = None;
        self.export = None;
    }

    /// A single table click opens a non-destructive, dismissible overlay. Only the selected
    /// player's archived JSON is decoded, so 77k-row tables remain responsive.
    fn open_player_profile(&mut self, ordinal: usize, row: PlayerRow, cx: &mut Context<Self>) {
        let Some(save_id) = self.selected_snapshot_id() else {
            return;
        };
        let uid = row.uid;
        if self
            .player_edit
            .as_ref()
            .is_some_and(|edit| edit.uid != uid as u32)
        {
            self.player_edit = None;
            self.edit_error = None;
        }
        self.player_profile = Some(OpenPlayerProfile {
            save_id,
            ordinal: ordinal as i64,
            row,
            detail: PlayerProfileLoad::Loading,
        });
        self.player_profile_all_fields = false;
        self.player_profile_section = ProfileSection::default();
        let ordinal = ordinal as i64;
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = fm_store::Catalog::open_read_only(&path)
                .and_then(|catalog| catalog.player_profile(save_id, ordinal, uid))
                .map_err(|error| error.to_string());
            let _ = sender.send(Worker::PlayerProfile {
                save_id,
                ordinal,
                uid,
                result,
            });
        });
        cx.notify();
    }

    /// Choose a player for comparison, or complete the pair when one is already selected.
    ///
    /// The archived profile has already been decoded for the drawer, so this is a local state
    /// change: no worker, no catalog query and no new read of the save.
    fn select_for_comparison(&mut self, row: PlayerRow, json: String, cx: &mut Context<Self>) {
        match ComparePlayer::from_profile(&row, &json) {
            Ok(player) => {
                match crate::player_compare::choose(self.compare_candidate.take(), player) {
                    crate::player_compare::SelectionOutcome::Candidate(player) => {
                        self.compare_candidate = Some(player);
                    }
                    crate::player_compare::SelectionOutcome::Comparison(pair) => {
                        self.player_comparison = Some(pair);
                    }
                    crate::player_compare::SelectionOutcome::Cleared => {
                        self.compare_candidate = None;
                    }
                }
                self.compare_error = None;
            }
            Err(error) => self.compare_error = Some(error),
        }
        cx.notify();
    }

    /// Open the staged editor for the player whose profile drawer is showing.
    fn start_player_edit(&mut self, cx: &mut Context<Self>) {
        self.edit_error = None;
        let Some(profile) = self.player_profile.as_ref() else {
            return;
        };
        let PlayerProfileLoad::Ready(json) = &profile.detail else {
            self.edit_error = Some(String::from(
                "The full profile is still loading; edit after it arrives.",
            ));
            cx.notify();
            return;
        };
        let Some(entry) = self.selected_entry() else {
            self.edit_error = Some(String::from("Select a save before editing."));
            cx.notify();
            return;
        };
        if self
            .selected_snapshot()
            .is_some_and(|snapshot| saves_list::written_since_import(entry, snapshot).is_some())
        {
            self.edit_error = Some(String::from(
                "The save was written after this snapshot. Update the catalog before editing, so \
                 the staged values come from the file on disk.",
            ));
            cx.notify();
            return;
        }
        match PlayerEdit::from_profile(
            profile.row.uid as u32,
            entry.path.clone(),
            profile.row.name.clone(),
            json,
        ) {
            Ok(edit) => {
                self.player_edit = Some(edit);
                self.player_profile_section = ProfileSection::default();
            }
            Err(error) => self.edit_error = Some(error),
        }
        cx.notify();
    }

    /// Write the staged values into a new save copy and a journal, on a worker.
    fn start_player_edit_apply(&mut self, cx: &mut Context<Self>) {
        self.edit_error = None;
        let Some(edit) = self.player_edit.as_ref() else {
            return;
        };
        if matches!(edit.status, EditStatus::Applying | EditStatus::Undoing) {
            return;
        }
        let edits = match edit.edits() {
            Ok(edits) if !edits.is_empty() => edits,
            Ok(_) => {
                self.edit_error = Some(String::from("No field has been changed yet."));
                cx.notify();
                return;
            }
            Err(error) => {
                self.edit_error = Some(error);
                cx.notify();
                return;
            }
        };
        let Some(entry) = self.selected_entry().cloned() else {
            self.edit_error = Some(String::from("Select a save before editing."));
            cx.notify();
            return;
        };
        let Some(info) = entry.info.as_ref() else {
            self.edit_error = Some(String::from(
                "This save's identity could not be read, so it cannot be edited.",
            ));
            cx.notify();
            return;
        };
        if self
            .selected_snapshot()
            .is_some_and(|snapshot| saves_list::written_since_import(&entry, snapshot).is_some())
        {
            self.edit_error = Some(String::from(
                "The save was written after this snapshot. Update the catalog before applying an edit.",
            ));
            cx.notify();
            return;
        }
        let allow = info.known_build || edit.confirm_borrowed;
        if !allow {
            self.edit_error = Some(String::from(
                "This build has no registered layout. Confirm the borrowed-layout warning first.",
            ));
            cx.notify();
            return;
        }
        let save = entry.path.clone();
        let output = player_edit::edited_output_path(&save, "edited");
        let journal = player_edit::journal_path(&self.catalog_path, &save);
        if let Some(parent) = journal.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            self.edit_error = Some(format!("Couldn't create the journal folder: {error}"));
            cx.notify();
            return;
        }
        let uid = edit.uid;
        if let Some(edit) = self.player_edit.as_mut() {
            edit.status = EditStatus::Applying;
        }
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let result = fm_core::patch::apply(
                &save,
                &output,
                &edits,
                false,
                Some(&journal),
                allow,
            )
            .map(|report| PlayerEditOutcome {
                output: report.output,
                journal: Some(journal),
                edits: report.edits.iter().filter(|edit| edit.changed).count(),
                ms: started.elapsed().as_secs_f64() * 1000.0,
            })
            .map_err(|error| error.to_string());
            let _ = sender.send(Worker::PlayerEditApplied { uid, result });
        });
        cx.notify();
    }

    /// Reverse the last applied player edit through its journal.
    fn start_player_edit_undo(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.player_edit.as_ref() else {
            return;
        };
        let EditStatus::Applied {
            output, journal, ..
        } = &edit.status
        else {
            return;
        };
        let Some(journal) = journal.clone() else {
            self.edit_error = Some(String::from("This edit has no journal to undo."));
            cx.notify();
            return;
        };
        let uid = edit.uid;
        let undo_out = player_edit::edited_output_path(output, "undone");
        if let Some(edit) = self.player_edit.as_mut() {
            edit.status = EditStatus::Undoing;
        }
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let result = fm_core::patch::undo(&journal, &undo_out, false)
                .map(|report| PlayerEditOutcome {
                    output: report.path,
                    journal: None,
                    edits: report.edits,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                })
                .map_err(|error| error.to_string());
            let _ = sender.send(Worker::PlayerEditUndone { uid, result });
        });
        cx.notify();
    }

    /// Stage the confirmation of one built-in squad preset.
    fn ask_bulk_preset(&mut self, name: String, cx: &mut Context<Self>) {
        self.bulk_pending = Some(name);
        self.bulk_outcome = None;
        cx.notify();
    }

    /// Apply the pending preset to every player in the squad on a worker.
    fn start_bulk_apply(&mut self, cx: &mut Context<Self>) {
        let Some(name) = self.bulk_pending.clone() else {
            return;
        };
        let Some(entry) = self.selected_entry().cloned() else {
            self.bulk_outcome = Some(Err(String::from("Select a save before editing.")));
            cx.notify();
            return;
        };
        let Some(info) = entry.info.as_ref() else {
            self.bulk_outcome = Some(Err(String::from(
                "This save's identity could not be read, so it cannot be edited.",
            )));
            cx.notify();
            return;
        };
        if self
            .selected_snapshot()
            .is_some_and(|snapshot| saves_list::written_since_import(&entry, snapshot).is_some())
        {
            self.bulk_outcome = Some(Err(String::from(
                "The save was written after this snapshot. Update the catalog before a bulk edit.",
            )));
            cx.notify();
            return;
        }
        let mut uids: Vec<u32> = self
            .squad
            .rows()
            .iter()
            .filter(|row| {
                !self.bulk_first_team_only || row.cells.get(6).is_some_and(|slot| slot == "0")
            })
            .map(|row| row.uid as u32)
            .collect();
        uids.sort_unstable();
        uids.dedup();
        if uids.is_empty() {
            self.bulk_outcome = Some(Err(String::from(
                "No players are in the chosen squad scope.",
            )));
            cx.notify();
            return;
        }
        let Some(preset) = fm_core::patch::builtin_presets()
            .into_iter()
            .find(|preset| preset.name == name)
        else {
            self.bulk_outcome = Some(Err(format!("Unknown preset {name:?}.")));
            cx.notify();
            return;
        };
        let allow = info.known_build || self.bulk_confirm_borrowed;
        if !allow {
            self.bulk_outcome = Some(Err(String::from(
                "This build has no registered layout. Confirm the borrowed-layout warning first.",
            )));
            cx.notify();
            return;
        }
        let save = entry.path.clone();
        let output = player_edit::edited_output_path(&save, "bulk edited");
        let journal = player_edit::journal_path(&self.catalog_path, &save);
        if let Some(parent) = journal.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            self.bulk_outcome = Some(Err(format!("Couldn't create the journal folder: {error}")));
            cx.notify();
            return;
        }
        self.bulk_pending = None;
        self.bulk_running = true;
        self.bulk_outcome = None;
        self.bulk_save = Some(save.clone());
        let players = uids.len();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let result = fm_core::patch::apply_preset(
                &save,
                &output,
                &uids,
                &preset,
                false,
                Some(&journal),
                allow,
            )
            .map(|report| BulkEditOutcome {
                output: report.output,
                journal: Some(journal),
                edits: report.edits.iter().filter(|edit| edit.changed).count(),
                players,
                ms: started.elapsed().as_secs_f64() * 1000.0,
            })
            .map_err(|error| error.to_string());
            let _ = sender.send(Worker::BulkApplied { save, result });
        });
        cx.notify();
    }

    /// Reverse the last bulk edit through its journal.
    fn start_bulk_undo(&mut self, cx: &mut Context<Self>) {
        let Some(Ok(report)) = &self.bulk_outcome else {
            return;
        };
        let Some(journal) = report.journal.clone() else {
            return;
        };
        let undo_out = player_edit::edited_output_path(&report.output, "undone");
        let save = self.bulk_save.clone().unwrap_or_else(|| report.output.clone());
        self.bulk_running = true;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let result = fm_core::patch::undo(&journal, &undo_out, false)
                .map(|report| BulkEditOutcome {
                    output: report.path,
                    journal: None,
                    edits: report.edits,
                    players: 0,
                    ms: started.elapsed().as_secs_f64() * 1000.0,
                })
                .map_err(|error| error.to_string());
            let _ = sender.send(Worker::BulkUndone { save, result });
        });
        cx.notify();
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
    }

    /// Switch the table under the identity. A catalog view reads its rows on first sight, and
    /// keeps them when the reader switches back and forth.
    fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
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
    fn start_prune(&mut self, cx: &mut Context<Self>) {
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
    fn start_prune_dry_run(&mut self, cx: &mut Context<Self>) {
        let listing = self.prunable();
        let line = self.saves_pane.dry_run(listing);
        println!("fm-scoutr: {line}");
        cx.notify();
    }

    fn import_running(&self) -> bool {
        self.import
            .as_ref()
            .is_some_and(|import| import.error.is_none())
    }

    /// Import a save the game has written since its snapshot, when the reader opted in.
    ///
    /// The watcher already knows only that a folder changed. This compares the selected save's
    /// file time with the snapshot imported from it, and records the revision it tried so a
    /// failed import does not loop until the file is written again.
    fn maybe_auto_import(&mut self, cx: &mut Context<Self>) {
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

    fn start_import(&mut self, cx: &mut Context<Self>) {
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

    /// Schedule the FTS5 read only when the name, row kind or snapshot changes. Dropping the
    /// previous timer cancels an unstarted read; request ids discard stale reads already running.
    fn queue_name_query(&mut self, kind: &'static str, text: &str, cx: &mut Context<Self>) {
        if text.is_empty() {
            self.name_search = None;
            self.search_error = None;
            return;
        }
        let Some(save_id) = self.selected_snapshot_id() else {
            self.name_search = None;
            self.search_error = Some(String::from("the name search needs an imported snapshot"));
            return;
        };
        if self.name_search.as_ref().is_some_and(|search| {
            search.save_id == save_id && search.kind == kind && search.text == text
        }) {
            return;
        }

        self.search_error = None;
        self.name_request += 1;
        let request = self.name_request;
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        let query = text.to_owned();
        let timer = cx.background_executor().timer(NAME_DEBOUNCE);
        let debounce = cx.spawn(async move |_, _| {
            timer.await;
            thread::spawn(move || {
                let result = fm_store::Catalog::open_read_only(&path)
                    .and_then(|catalog| {
                        catalog.search_kind(save_id, kind, &query, MAX_SEARCH_MATCHES)
                    })
                    .map(|uids| uids.into_iter().collect())
                    .map_err(|error| error.to_string());
                let _ = sender.send(Worker::NameMatches { request, result });
            });
        });
        self.name_search = Some(NameSearch {
            request,
            save_id,
            kind,
            text: text.to_owned(),
            matches: None,
            _debounce: debounce,
        });
    }

    fn name_matches(&self) -> Option<&HashSet<i64>> {
        self.name_search.as_ref()?.matches.as_ref()
    }

    fn name_query_pending(&self) -> bool {
        self.name_search
            .as_ref()
            .is_some_and(|search| search.matches.is_none())
    }

    fn refilter_catalog(&mut self, view: CatalogView, cx: &mut Context<Self>) {
        let search = self.inputs.search.read(cx).value().to_string();
        let search = search.trim();
        self.queue_name_query(view.table(), search, cx);
        let visible: Vec<u32> = if search.is_empty() {
            (0..self.catalog_rows.len() as u32).collect()
        } else {
            match self.name_matches() {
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
                cx.notify();
            });
        }
        cx.notify();
    }

    fn refilter_players(&mut self, cx: &mut Context<Self>) {
        let [
            search,
            club,
            position,
            ca_min,
            ca_max,
            pa_min,
            pa_max,
            age_min,
            age_max,
            wage_max,
            contract_before,
            value_max,
            familiarity_min,
        ] = self.inputs.texts(cx);
        let filter = match PlayerFilter::parse(FilterFields {
            search: &search,
            club: &club,
            position: &position,
            ca_min: &ca_min,
            ca_max: &ca_max,
            pa_min: &pa_min,
            pa_max: &pa_max,
            age_min: &age_min,
            age_max: &age_max,
            wage_max: &wage_max,
            contract_before: &contract_before,
            value_max: &value_max,
            familiarity_min: &familiarity_min,
            my_club: self.my_club_filter,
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
        self.queue_name_query("players", &search, cx);
        let my_club_uid = if self.my_club_filter {
            self.managed_club.as_ref().map(|(uid, _)| i64::from(*uid))
        } else {
            None
        };
        self.visible = Rc::new(if search.is_empty() {
            self.filter.apply(&self.players, None, my_club_uid)
        } else {
            self.name_matches()
                .map(|uids| self.filter.apply(&self.players, Some(uids), my_club_uid))
                .unwrap_or_default()
        });
        if let Some(table) = self.table.clone() {
            let visible = self.visible.clone();
            table.update(cx, |state, cx| {
                // The delegate keeps the sort it holds: a filter reorders what it keeps.
                state.delegate_mut().show(visible);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// Write the visible rows to a CSV beside the catalog, with the same columns as the table.
    fn export_csv(&mut self, cx: &mut Context<Self>) {
        let result = self.write_csv();
        match &result {
            Ok(message) => println!("fm-scoutr: {message}"),
            Err(error) => println!("fm-scoutr: CSV export failed: {error}"),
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
    cx: &Context<FmScoutr>,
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
    cx: &Context<FmScoutr>,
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
    fm_scoutr,
    [
        ShowPlayers,
        ShowClubs,
        ShowStaff,
        ShowCompare,
        ShowSaves,
        ShowTables,
        ShowSquad,
        ToggleSidebar
    ]
);

/// Bind the table shortcuts. They are actions rather than a key handler on the window so they
/// fire wherever the focus sits: a key handler only sees keys once a node on the focus path
/// listens for them, and a search box takes the focus the moment it is clicked.
pub fn bind_switcher_keys(cx: &mut App, view: WeakEntity<FmScoutr>) {
    cx.bind_keys([
        KeyBinding::new("alt-1", ShowPlayers, None),
        KeyBinding::new("alt-2", ShowClubs, None),
        KeyBinding::new("alt-3", ShowStaff, None),
        KeyBinding::new("alt-4", ShowCompare, None),
        KeyBinding::new("alt-5", ShowSaves, None),
        KeyBinding::new("alt-6", ShowTables, None),
        KeyBinding::new("alt-7", ShowSquad, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
    ]);
    let sidebar = view.clone();
    cx.on_action(move |_: &ToggleSidebar, cx| {
        let _ = sidebar.update(cx, |this, cx| {
            this.sidebar_collapsed = !this.sidebar_collapsed;
            cx.notify();
        });
    });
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

impl Render for FmScoutr {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .items_start()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_sidebar(window, cx))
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
