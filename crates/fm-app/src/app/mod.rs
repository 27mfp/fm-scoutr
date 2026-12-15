//! Main `FmScoutr` GPUI window state, construction, shared helpers, and root render.

use fm_core::SaveInfo;
use fm_core::backup::{self, Backup};
use fm_store::View as CatalogView;
use fm_store::{Catalog, CatalogRow, CatalogTable, PlayerRow, Progress, Result as SRes, Snapshot};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, IntoElement, KeyBinding, PathPromptOptions,
    Render, SharedString, Subscription, WeakEntity, Window, div, prelude::*, px, relative,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::table::{Table, TableEvent};
use gpui_component::{ActiveTheme, Disableable, Icon, Sizable, Theme, ThemeMode, h_flex, v_flex};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Instant, SystemTime};

macro_rules! ret {
    ($c:expr $(=> $v:expr)?) => { if $c { return $($v)?; } };
}
macro_rules! some {
    ($e:expr $(=> $v:expr)?) => { match $e { Some(v) => v, None => return $($v)? } };
}
macro_rules! make_scoutr {
    ($($k:ident $(: $v:expr)?),* $(,)? ; $($d:ident),* $(,)?) => {
        Self { $($k $(: $v)?,)* $($d: Default::default(),)* }
    };
}

mod chat;
#[cfg(test)]
mod chat_tests;
mod edit;
#[cfg(test)]
mod edit_tests;
mod import;
mod keys;
mod manage;
#[cfg(test)]
mod manage_tests;
mod newgen;
pub(crate) mod player_profile_data;
#[cfg(test)]
mod players_tests;
pub(crate) mod render;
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
#[cfg(test)]
mod ui_tests;
#[cfg(test)]
mod view_tests;
mod worker;

use crate::catalog_table::{self, CatalogTableState};
use crate::club_profile::ClubProfile;
use crate::compare_view::{self, CompareRead, KeysState, PairState, Picker};
use crate::filters::{CSV_HEADER, FilterFields, PlayerFilter, PlayerView, csv_line, slug};
use crate::graphics::Graphics;
use crate::i18n::{self, Language};
use crate::icons::Glyph;
use crate::notes::{self, NoteKind};
use crate::player_compare::{ComparePlayer, PlayerComparison};
use crate::player_edit::{self, EditStatus, PlayerEdit};
use crate::players_table::{self, PlayerTableState};
use crate::preferences::{self as pr, MAX_UI_SCALE, MIN_UI_SCALE, Preferences};
use crate::saves::{self, SaveEntry};
use crate::saves_list::{self, Group};
use crate::saves_view::{self, SavesView};
use crate::staff_profile::StaffProfile;
use crate::tables_view::{self, TableState, TablesView};
use crate::{custom_presets as cp, preferences, saved_filters as sf, shortlist as sl};
use crate::{dashboard_view, fixtures_view, labels, manage_boards, manage_forms, manage_view};
use crate::{squad_view, tactical_ai};
pub use keys::bind_switcher_keys;
use {edit::*, player_profile_data::ProfileSection, selection::*, state::*, worker::*};

pub(super) type Cx<'a> = Context<'a, FmScoutr>;
pub(super) type Win = Window;
pub(super) type Res<T> = Result<T, String>;
type Roots = fn() -> Vec<PathBuf>;
type Inp = Entity<InputState>;
type Sh = SharedString;
type ProfileJsonCache = (
    Rc<str>,
    Rc<serde_json::Value>,
    Rc<Vec<tactical_ai::RoleRating>>,
);

pub(super) fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}
pub(super) fn ro_cat<T>(p: &Path, f: impl FnOnce(&Catalog) -> SRes<T>) -> Res<T> {
    Catalog::open_read_only(p)
        .and_then(|c| f(&c))
        .map_err(|e| e.to_string())
}
pub(super) fn inp_trim(e: &Inp, cx: &Cx<'_>) -> String {
    e.read(cx).value().trim().to_owned()
}
pub(super) fn set_inp(e: &Inp, v: String, w: &mut Win, cx: &mut Cx<'_>) {
    e.update(cx, |s, cx| s.set_value(v, w, cx));
}
pub(crate) fn sidebar_width(w: &Window, collapsed: bool) -> f32 {
    const W: [f32; 3] = [220., 280., 340.];
    let vw = f32::from(w.viewport_size().width);
    [W[(vw >= 780.) as usize + (vw >= 1050.) as usize], 60.][collapsed as usize]
}
pub(crate) fn table_available_width(w: &Window, collapsed: bool) -> f32 {
    (f32::from(w.viewport_size().width) - sidebar_width(w, collapsed) - 40.).max(320.)
}
impl FmScoutr {
    /// The width a table may fill: the window less the sidebar and, while it is open, the Chat
    /// docked beside the view, so the columns end where the view does.
    pub(crate) fn table_room(&self, w: &Window, cx: &App) -> f32 {
        let chat = &self.display_preferences.chat;
        let (lo, hi) = preferences::CHAT_WIDTH;
        // The split hands the panel more than its preferred width when the window is wide, so the
        // laid-out size wins once there is one.
        let laid = self.chat_ui.resize.as_ref();
        let laid = laid
            .and_then(|s| s.read(cx).sizes().get(1).copied())
            .map(f32::from);
        let width = laid.filter(|w| *w > 0.).unwrap_or(chat.width.clamp(lo, hi));
        let docked = if chat.open { width } else { 0. };
        (table_available_width(w, self.sidebar_collapsed) - docked).max(320.)
    }
}
pub(crate) fn apply_appearance(prefs: &Preferences, w: &mut Window, cx: &mut App) {
    use pr::ThemeChoice as T;
    let m = match prefs.theme {
        T::System => ThemeMode::from(w.appearance()),
        T::Light => ThemeMode::Light,
        T::Dark => ThemeMode::Dark,
    };
    Theme::change(m, Some(w), cx);
    let s = prefs.ui_scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE) as f32;
    w.set_rem_size(px(16.0 * s));
    let t = Theme::global_mut(cx);
    (t.font_size, t.mono_font_size) = (px(16.0 * s), px(13.0 * s));
}
pub(super) fn new_input(
    ph: impl Into<Sh>,
    init: Option<String>,
    w: &mut Win,
    cx: &mut Cx<'_>,
) -> Inp {
    let ph = ph.into();
    cx.new(|cx| {
        let mut s = InputState::new(w, cx).placeholder(ph);
        let v = init.filter(|v| !v.is_empty());
        let _ = v.map(|v| s.set_value(v, w, cx));
        s
    })
}
pub(super) fn on_input_change(
    ent: &Inp,
    cx: &mut Cx<'_>,
    mut f: impl FnMut(&mut FmScoutr, Inp, &mut Cx<'_>) + 'static,
) -> Subscription {
    cx.subscribe(ent, move |t, e, ev: &InputEvent, cx| {
        let _ = matches!(ev, InputEvent::Change).then(|| f(t, e, cx));
    })
}
fn ld<T>(c: &Path, e: &str, p: fn() -> PathBuf, l: fn(&Path) -> T) -> (PathBuf, T) {
    let path = if cfg!(test) { c.with_extension(e) } else { p() };
    (path.clone(), l(&path))
}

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
        make_scoutr!(state: LoadState::Empty; rows, visible, table, table_subscription, headers, loaded_for)
    }
    pub(super) fn clear(&mut self) {
        *self = Self::new();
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
    pub(super) expanded_careers: HashSet<String>,
    pub(super) expanded_save_lists: HashSet<String>,
    snapshots: Vec<Snapshot>,
    selected: Option<usize>,
    remove_pending: Option<SaveEntry>,
    remove_running: Option<PathBuf>,
    remove_message: Option<Result<String, String>>,
    sidebar_collapsed: bool,
    sidebar_scroll: gpui::ScrollHandle,
    sidebar_layout: Option<(f32, f32, f32)>,
    sidebar_follow: u8,
    sidebar_animation: sidebar_animation::SidebarAnimation,
    show_settings: bool,
    show_advanced_settings: bool,
    display_preferences: Preferences,
    display_preferences_path: PathBuf,
    display_preferences_error: Option<String>,
    import: Option<ImportState>,
    auto_import_attempt: Option<(PathBuf, Option<SystemTime>)>,
    view: View,
    graphics: Rc<Graphics>,
    save_artwork: crate::graphics::ArtworkIds,
    graphics_ready: bool,
    graphics_scan: u64,
    graphics_folder: Option<PathBuf>,
    graphics_error: Option<String>,
    players: Rc<Vec<PlayerView>>,
    pub(super) nations_map: Rc<HashMap<i64, String>>,
    person_uids: HashMap<i64, i64>,
    rescan_pending: bool,
    visible: Rc<Vec<u32>>,
    table: Option<Entity<PlayerTableState>>,
    player_table_subscription: Option<Subscription>,
    pub(super) show_column_picker: bool,
    player_profile: Option<OpenPlayerProfile>,
    player_profile_all_fields: bool,
    player_profile_section: ProfileSection,
    player_history: Option<PlayerHistory>,
    player_progression: Option<PlayerProgression>,
    compare_candidate: Option<ComparePlayer>,
    player_comparison: Option<PlayerComparison>,
    compare_error: Option<String>,
    player_edit: Option<PlayerEdit>,
    edit_error: Option<String>,
    bulk_pending: Option<String>,
    custom_bulk_open: bool,
    custom_bulk_field: &'static str,
    custom_bulk_op: fm_core::patch::PresetOp,
    custom_bulk_value: Entity<InputState>,
    custom_bulk_preset: Option<fm_core::patch::Preset>,
    custom_preset_name: Entity<InputState>,
    custom_preset_draft: Vec<cp::SavedPresetField>,
    custom_field_filter: Entity<InputState>,
    custom_presets: cp::CustomPresets,
    custom_presets_path: PathBuf,
    custom_presets_error: Option<String>,
    best_xi_open: bool,
    best_xi_formation: &'static str,
    best_xi_first_team_only: bool,
    best_xi: Option<tactical_ai::BestXiResult>,
    squad_injured_count: usize,
    squad_loaned_out_count: usize,
    bulk_confirm_borrowed: bool,
    bulk_first_team_only: bool,
    bulk_outcome: Option<Result<EditOutcome, String>>,
    bulk_running: bool,
    bulk_phase: Option<fm_core::patch::Phase>,
    player_edit_phase: Option<(u32, fm_core::patch::Phase)>,
    bulk_save: Option<PathBuf>,
    players_state: LoadState,
    loaded_for: Option<i64>,
    save_preload_source: Option<(PathBuf, Option<SystemTime>)>,
    managed_club_source: Option<(PathBuf, Option<SystemTime>)>,
    managed_club: Option<(u32, String)>,
    highlight_my_club: bool,
    pub(super) clubs_catalog: CatalogSlot,
    pub(super) staff_catalog: CatalogSlot,
    compare: compare_view::CompareView,
    squad: squad_view::SquadView,
    staff_profile: Option<StaffProfile>,
    club_profile: Option<ClubProfile>,
    pub(super) club_profile_tab: usize,
    saves_pane: SavesView,
    tables: TablesView,
    dashboard: dashboard_view::DashboardView,
    fixtures: fixtures_view::FixturesView,
    newgens: newgen::NewGens,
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
    notes: notes::Notes,
    notes_path: PathBuf,
    notes_error: Option<String>,
    note_input: Entity<InputState>,
    note_target: Option<(NoteKind, i64)>,
    shortlist_sync_running: bool,
    shortlist_sync_status: Option<Result<String, String>>,
    palette_open: bool,
    palette_input: Entity<InputState>,
    palette_selected: usize,
    pub(super) palette_cache: render::palette::PaletteCache,
    pub(super) profile_json_cache: Option<ProfileJsonCache>,
    live_poll_ticks: u16,
    inputs: Inputs,
    show_ability_filters: bool,
    show_more_filters: bool,
    my_club_filter: bool,
    same_gender_filter: bool,
    shortlist: sl::Shortlist,
    shortlist_path: PathBuf,
    shortlist_error: Option<String>,
    shortlist_filter: bool,
    saved_filters: sf::SavedFilters,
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
    table_fit: Rc<table_fit::TableFit>,
    chat: Entity<crate::chat::session::ChatSession>,
    chat_input: Inp,
    chat_command_input: Inp,
    chat_ui: chat::ChatUi,
    placeholders_language: Language,
}

impl FmScoutr {
    pub fn new(cat: PathBuf, started: Instant, w: &mut Window, cx: &mut Cx<'_>) -> Self {
        Self::with_save_roots(cat, started, w, cx, saves::roots)
    }
    fn with_save_roots(cat: PathBuf, st: Instant, w: &mut Win, cx: &mut Cx<'_>, r: Roots) -> Self {
        let (sender, events) = mpsc::channel();
        let (dp_path, dp) = ld(&cat, "display.json", pr::config_path, pr::load_from);
        let lang = dp.language;
        let inputs = Inputs::new(lang, w, cx);
        let sub_f = |s| on_input_change(s, cx, |t, _, cx| t.refilter(cx));
        let mut subs: Vec<_> = inputs.all().map(sub_f).collect();
        let (shortlist_path, shortlist) = ld(&cat, "shortlist.json", sl::data_path, sl::load_from);
        let (saved_filters_path, saved_filters) =
            ld(&cat, "saved-filters.json", sf::config_path, sf::load_from);
        let (custom_presets_path, custom_presets) =
            ld(&cat, "custom-presets.json", cp::config_path, cp::load_from);
        let (notes_path, notes) = ld(&cat, "notes.json", notes::data_path, notes::load_from);
        let (chat, chat_input, chat_command_input, chat_subs) = Self::new_chat(&cat, &dp, w, cx);
        subs.extend(chat_subs);
        let mut inp = |ph, v| new_input(ph, v, w, cx);
        let saved_filter_name = inp(i18n::tr(lang, "Name this filter"), None);
        let manage_search_input = inp(
            i18n::tr(lang, "Search all actions (name, domain, description)…"),
            None,
        );
        let custom_field_filter = inp(i18n::tr(lang, "Filter 63 writable fields…"), None);
        let pal_ph = i18n::tr(
            lang,
            "Jump to tab, player, club, or any of the 158 actions…",
        );
        let palette_input = inp(pal_ph, None);
        let addr = fm_mcp::game::bridge::DEFAULT_ADDR;
        let bridge_addr_input = inp(addr, Some(dp.bridge_addr.clone()));
        let custom_bulk_value = inp(
            i18n::tr(lang, "Value (e.g. 10000, 180, or 1)"),
            Some("10000".into()),
        );
        let custom_preset_name = inp(i18n::tr(lang, "Preset name (e.g. Match Ready)"), None);
        let note_input = inp(i18n::tr(lang, "Add a career note…"), None);
        let s_br = cx.subscribe_in(&bridge_addr_input, w, |t, _, ev: &InputEvent, _, cx| {
            let enter = matches!(ev, InputEvent::PressEnter { .. });
            let _ = enter.then(|| t.save_bridge_addr_setting(cx));
        });
        let s_sf = cx.subscribe_in(
            &saved_filter_name,
            w,
            |t, _, ev: &InputEvent, w, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => t.save_current_filter(w, cx),
                _ => {}
            },
        );
        // Enter on a `?` question asks the Chat, as clicking its row does.
        let s_pal = cx.subscribe_in(&palette_input, w, |t, _, ev: &InputEvent, w, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                t.palette_enter(w, cx);
            }
        });
        subs.push(s_pal);
        subs.extend([
            on_input_change(&custom_field_filter, cx, |_, _, cx| cx.notify()),
            on_input_change(&palette_input, cx, |t, _, cx| {
                t.palette_selected = 0;
                cx.notify();
            }),
            on_input_change(&manage_search_input, cx, |t, e, cx| {
                t.manage.search_query = e.read(cx).value().to_string();
                cx.notify();
            }),
            s_br,
            s_sf,
        ]);
        let mut this = make_scoutr!(
            started: st, catalog_path: cat, scanning: true, save_watch: Self::start_save_watch(sender.clone(), r),
            display_preferences: dp, display_preferences_path: dp_path, view: View::Players,
            graphics_folder: crate::graphics::configured_folder(), custom_bulk_field: "condition",
            custom_bulk_op: fm_core::patch::PresetOp::Set(10_000), custom_bulk_value, custom_preset_name,
            custom_field_filter, custom_presets, custom_presets_path, best_xi_formation: "4-3-3",
            best_xi_first_team_only: true, bulk_first_team_only: true, players_state: LoadState::Empty,
            highlight_my_club: true, clubs_catalog: CatalogSlot::new(), staff_catalog: CatalogSlot::new(),
            compare: compare_view::CompareView::new(), squad: squad_view::SquadView::new(),
            saves_pane: SavesView::new(), tables: TablesView::new(), dashboard: dashboard_view::DashboardView::new(),
            fixtures: fixtures_view::FixturesView::new(), manage: manage_view::ManageView::new(),
            manage_search_input, bridge_addr_input, notes, notes_path, note_input, palette_input, inputs,
            same_gender_filter: true, shortlist, shortlist_path, saved_filters, saved_filters_path,
            saved_filter_name, events, sender, _subscriptions: subs, chat, chat_input,
            chat_command_input, placeholders_language: lang;
            catalog_error, saves, save_folder_pending, save_folder_error, expanded_careers, expanded_save_lists,
            snapshots, selected, remove_pending, remove_running, remove_message, sidebar_collapsed, sidebar_scroll,
            sidebar_layout, sidebar_follow, sidebar_animation, show_settings, show_advanced_settings,
            display_preferences_error, import, auto_import_attempt, graphics, save_artwork, graphics_ready, graphics_scan, graphics_error,
            players, nations_map, person_uids, rescan_pending, visible, table, player_table_subscription,
            show_column_picker, player_profile, player_profile_all_fields, player_profile_section, player_history,
            player_progression, compare_candidate, player_comparison, compare_error, player_edit, edit_error,
            bulk_pending, custom_bulk_open, custom_bulk_preset, custom_preset_draft, custom_presets_error,
            best_xi_open, best_xi, squad_injured_count, squad_loaned_out_count, bulk_confirm_borrowed, bulk_outcome,
            bulk_running, bulk_phase, player_edit_phase, bulk_save, loaded_for, save_preload_source,
            managed_club_source, managed_club, staff_profile, club_profile, club_profile_tab, manage_active_run_id,
            manage_param_inputs, manage_struct_inputs, manage_raw_json_params, manage_param_subscriptions,
            edit_journals, journal_undo_running, journal_undo_outcome, notes_error, note_target,
            shortlist_sync_running, shortlist_sync_status, palette_open, palette_selected, palette_cache,
            profile_json_cache, live_poll_ticks, newgens, show_ability_filters, show_more_filters,
            my_club_filter, shortlist_error, shortlist_filter, saved_filters_error, show_saved_filters, filter,
            filter_error, search_error, name_search, name_request, export, table_fit, chat_ui
        );
        manage::apply_initial_engine_preferences(&this.display_preferences);
        this.rebuild_manage_param_inputs(w, cx);
        this.start_snapshots_scan();
        this.start_graphics_scan();
        this.start_save_scan(r);
        this.start_polling(cx);
        apply_appearance(&this.display_preferences, w, cx);
        this
    }
    pub(super) fn start_graphics_scan(&mut self) {
        self.graphics_ready = false;
        self.graphics_scan = self.graphics_scan.wrapping_add(1);
        let scan = self.graphics_scan;
        let f = self.graphics_folder.clone();
        self.spawn(move || Worker::Graphics(scan, Graphics::scan(f.as_deref())));
    }
    pub(super) fn choose_graphics_folder(&mut self, cx: &mut Cx<'_>) {
        self.pick_folder("Use this folder", cx, |t, res, _| match res {
            Ok(Some(p)) => match crate::graphics::save_folder(&p) {
                Ok(()) => {
                    (t.graphics_folder, t.graphics_ready) = (Some(p), false);
                    t.graphics_error = None;
                    t.start_graphics_scan();
                }
                Err(e) => t.graphics_error = Some(format!("Can't save graphics folder: {e}")),
            },
            Ok(None) => {}
            Err(e) => t.graphics_error = Some(format!("Couldn't open folder picker: {e}")),
        });
    }
    pub(super) fn catalog(&self, v: CatalogView) -> &CatalogSlot {
        match v {
            CatalogView::Clubs => &self.clubs_catalog,
            CatalogView::Staff => &self.staff_catalog,
        }
    }
    pub(super) fn catalog_mut(&mut self, v: CatalogView) -> &mut CatalogSlot {
        match v {
            CatalogView::Clubs => &mut self.clubs_catalog,
            CatalogView::Staff => &mut self.staff_catalog,
        }
    }
    pub(super) fn toggle_player_column(&mut self, key: &str, cx: &mut Cx<'_>) {
        let cols = &mut self.display_preferences.player_columns;
        match cols.iter().position(|c| c == key) {
            Some(p) => drop(cols.remove(p)),
            None => cols.push(key.into()),
        }
        let opt = pr::OPTIONAL_PLAYER_COLUMNS;
        cols.sort_by_key(|c| opt.iter().position(|&k| k == c).unwrap_or(usize::MAX));
        cols.dedup();
        self.save_display_preferences();
        (self.table, self.player_table_subscription) = (None, None);
        cx.notify();
    }
}

const COMPARE_WIDTHS: [f32; 9] = [210., 86., 86., 86., 86., 86., 86., 86., 86.];

fn compare_cell(text: impl Into<Sh>, col: usize) -> Div {
    let c = div().w(px(COMPARE_WIDTHS[col])).flex_shrink_0();
    c.child(text.into()).when(col != 0, |c| {
        c.overflow_hidden()
            .line_clamp(1)
            .text_ellipsis()
            .text_right()
    })
}
fn action_line(a: &saves_view::Action, run: &'static str, pfx: &str, cx: &Cx<'_>) -> AnyElement {
    let (th, fg) = (cx.theme(), cx.theme().muted_foreground);
    ret!(a.running() => div().text_xs().text_color(fg).child(run).into_any_element());
    let o = some!(a.outcome() => div().into_any_element());
    let sum = o.failed.then(|| format!("{pfx}: {}", o.summary));
    let sum = sum.unwrap_or_else(|| o.summary.into());
    let col = [th.foreground, th.danger][o.failed as usize];
    let mut b = v_flex().gap_0p5();
    b = b.child(div().text_xs().text_color(col).child(sum));
    for d in o.details {
        b = b.child(div().text_xs().text_color(fg).child(d.clone()));
    }
    b.into_any_element()
}
fn labeled_input(label: &'static str, st: &Inp, w: f32, cx: &App) -> AnyElement {
    let fg = cx.theme().muted_foreground;
    let hdr = div().text_xs().text_color(fg).child(label);
    let inp = gpui_component::input::Input::new(st).w(px(w));
    v_flex().gap_1().child(hdr).child(inp).into_any_element()
}

impl FmScoutr {
    fn sync_input_placeholders(&mut self, w: &mut Window, cx: &mut Cx<'_>) {
        let lang = self.display_preferences.language;
        if self.placeholders_language == lang {
            return;
        }
        self.placeholders_language = lang;
        self.sync_language_to_tables(cx);
        self.inputs.apply_language(lang, w, cx);
        let pairs: [(&Inp, &'static str); 8] = [
            (&self.chat_input, "Ask about your save…"),
            (&self.saved_filter_name, "Name this filter"),
            (
                &self.manage_search_input,
                "Search all actions (name, domain, description)…",
            ),
            (&self.custom_field_filter, "Filter 63 writable fields…"),
            (
                &self.palette_input,
                "Jump to tab, player, club, or any of the 158 actions…",
            ),
            (&self.custom_bulk_value, "Value (e.g. 10000, 180, or 1)"),
            (&self.custom_preset_name, "Preset name (e.g. Match Ready)"),
            (&self.note_input, "Add a career note…"),
        ];
        for (input, key) in pairs {
            let ph = i18n::tr(lang, key);
            input.update(cx, |s, cx| s.set_placeholder(ph, w, cx));
        }
    }
}

impl Render for FmScoutr {
    fn render(&mut self, w: &mut Window, cx: &mut Cx<'_>) -> impl IntoElement {
        self.sync_input_placeholders(w, cx);
        let pal = self
            .palette_open
            .then(|| self.render_command_palette(w, cx));
        let sb = self.render_sidebar(w, cx);
        let mn = self.render_main(w, cx).into_any_element();
        let mn = self.with_chat(mn, w, cx);
        let main = h_flex().size_full().items_start().child(sb).child(mn);
        let (bg, fg) = (cx.theme().background, cx.theme().foreground);
        let root = div().relative().size_full().bg(bg).text_color(fg);
        root.child(main).children(pal)
    }
}
