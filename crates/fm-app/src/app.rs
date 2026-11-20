//! The window: the save list, the import progress and the players table.
//!
//! Everything that can take longer than a frame — reading saves, importing one, decoding the
//! player rows — runs on its own thread and reports back through one channel that a single
//! gpui task drains. That keeps the import's minute off the UI thread without moving any reader
//! or store logic into the app. Filtering runs on the UI thread because it is one FTS5 query
//! and one pass over the rows already in memory.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;

use fm_core::SaveInfo;
use fm_store::{PlayerRow, Progress, Snapshot};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, IntoElement, Render, Subscription, Window,
    div, prelude::*, px, relative,
};
use gpui_component::input::InputState;
use gpui_component::table::Table;
use gpui_component::{ActiveTheme, Disableable, Sizable, button::Button, h_flex, v_flex};

use crate::filters::{FilterFields, PlayerFilter, PlayerView, csv_line, CSV_HEADER, slug};
use crate::players_table::{self, PlayerTableState};
use crate::saves::{self, SaveEntry};

/// How often the window looks for work finished on another thread. Fast enough that each
/// imported table's progress line appears as it lands, cheap enough to cost nothing while idle.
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
}

struct ImportState {
    completed: usize,
    total: usize,
    table: String,
    rows: usize,
    lines: Vec<String>,
    error: Option<String>,
}

enum PlayersState {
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
    snapshots: Vec<Snapshot>,
    selected: Option<usize>,
    import: Option<ImportState>,
    players: Rc<Vec<PlayerView>>,
    visible: Rc<Vec<u32>>,
    table: Option<Entity<PlayerTableState>>,
    players_state: PlayersState,
    loaded_for: Option<i64>,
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
            snapshots: Vec::new(),
            selected: None,
            import: None,
            players: Rc::new(Vec::new()),
            visible: Rc::new(Vec::new()),
            table: None,
            players_state: PlayersState::Empty,
            loaded_for: None,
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
                    }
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
                    self.load_selected_snapshot();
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
                        self.players_state = PlayersState::Ready { save_id, ms };
                        self.refilter(cx);
                    }
                }
                Worker::PlayersFailed { save_id, error } => {
                    println!("fm-scout: reading snapshot {save_id} failed: {error}");
                    if Some(save_id) == self.selected_snapshot_id() {
                        self.players_state = PlayersState::Failed(error);
                    }
                }
            }
        }
        cx.notify();
    }

    fn selected_entry(&self) -> Option<&SaveEntry> {
        self.selected.and_then(|index| self.saves.get(index))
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

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.saves.get(index).is_none() {
            return;
        }
        self.selected = Some(index);
        self.clear_players();
        self.load_selected_snapshot();
        cx.notify();
    }

    fn clear_players(&mut self) {
        self.players = Rc::new(Vec::new());
        self.visible = Rc::new(Vec::new());
        self.table = None;
        self.players_state = PlayersState::Empty;
        self.loaded_for = None;
        self.export = None;
    }

    /// Follow the selection into the catalog: load the snapshot the selected save was imported
    /// as, or say there is none.
    fn load_selected_snapshot(&mut self) {
        let Some(save_id) = self.selected_snapshot_id() else {
            self.clear_players();
            return;
        };
        if self.loaded_for == Some(save_id) {
            return;
        }
        self.clear_players();
        self.loaded_for = Some(save_id);
        self.players_state = PlayersState::Loading;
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
            let result = fm_store::Catalog::open(&path).and_then(|mut catalog| {
                let id = catalog.ingest(&save, |progress| {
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

    /// Rebuild the visible indices from the inputs, asking the catalog's FTS5 index for the
    /// names the search box holds.
    fn refilter(&mut self, cx: &mut Context<Self>) {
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
                state.delegate_mut().visible = visible;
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
        let path = directory.join(format!("{}-players.csv", slug(&name)));
        let mut csv = String::with_capacity(self.visible.len() * 48 + CSV_HEADER.len());
        csv.push_str(CSV_HEADER);
        csv.push('\n');
        for &index in self.visible.iter() {
            if let Some(player) = self.players.get(index as usize) {
                csv.push_str(&csv_line(&player.row));
                csv.push('\n');
            }
        }
        std::fs::write(&path, csv).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(format!(
            "Exported {} rows to {}",
            self.visible.len(),
            path.display()
        ))
    }

    fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let rows = self
            .saves
            .iter()
            .enumerate()
            .map(|(index, entry)| self.render_save_row(index, entry, selected == Some(index), cx))
            .collect::<Vec<_>>();
        let list: AnyElement = if rows.is_empty() {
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
            v_flex().gap_1().children(rows).into_any_element()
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

    fn render_save_row(
        &self,
        index: usize,
        entry: &SaveEntry,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let identity = match &entry.info {
            Some(info) => format!(
                "{}  ·  {}",
                info.game,
                info.game_date
                    .map(|date| date.to_string())
                    .unwrap_or_else(|| String::from("date unreadable"))
            ),
            None => String::from("metadata unreadable"),
        };
        let mut row = v_flex()
            .id(("save", index))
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
                    .child(entry.name.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(identity),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(match &entry.info {
                        Some(info) => format!("{}  ·  {}", entry.file_name, info.build),
                        None => entry.file_name.clone(),
                    }),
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
            match self.selected_snapshot_id() {
                Some(id) => div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("Snapshot {id} holds this save"))
                    .into_any_element(),
                None => div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("This save is not in the catalog yet")
                    .into_any_element(),
            }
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
        content
            .child(self.render_import_action(cx))
            .child(self.render_players(window, cx))
            .into_any_element()
    }

    fn render_identity(
        &self,
        entry: &SaveEntry,
        info: &SaveInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let coverage = if info.known_build {
            "registered build: this reader carries its layouts"
        } else {
            "unregistered build: layouts are borrowed from the registered build"
        };
        let date = info
            .game_date
            .map(|date| date.to_string())
            .unwrap_or_else(|| String::from("unreadable"));
        let not_ported = fm_core::tables::NOT_PORTED.join(", ");
        v_flex()
            .gap_2()
            .child(
                v_flex()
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
                                "{} {}  ·  {}  ·  {} MB",
                                info.game,
                                info.build,
                                date,
                                entry.size_bytes / 1_000_000
                            )),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(entry.path.display().to_string()),
            )
            .child(
                h_flex()
                    .gap_2()
                    .text_xs()
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(if info.known_build {
                                cx.theme().primary
                            } else {
                                cx.theme().secondary
                            })
                            .text_color(if info.known_build {
                                cx.theme().primary_foreground
                            } else {
                                cx.theme().secondary_foreground
                            })
                            .child(coverage),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(cx.theme().secondary)
                            .text_color(cx.theme().secondary_foreground)
                            .child(format!(
                                "{} of {} tables ported",
                                fm_core::tables::IMPLEMENTED.len(),
                                fm_core::tables::IMPLEMENTED.len()
                                    + fm_core::tables::NOT_PORTED.len()
                            )),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(cx.theme().secondary)
                            .text_color(cx.theme().secondary_foreground)
                            .child(format!("{} sections", info.section_schemas.len())),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("Not ported yet: {not_ported}")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "Database {}  ·  identity read in {:.1} ms",
                        info.db_version, entry.read_ms
                    )),
            )
            .into_any_element()
    }

    fn render_import_action(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let imported = self.selected_snapshot_id();
        let importing = self.import.is_some();
        let label = match (imported, importing) {
            (Some(id), false) => format!("Re-import this save (snapshot {id} is imported)"),
            (None, false) => String::from("Import this save into the catalog"),
            (_, true) => String::from("Importing…"),
        };
        h_flex()
            .gap_3()
            .items_center()
            .child(
                Button::new("import")
                    .outline()
                    .label(label)
                    .disabled(importing)
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.start_import(cx);
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .flex_1()
                    .min_w(px(0.))
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "A fresh import reads 20 tables into the catalog and takes tens of \
                         seconds; the window keeps working while it runs.",
                    ),
            )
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

    fn render_players(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let total = self.players.len();
        let visible = self.visible.len();
        let summary = match &self.players_state {
            PlayersState::Ready { save_id, ms } => format!(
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
            PlayersState::Empty => {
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
            PlayersState::Loading => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Decoding the player rows from the catalog…")
                .into_any_element(),
            PlayersState::Failed(error) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(format!("Could not read the players: {error}"))
                .into_any_element(),
            PlayersState::Ready { .. } => self.render_table(window, cx),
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
