//! The window: the save list, the import progress and the players table.
//!
//! Everything that can take longer than a frame — reading saves, importing one, decoding the
//! player rows — runs on its own thread and reports back through one channel that a single
//! gpui task drains. That keeps the import's minute off the UI thread without moving any reader
//! or store logic into the app. The name query runs on a worker; the window filters the rows
//! already in memory when the matching uids arrive.
//!
//! [`FmScoutr`] and its constructor live here; what it does is split by concern. `worker` holds
//! the messages and the one place they are applied, `selection` the save list, `import` the
//! catalog's snapshots, `snapshot` the rows read from one, `tabs` the other tabs' reads, `edit`
//! the two writes, `keys` the shortcuts and `state` the small types they share. `render/` is the
//! markup.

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
mod edit_tests;
#[cfg(test)]
mod manage_tests;
#[cfg(test)]
mod players_tests;
#[cfg(test)]
mod ui_tests;
#[cfg(test)]
mod view_tests;

mod edit;
mod import;
mod keys;
mod manage;
pub(crate) mod player_profile_data;
mod render;
mod saved_filters;
mod selection;
mod shortlist;
mod sidebar_animation;
mod snapshot;
mod state;
mod table_fit;
mod tabs;
#[cfg(test)]
mod tests;
mod worker;

use player_profile_data::ProfileSection;

use edit::*;
pub use keys::bind_switcher_keys;
use selection::*;
use state::*;
use worker::*;

use crate::catalog_table::{self, CatalogTableState};
use crate::club_profile::ClubProfile;
use crate::compare_view::{self, CompareRead, KeysState, PairState, Picker};
use crate::dashboard_view;
use crate::filters::{CSV_HEADER, FilterFields, PlayerFilter, PlayerView, csv_line, slug};
use crate::fixtures_view;
use crate::graphics::Graphics;
use crate::i18n::{self, Language};
use crate::icons::Glyph;
use crate::labels;
use crate::manage_boards;
use crate::manage_forms;
use crate::manage_view;
use crate::notes::{self, NoteKind};
use crate::player_compare::{ComparePlayer, PlayerComparison};
use crate::player_edit::{self, EditStatus, PlayerEdit};
use crate::players_table::{self, PlayerTableState};
use crate::preferences::{self, Preferences};
use crate::saves::{self, SaveEntry};
use crate::saves_list::{self, Group};
use crate::saves_view::{self, SavesView};
use crate::squad_view;
use crate::staff_profile::StaffProfile;
use crate::tables_view::{self, TableState, TablesView};
use crate::tactical_ai;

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

/// One preloaded browsable catalog table (Clubs or Staff) and its UI state.
pub(crate) struct CatalogSlot {
    pub(crate) rows: Rc<Vec<CatalogRow>>,
    pub(crate) visible: Rc<Vec<u32>>,
    pub(crate) table: Option<Entity<CatalogTableState>>,
    pub(crate) table_subscription: Option<Subscription>,
    pub(crate) state: LoadState,
    pub(crate) headers: &'static [&'static str],
    pub(crate) loaded_for: Option<i64>,
}

impl CatalogSlot {
    pub(crate) fn new() -> Self {
        Self {
            rows: Rc::new(Vec::new()),
            visible: Rc::new(Vec::new()),
            table: None,
            table_subscription: None,
            state: LoadState::Empty,
            headers: &[],
            loaded_for: None,
        }
    }

    pub(super) fn clear(&mut self) {
        self.rows = Rc::new(Vec::new());
        self.visible = Rc::new(Vec::new());
        self.table = None;
        self.table_subscription = None;
        self.state = LoadState::Empty;
        self.headers = &[];
        self.loaded_for = None;
    }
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
    /// The careers currently expanded in the sidebar, by container name. Starts empty so all
    /// careers begin minimized on launch.
    pub(super) expanded_careers: HashSet<String>,
    /// Careers whose full save list (beyond `DEFAULT_VISIBLE_SAVES`) is expanded in the sidebar.
    pub(super) expanded_save_lists: HashSet<String>,
    snapshots: Vec<Snapshot>,
    selected: Option<usize>,
    /// The metadata captured when the reader requested removal (never a mutable index).
    remove_pending: Option<SaveEntry>,
    remove_running: Option<PathBuf>,
    remove_message: Option<Result<String, String>>,
    sidebar_collapsed: bool,
    /// Where the save list was scrolled, kept while the sidebar is folded away.
    sidebar_scroll: gpui::ScrollHandle,
    /// The window size and rem size the sidebar was last drawn at: a change scrolls the
    /// selected save back into view.
    sidebar_layout: Option<(f32, f32, f32)>,
    /// Frames left in which to scroll the selected save into view after such a change.
    sidebar_follow: u8,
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
    /// Save-local nation ID to display name map for the loaded snapshot.
    pub(super) nations_map: Rc<HashMap<i64, String>>,
    /// Player row uid to the game's person uid, for portraits outside the players table.
    person_uids: HashMap<i64, i64>,
    /// A folder change arrived while a scan was running; run it again when that one ends.
    rescan_pending: bool,
    visible: Rc<Vec<u32>>,
    table: Option<Entity<PlayerTableState>>,
    player_table_subscription: Option<Subscription>,
    /// Whether the Players optional-column picker popover is open.
    pub(super) show_column_picker: bool,
    player_profile: Option<OpenPlayerProfile>,
    player_profile_all_fields: bool,
    player_profile_section: ProfileSection,
    player_history: Option<PlayerHistory>,
    player_progression: Option<PlayerProgression>,
    /// The player chosen for a comparison, and the pair once the second one is picked.
    compare_candidate: Option<ComparePlayer>,
    player_comparison: Option<PlayerComparison>,
    compare_error: Option<String>,
    /// The staged edit of the player currently open, if any.
    player_edit: Option<PlayerEdit>,
    edit_error: Option<String>,
    /// The squad preset awaiting confirmation, and the last bulk outcome for this save.
    bulk_pending: Option<String>,
    /// Custom bulk edit preset staged from the Squad tab, if any.
    custom_bulk_open: bool,
    custom_bulk_field: &'static str,
    custom_bulk_op: fm_core::patch::PresetOp,
    custom_bulk_value: Entity<InputState>,
    custom_bulk_preset: Option<fm_core::patch::Preset>,
    custom_preset_name: Entity<InputState>,
    custom_preset_draft: Vec<crate::custom_presets::SavedPresetField>,
    custom_field_filter: Entity<InputState>,
    custom_presets: crate::custom_presets::CustomPresets,
    custom_presets_path: PathBuf,
    custom_presets_error: Option<String>,
    /// Offline Best XI solver state inside the Squad tab.
    best_xi_open: bool,
    best_xi_formation: &'static str,
    best_xi_first_team_only: bool,
    best_xi: Option<tactical_ai::BestXiResult>,
    /// Extra club counts read alongside Squad (active typed injuries & players loaned out).
    squad_injured_count: usize,
    squad_loaned_out_count: usize,
    bulk_confirm_borrowed: bool,
    bulk_first_team_only: bool,
    bulk_outcome: Option<Result<EditOutcome, String>>,
    bulk_running: bool,
    /// The step the running squad preset has reached, as its worker names them.
    bulk_phase: Option<fm_core::patch::Phase>,
    /// The step the running player edit has reached, and the player it is for.
    player_edit_phase: Option<(u32, fm_core::patch::Phase)>,
    bulk_save: Option<PathBuf>,
    players_state: LoadState,
    loaded_for: Option<i64>,
    /// The source file and stamp for the last unified `.fm` preload (managed club, squad,
    /// fixtures, dashboard).
    save_preload_source: Option<(PathBuf, Option<SystemTime>)>,
    /// The source file and stamp for the last managed-club read. Late results for another
    /// career or an older file revision must never highlight the current career's players.
    managed_club_source: Option<(PathBuf, Option<SystemTime>)>,
    managed_club: Option<(u32, String)>,
    highlight_my_club: bool,
    pub(super) clubs_catalog: CatalogSlot,
    pub(super) staff_catalog: CatalogSlot,
    compare: compare_view::CompareView,
    squad: squad_view::SquadView,
    /// The staff member a Staff row click opened, read-only.
    staff_profile: Option<StaffProfile>,
    club_profile: Option<ClubProfile>,
    /// Active tab index in the Club Profile drawer.
    pub(super) club_profile_tab: usize,
    saves_pane: SavesView,
    tables: TablesView,
    dashboard: dashboard_view::DashboardView,
    fixtures: fixtures_view::FixturesView,
    manage: manage_view::ManageView,
    manage_active_run_id: Option<u64>,
    manage_search_input: Entity<InputState>,
    manage_param_inputs: HashMap<String, Entity<InputState>>,
    manage_struct_inputs: HashMap<String, (Entity<InputState>, Entity<InputState>)>,
    manage_raw_json_params: HashSet<String>,
    manage_param_subscriptions: Vec<Subscription>,
    bridge_addr_input: Entity<InputState>,
    edit_journals: Vec<manage_view::JournalItem>,
    journal_undo_running: Option<PathBuf>,
    journal_undo_outcome: Option<(PathBuf, Result<EditOutcome, String>)>,
    /// Per-career notes for players and clubs.
    notes: notes::Notes,
    notes_path: PathBuf,
    notes_error: Option<String>,
    note_input: Entity<InputState>,
    note_target: Option<(NoteKind, i64)>,
    /// Live shortlist synchronization state.
    shortlist_sync_running: bool,
    shortlist_sync_status: Option<Result<String, String>>,
    /// Global Ctrl+K command palette.
    palette_open: bool,
    palette_input: Entity<InputState>,
    palette_selected: usize,
    /// Periodic live bridge poll tick counter (125 * 40ms = 5s).
    live_poll_ticks: u16,
    inputs: Inputs,
    show_ability_filters: bool,
    show_more_filters: bool,
    /// The Players filter that keeps only the human manager's club.
    my_club_filter: bool,
    /// When managing a club whose gender is known (`0` = men's, `1` = women's), hide players at
    /// opposite-gender clubs while keeping free agents.
    same_gender_filter: bool,
    /// The reader's starred players per career, its file, and the last failure to write it.
    shortlist: crate::shortlist::Shortlist,
    shortlist_path: PathBuf,
    shortlist_error: Option<String>,
    /// The Players filter that keeps only the selected career's starred players.
    shortlist_filter: bool,
    /// Named filter combinations, their file, the name being typed and the last write failure.
    saved_filters: crate::saved_filters::SavedFilters,
    saved_filters_path: PathBuf,
    saved_filters_error: Option<String>,
    saved_filter_name: Entity<InputState>,
    show_saved_filters: bool,
    filter: PlayerFilter,
    filter_error: Option<String>,
    search_error: Option<String>,
    name_search: Option<NameSearch>,
    name_request: u64,
    export: Option<Result<String, String>>,
    events: Receiver<Worker>,
    sender: Sender<Worker>,
    _subscriptions: Vec<Subscription>,
    /// The measured height of the Players and Clubs/Staff tables; see [`table_fit`].
    table_fit: Rc<table_fit::TableFit>,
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
        let mut subscriptions: Vec<Subscription> = inputs
            .all()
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
        #[cfg(test)]
        let shortlist_path = catalog_path.with_extension("shortlist.json");
        #[cfg(not(test))]
        let shortlist_path = crate::shortlist::data_path();
        let shortlist = crate::shortlist::load_from(&shortlist_path);
        #[cfg(test)]
        let saved_filters_path = catalog_path.with_extension("saved-filters.json");
        #[cfg(not(test))]
        let saved_filters_path = crate::saved_filters::config_path();
        let saved_filters = crate::saved_filters::load_from(&saved_filters_path);
        #[cfg(test)]
        let custom_presets_path = catalog_path.with_extension("custom-presets.json");
        #[cfg(not(test))]
        let custom_presets_path = crate::custom_presets::config_path();
        let custom_presets = crate::custom_presets::load_from(&custom_presets_path);
        #[cfg(test)]
        let notes_path = catalog_path.with_extension("notes.json");
        #[cfg(not(test))]
        let notes_path = notes::data_path();
        let notes = notes::load_from(&notes_path);
        let saved_filter_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Name this filter"));
        let manage_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search all actions (name, domain, description)…")
        });
        let custom_bulk_value = cx.new(|cx| {
            let mut state =
                InputState::new(window, cx).placeholder("Value (e.g. 10000, 180, or 1)");
            state.set_value(String::from("10000"), window, cx);
            state
        });
        let custom_preset_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Preset name (e.g. Match Ready)"));
        let custom_field_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter 63 writable fields…"));
        let note_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add a career note…"));
        let palette_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Jump to tab, player, club, or any of the 158 actions…")
        });
        subscriptions.push(cx.subscribe(
            &custom_field_filter,
            |_this, _, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe(
            &palette_input,
            |this, _, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    this.palette_selected = 0;
                    cx.notify();
                }
            },
        ));
        let initial_bridge_addr = display_preferences.bridge_addr.clone();
        let bridge_addr_input = cx.new(|cx| {
            let mut state =
                InputState::new(window, cx).placeholder(fm_mcp::game::bridge::DEFAULT_ADDR);
            if !initial_bridge_addr.is_empty() {
                state.set_value(initial_bridge_addr, window, cx);
            }
            state
        });
        subscriptions.push(cx.subscribe(
            &manage_search_input,
            |this, entity, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    this.manage.search_query = entity.read(cx).value().to_string();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &bridge_addr_input,
            window,
            |this, _, event: &gpui_component::input::InputEvent, _window, cx| {
                if matches!(event, gpui_component::input::InputEvent::PressEnter { .. }) {
                    this.save_bridge_addr_setting(cx);
                }
            },
        ));
        // The Save button follows the name as it is typed, and Enter saves.
        subscriptions.push(cx.subscribe_in(
            &saved_filter_name,
            window,
            |this, _, event: &gpui_component::input::InputEvent, window, cx| match event {
                gpui_component::input::InputEvent::Change => cx.notify(),
                gpui_component::input::InputEvent::PressEnter { .. } => {
                    this.save_current_filter(window, cx);
                }
                _ => {}
            },
        ));
        let mut this = Self {
            started,
            catalog_path,
            catalog_error: None,
            saves: Vec::new(),
            scanning: true,
            save_watch: Self::start_save_watch(sender.clone(), roots),
            save_folder_pending: false,
            save_folder_error: None,
            expanded_careers: HashSet::new(),
            expanded_save_lists: HashSet::new(),
            snapshots: Vec::new(),
            selected: None,
            remove_pending: None,
            remove_running: None,
            remove_message: None,
            sidebar_collapsed: false,
            sidebar_scroll: gpui::ScrollHandle::default(),
            sidebar_layout: None,
            sidebar_follow: 0,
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
            nations_map: Rc::new(HashMap::new()),
            person_uids: HashMap::new(),
            rescan_pending: false,
            visible: Rc::new(Vec::new()),
            table: None,
            player_table_subscription: None,
            show_column_picker: false,
            player_profile: None,
            player_profile_all_fields: false,
            player_profile_section: ProfileSection::default(),
            player_history: None,
            player_progression: None,
            compare_candidate: None,
            player_comparison: None,
            compare_error: None,
            player_edit: None,
            edit_error: None,
            bulk_pending: None,
            custom_bulk_open: false,
            custom_bulk_field: "condition",
            custom_bulk_op: fm_core::patch::PresetOp::Set(10_000),
            custom_bulk_value,
            custom_bulk_preset: None,
            custom_preset_name,
            custom_preset_draft: Vec::new(),
            custom_field_filter,
            custom_presets,
            custom_presets_path,
            custom_presets_error: None,
            best_xi_open: false,
            best_xi_formation: "4-3-3",
            best_xi_first_team_only: true,
            best_xi: None,
            squad_injured_count: 0,
            squad_loaned_out_count: 0,
            bulk_confirm_borrowed: false,
            bulk_first_team_only: true,
            bulk_outcome: None,
            bulk_running: false,
            bulk_phase: None,
            player_edit_phase: None,
            bulk_save: None,
            players_state: LoadState::Empty,
            loaded_for: None,
            save_preload_source: None,
            managed_club_source: None,
            managed_club: None,
            highlight_my_club: true,
            clubs_catalog: CatalogSlot::new(),
            staff_catalog: CatalogSlot::new(),
            compare: compare_view::CompareView::new(),
            squad: squad_view::SquadView::new(),
            staff_profile: None,
            club_profile: None,
            club_profile_tab: 0,
            saves_pane: SavesView::new(),
            tables: TablesView::new(),
            dashboard: dashboard_view::DashboardView::new(),
            fixtures: fixtures_view::FixturesView::new(),
            manage: manage_view::ManageView::new(),
            manage_active_run_id: None,
            manage_search_input,
            manage_param_inputs: HashMap::new(),
            manage_struct_inputs: HashMap::new(),
            manage_raw_json_params: HashSet::new(),
            manage_param_subscriptions: Vec::new(),
            bridge_addr_input,
            edit_journals: Vec::new(),
            journal_undo_running: None,
            journal_undo_outcome: None,
            notes,
            notes_path,
            notes_error: None,
            note_input,
            note_target: None,
            shortlist_sync_running: false,
            shortlist_sync_status: None,
            palette_open: false,
            palette_input,
            palette_selected: 0,
            live_poll_ticks: 0,
            inputs,
            show_ability_filters: false,
            show_more_filters: false,
            my_club_filter: false,
            same_gender_filter: true,
            shortlist,
            shortlist_path,
            shortlist_error: None,
            shortlist_filter: false,
            saved_filters,
            saved_filters_path,
            saved_filters_error: None,
            saved_filter_name,
            show_saved_filters: false,
            filter: PlayerFilter::default(),
            filter_error: None,
            search_error: None,
            name_search: None,
            name_request: 0,
            export: None,
            events,
            sender,
            _subscriptions: subscriptions,
            table_fit: Rc::default(),
        };
        manage::apply_initial_engine_preferences(&this.display_preferences);
        this.rebuild_manage_param_inputs(window, cx);
        this.start_snapshots_scan();
        this.start_graphics_scan();
        this.start_save_scan(roots);
        this.start_polling(cx);
        apply_appearance(&this.display_preferences, window, cx);
        this
    }

    pub(super) fn catalog(&self, view: CatalogView) -> &CatalogSlot {
        match view {
            CatalogView::Clubs => &self.clubs_catalog,
            CatalogView::Staff => &self.staff_catalog,
        }
    }

    pub(super) fn catalog_mut(&mut self, view: CatalogView) -> &mut CatalogSlot {
        match view {
            CatalogView::Clubs => &mut self.clubs_catalog,
            CatalogView::Staff => &mut self.staff_catalog,
        }
    }

    /// Toggle an optional column in the Players table, persist display preferences, and rebuild
    /// the table with the updated column set.
    pub(super) fn toggle_player_column(&mut self, key: &str, cx: &mut Context<Self>) {
        let columns = &mut self.display_preferences.player_columns;
        if let Some(position) = columns.iter().position(|existing| existing == key) {
            columns.remove(position);
        } else {
            columns.push(key.to_owned());
        }
        columns.sort_by_key(|col| {
            preferences::OPTIONAL_PLAYER_COLUMNS
                .iter()
                .position(|&known| known == col.as_str())
                .unwrap_or(usize::MAX)
        });
        columns.dedup();
        self.display_preferences_error =
            preferences::save_to(&self.display_preferences_path, &self.display_preferences)
                .err()
                .map(|error| format!("Couldn't save these preferences: {error}"));
        self.table = None;
        self.player_table_subscription = None;
        cx.notify();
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
}

/// The summary table's column widths: the table's name, then its eight counts.
const COMPARE_WIDTHS: [f32; 9] = [210., 86., 86., 86., 86., 86., 86., 86., 86.];

/// One cell of the Compare pane's summary table, in its column's width and alignment. The
/// columns do not shrink: a window too narrow for them scrolls the table sideways. A table name
/// longer than its column wraps rather than losing its tail.
fn compare_cell(text: impl Into<SharedString>, column: usize) -> Div {
    let cell = div()
        .w(px(COMPARE_WIDTHS[column]))
        .flex_shrink_0()
        .child(text.into());
    if column == 0 {
        cell
    } else {
        cell.truncate().text_right()
    }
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

impl Render for FmScoutr {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self
            .palette_open
            .then(|| self.render_command_palette(window, cx));
        div()
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                h_flex()
                    .size_full()
                    .items_start()
                    .child(self.render_sidebar(window, cx))
                    .child(self.render_main(window, cx)),
            )
            .children(palette)
    }
}
