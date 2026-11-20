//! The window: the save list, the import progress and the imported players.
//!
//! Everything that can take longer than a frame — reading saves, importing one, decoding the
//! player rows — runs on its own thread and reports back through one channel that a single
//! gpui task drains. That keeps the import's thirty seconds off the UI thread without moving
//! any reader or store logic into the app.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;

use fm_core::SaveInfo;
use fm_store::{PlayerRow, Progress, Snapshot};
use gpui::{
    AnyElement, ClickEvent, Context, IntoElement, Render, Window, div, prelude::*, px, relative,
    uniform_list,
};
use gpui_component::{ActiveTheme, Disableable, button::Button, h_flex, v_flex};

use crate::saves::{self, SaveEntry};

/// How often the window looks for work finished on another thread. Fast enough that each
/// imported table's progress line appears as it lands, cheap enough to cost nothing while idle.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(40);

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

pub struct FmScout {
    started: Instant,
    catalog_path: PathBuf,
    catalog_error: Option<String>,
    saves: Vec<SaveEntry>,
    scanning: bool,
    snapshots: Vec<Snapshot>,
    selected: Option<usize>,
    import: Option<ImportState>,
    players: Vec<PlayerRow>,
    players_state: PlayersState,
    loaded_for: Option<i64>,
    events: Receiver<Worker>,
    sender: Sender<Worker>,
}

impl FmScout {
    pub fn new(catalog_path: PathBuf, started: Instant, cx: &mut Context<Self>) -> Self {
        let (sender, events) = mpsc::channel();
        let mut this = Self {
            started,
            catalog_path,
            catalog_error: None,
            saves: Vec::new(),
            scanning: true,
            snapshots: Vec::new(),
            selected: None,
            import: None,
            players: Vec::new(),
            players_state: PlayersState::Empty,
            loaded_for: None,
            events,
            sender,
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
            let event =
                match fm_store::Catalog::open_read_only(&path).and_then(|catalog| catalog.snapshots())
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
                        self.players = rows;
                        self.players_state = PlayersState::Ready { save_id, ms };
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
        let canonical = entry.path.canonicalize().unwrap_or_else(|_| entry.path.clone());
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
        self.players.clear();
        self.players_state = PlayersState::Empty;
        self.loaded_for = None;
        self.load_selected_snapshot();
        cx.notify();
    }

    /// Follow the selection into the catalog: load the snapshot the selected save was imported
    /// as, or say there is none.
    fn load_selected_snapshot(&mut self) {
        let Some(save_id) = self.selected_snapshot_id() else {
            self.players.clear();
            self.players_state = PlayersState::Empty;
            self.loaded_for = None;
            return;
        };
        if self.loaded_for == Some(save_id) {
            return;
        }
        self.loaded_for = Some(save_id);
        self.players.clear();
        self.players_state = PlayersState::Loading;
        let path = self.catalog_path.clone();
        let sender = self.sender.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let event =
                match fm_store::Catalog::open_read_only(&path).and_then(|catalog| catalog.players(save_id))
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

    fn render_main(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = match self.selected_entry() {
            Some(entry) => {
                let entry = entry.clone();
                self.render_selected(entry, cx)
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

    fn render_selected(&mut self, entry: SaveEntry, cx: &mut Context<Self>) -> AnyElement {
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
            .child(self.render_players(cx))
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
        let matches = v_flex()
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
            );
        v_flex()
            .gap_2()
            .child(matches)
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
                        "An import reads this save into the catalog and takes about 30 seconds; the \
                         window keeps working while it runs.",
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

    fn render_players(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let summary: String = match &self.players_state {
            PlayersState::Ready { save_id, ms } => format!(
                "{} rows from snapshot {save_id}, read in {ms:.0} ms",
                self.players.len()
            ),
            _ => String::from("name · club · age · CA · PA"),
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
            PlayersState::Ready { .. } if self.players.is_empty() => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("The snapshot holds no player rows.")
                .into_any_element(),
            PlayersState::Ready { .. } => self.render_player_rows(cx),
        };
        v_flex()
            .flex_1()
            .min_h(px(0.))
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .items_baseline()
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
                    ),
            )
            .child(self.render_player_header(cx))
            .child(div().flex_1().min_h(px(0.)).child(body))
            .into_any_element()
    }

    fn render_player_header(&self, cx: &Context<Self>) -> AnyElement {
        h_flex()
            .gap_2()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(div().flex_1().child("Name"))
            .child(div().w(px(240.)).child("Club"))
            .child(div().w(px(48.)).text_right().child("Age"))
            .child(div().w(px(48.)).text_right().child("CA"))
            .child(div().w(px(48.)).text_right().child("PA"))
            .into_any_element()
    }

    fn render_player_rows(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.players.len();
        uniform_list(
            "players",
            count,
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _window, cx| {
                    let mut items = Vec::with_capacity(range.len());
                    for index in range {
                        let Some(player) = this.players.get(index) else {
                            continue;
                        };
                        items.push(player_row(player, index, cx));
                    }
                    items
                },
            ),
        )
        .h_full()
        .into_any_element()
    }
}

fn player_row(player: &PlayerRow, index: usize, cx: &mut Context<FmScout>) -> AnyElement {
    h_flex()
        .id(("player-row", index))
        .w_full()
        .gap_2()
        .px_2()
        .py_1()
        .text_sm()
        .when(index % 2 == 1, |row| row.bg(cx.theme().list_even))
        .child(div().flex_1().truncate().child(player.name.clone()))
        .child(
            div()
                .w(px(240.))
                .truncate()
                .text_color(cx.theme().muted_foreground)
                .child(
                    player
                        .club
                        .clone()
                        .unwrap_or_else(|| String::from("no club")),
                ),
        )
        .child(
            div()
                .w(px(48.))
                .text_right()
                .child(player.age.map(|age| age.to_string()).unwrap_or_default()),
        )
        .child(
            div()
                .w(px(48.))
                .text_right()
                .child(player.current_ability.to_string()),
        )
        .child(
            div()
                .w(px(48.))
                .text_right()
                .child(
                    player
                        .potential_ability
                        .map(|ability| ability.to_string())
                        .unwrap_or_else(|| String::from("—")),
                ),
        )
        .into_any_element()
}

impl Render for FmScout {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .items_start()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_sidebar(cx))
            .child(self.render_main(cx))
    }
}
