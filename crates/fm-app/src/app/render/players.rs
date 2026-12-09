//! Renders the Players view: the filter bar, the player table and the profile drawer.

use super::super::*;
use super::ui::{Btn::*, *};
use Glyph as G;

type In<'a> = (&'static str, &'a Entity<gpui_component::input::InputState>);
type PlayerTbl = Entity<gpui_component::table::TableState<players_table::PlayerTable>>;
macro_rules! ftgl {
    ($cx:expr; $f:ident) => {
        on!($cx, |t, cx| (t.$f = !t.$f, cx.notify()))
    };
    ($cx:expr; $f:ident; rf) => {
        on!($cx, |t, cx| (t.$f = !t.$f, t.refilter(cx)))
    };
}
fn pad_m(m: impl Into<SharedString>, cx: &App) -> AnyElement {
    div().p_3().child(muted_sm(m, cx)).into_any_element()
}
fn dsel(s: String, c: impl IntoElement) -> Div {
    div().debug_selector(move || s.clone()).child(c)
}
fn tip_b(sel: &'static str, b: Button, tip: impl Into<SharedString>) -> Div {
    tagged(sel, b.tooltip(tip))
}
fn hw() -> Div {
    h_flex().gap_2().items_center().flex_wrap()
}
fn pair_in(a: In<'_>, b: In<'_>, cx: &App) -> Div {
    let i1 = labeled_input(a.0, a.1, 64., cx);
    let i2 = labeled_input(b.0, b.1, 64., cx);
    h_flex().gap_1().items_end().children([i1, i2])
}
impl FmScoutr {
    pub(crate) fn render_players(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let ready = matches!(self.players_state, LoadState::Ready);
        let avail = self.table_room(w, cx);
        let hint = matches!(&self.table, Some(t) if t.read(cx).delegate().overflows(avail));
        let lang = self.display_preferences.language;
        let cnt = players_table::count_label_in(self.visible.len(), self.players.len(), lang);
        let mut sum = if ready { cnt } else { String::new() };
        sum += match (hint, ready) {
            (true, _) => self.tr(" · Scroll for columns · Click a row for profile"),
            (_, true) => self.tr(" · Click a row for profile"),
            _ => "",
        };
        let err = self.filter_error.as_ref().or(self.shortlist_error.as_ref());
        let err = err.or(self.saved_filters_error.as_ref());
        let err = err.or(self.search_error.as_ref());
        let status = match (err, self.name_query_pending(), &self.export) {
            (Some(e), _, _) => danger_xs(e.clone(), cx),
            (_, true, _) => muted_xs(self.tr("Searching names…"), cx),
            (_, _, Some(Ok(m))) => muted_xs(m.clone(), cx),
            (_, _, Some(Err(e))) => danger_xs(e.clone(), cx),
            _ => div(),
        };
        let snap = self.selected_snapshot_id().is_some();
        let body = match &self.players_state {
            LoadState::Empty if snap => pad_m(self.tr("Reading the imported players…"), cx),
            LoadState::Empty => self.render_players_empty(cx),
            LoadState::Loading => pad_m(self.tr("Loading players…"), cx),
            LoadState::Failed(e) => {
                let d = danger_xs(format!("Could not read the players: {e}"), cx);
                d.text_sm().p_3().into_any_element()
            }
            LoadState::Ready => self.render_table(w, cx),
        };
        let sp = self.profile_drawer_shown();
        let prof = sp.then(|| self.render_player_profile(w, cx));
        let cmp = self.player_comparison.is_some();
        let compare = cmp.then(|| self.render_player_comparison(w, cx));
        let sum_el = (!sum.is_empty()).then(|| muted_xs(sum, cx));
        let title = v_flex()
            .gap_1()
            .child(title_lg(self.tr("Players")))
            .children(sum_el);
        let hdr = h_flex().gap_3().items_center().flex_wrap().child(title);
        let root = v_flex().relative().flex_1().min_h(px(0.));
        let root = root.overflow_hidden().gap_2().child(hdr);
        let root = root.child(self.render_filter_bar(cx)).child(status);
        let root = root.child(body).children(prof);
        root.children(compare).into_any_element()
    }
    /// The Players view before the save is imported: what to do, and the button that does it.
    fn render_players_empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mf = cx.theme().muted_foreground;
        let ic = gpui_component::Icon::new(G::Database).with_size(gpui_component::Size::Large);
        let msg = self.tr("Import this save to browse its players.");
        let sub = self.tr("Scoutr reads the save once and keeps the players on this computer, so browsing stays fast.");
        let import = self.render_import_action(cx).into_any_element();
        // No `w_full`: the pane above is a block, so a percentage width collapses to the content
        // and the column's default stretch is what spans the view.
        let el = v_flex().pt_16().pb_8().gap_3().items_center().text_center();
        let el = el.debug_selector(|| "players-empty-state".into());
        let el = el.child(ic.text_color(mf)).child(title_sm(msg));
        let sub = muted_xs(sub, cx).max_w(px(420.));
        let el = el.child(sub);
        el.child(import).into_any_element()
    }
    pub(crate) fn profile_drawer_shown(&self) -> bool {
        self.player_comparison.is_none()
            && matches!(&self.player_profile, Some(p) if self.selected_snapshot_id() == Some(p.save_id))
    }
    pub(crate) fn render_filter_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::Selectable as _;
        let texts = self.inputs.texts(cx);
        let drawer_n = texts[3..13].iter().filter(|t| !t.is_empty()).count();
        let s_open = self.show_ability_filters || self.show_more_filters;
        let (s_ab, s_more) = (self.show_ability_filters, self.show_more_filters);
        let (s_sav, s_col) = (self.show_saved_filters, self.show_column_picker);
        let (f_club, f_gen) = (self.my_club_filter, self.same_gender_filter);
        let f_sl = self.shortlist_filter;
        let ready = matches!(self.players_state, LoadState::Ready);
        let club_tgl = self.managed_club.is_some().then(|| {
            let (id, st) = ("toggle-my-club-filter", Btn::toggle(f_club));
            let f = ftgl!(cx; my_club_filter; rf);
            let b = ibtn(id, G::Shield, self.tr("My club only"), st, f);
            let tip = self.tr("Keep only players at the club your manager runs");
            tip_b("my-club-filter", b, tip)
        });
        let gen_tgl = self.managed_club_gender().map(|g| {
            let lbl = self.tr(["Men only", "Women only"][usize::from(g == 1)]);
            let who = ["women's", "men's"][usize::from(g == 1)];
            let f = ftgl!(cx; same_gender_filter; rf);
            let b = btn("toggle-gender-filter", lbl, Btn::toggle(f_gen), f);
            let tip = format!("Hide players at {who} clubs (free agents stay visible)");
            tip_b("gender-filter", b, tip)
        });
        let (id, st) = ("toggle-shortlist-filter", Btn::toggle(f_sl));
        let f_st = ftgl!(cx; shortlist_filter; rf);
        let sl_b = ibtn(id, G::Star, self.tr("Shortlist only"), st, f_st);
        let sl_tip = self.tr("Keep only the players starred in this career");
        let sl_tgl = tip_b("shortlist-filter", sl_b, sl_tip);
        // One Filters button opens the ability and the other filters together.
        let f_fl = on!(cx, |t, cx| {
            let open = !(t.show_ability_filters && t.show_more_filters);
            (t.show_ability_filters, t.show_more_filters) = (open, open);
            cx.notify();
        });
        let fl_l = filter_toggle_label(self.tr("Filters"), ToggleCount::Active(drawer_n));
        let fl_b = ibtn("filters-toggle", G::SlidersHorizontal, fl_l, Outline, f_fl);
        let fl_tip = self.tr("Ability, age, wage, contract and value filters");
        let fl_tgl = tip_b("filters-toggle", fl_b.selected(s_open), fl_tip);
        let no_flt = texts.iter().all(|t| t.is_empty()) && !f_club && !f_sl;
        let f_cl = on_w!(cx, |t, w, cx| {
            for inp in t.inputs.states() {
                inp.update(cx, |s, cx| s.set_value("", w, cx));
            }
            (t.my_club_filter, t.shortlist_filter) = (false, false);
            t.refilter(cx);
        });
        let cl_id = "clear-player-filters";
        let clr_b = btn(cl_id, self.tr("Clear filters"), Ghost, f_cl);
        let clr_tgl = (!no_flt).then(|| tagged(cl_id, clr_b));
        // The icon buttons on the right, each with its tooltip.
        let sy_run = self.shortlist_sync_running;
        let f_sy = on!(cx, |t, cx| t.start_shortlist_import_from_game(cx));
        let sy_tip = ["Sync shortlist from Live Game", "Syncing…"][usize::from(sy_run)];
        let sy_b = icon_btn(
            "sync-shortlist-live",
            G::Refresh,
            self.tr(sy_tip),
            false,
            f_sy,
        );
        let sy_tgl = tagged("shortlist-sync-live", sy_b.disabled(sy_run));
        let hi_btn = self.managed_club.as_ref().map(|(_, club)| {
            let on = self.highlight_my_club;
            let f = on!(cx, |t, cx| {
                t.highlight_my_club = !t.highlight_my_club;
                t.update_my_club_highlight(cx);
            });
            let state = self.tr(["Off", "On"][usize::from(on)]);
            let tip = format!("{} {club} · {state}", self.tr("Highlight players of"));
            let b = icon_btn("toggle-my-club-highlight", G::Highlighter, tip, on, f);
            tagged("my-club-highlight", b)
        });
        let n_saved = self.saved_filters.filters.len();
        let sv_tip = filter_toggle_label(self.tr("Saved filters"), ToggleCount::Saved(n_saved));
        let f_sv = ftgl!(cx; show_saved_filters);
        let sv_b = icon_btn("saved-filter-toggle", G::Bookmark, sv_tip, s_sav, f_sv);
        let sv_tgl = tagged("saved-filter-toggle", sv_b);
        let (cid, f_co) = ("players-columns-toggle", ftgl!(cx; show_column_picker));
        let col_tip = "Choose optional columns for the Players table";
        let col_b = icon_btn(cid, G::Columns, self.tr(col_tip), s_col, f_co);
        let col_tgl = tagged(cid, col_b);
        let fe = on!(cx, |t, cx| t.export_csv(cx));
        let no_e = !ready || self.visible.is_empty();
        let exp_b = icon_btn("export", G::FileDown, self.tr("Export CSV"), false, fe);
        let exp_tgl = tagged("export-csv", exp_b.disabled(no_e));
        let icons = h_flex().gap_0p5().items_center().ml_auto();
        let icons = icons
            .children(hi_btn)
            .children([sy_tgl, sv_tgl, col_tgl, exp_tgl]);
        let inp = &self.inputs;
        let mf = cx.theme().muted_foreground;
        let search = gpui_component::input::Input::new(&inp.search)
            .small()
            .w(px(240.));
        let search = search.prefix(small_icon(G::Search, mf)).cleanable(true);
        // Each field says what it filters with an icon as well as its placeholder, so a typed
        // value ("Benfica", "DC") still reads as a club or a position.
        let club = gpui_component::input::Input::new(&inp.club)
            .small()
            .w(px(160.))
            .prefix(small_icon(G::Building, mf))
            .cleanable(true);
        let pos = gpui_component::input::Input::new(&inp.position)
            .small()
            .w(px(170.))
            .prefix(small_icon(G::Crosshair, mf))
            .cleanable(true);
        let top = h_flex().w_full().flex_wrap().gap_2().items_center();
        let top = top.children([search, club, pos]);
        let top = top.children(club_tgl).children(gen_tgl).child(sl_tgl);
        let top = top.child(fl_tgl).children(clr_tgl).child(icons);
        let mut bar = v_flex().gap_2().child(top);
        if s_col {
            let cols = &self.display_preferences.player_columns;
            let mut row = hw().debug_selector(|| String::from("players-columns-bar"));
            row = row.child(muted_xs(self.tr("Columns:"), cx));
            for (i, &key) in preferences::OPTIONAL_PLAYER_COLUMNS.iter().enumerate() {
                let on = cols.iter().any(|c| c == key);
                let l = self.tr(players_table::optional_column_label(key));
                let lbl = if on { format!("✓ {l}") } else { l.to_owned() };
                let f = on!(cx, move |t, cx| t.toggle_player_column(key, cx));
                let b = btn(("player-column-chip", i), lbl, Btn::toggle(on), f);
                row = row.child(dsel(format!("player-column-{key}"), b));
            }
            bar = bar.child(row);
        }
        bar = bar.when(s_sav, |b| b.child(self.render_saved_filters(cx)));
        if s_ab {
            let ca = pair_in(("CA min", &inp.ca_min), ("CA max", &inp.ca_max), cx);
            let pa = pair_in(("PA min", &inp.pa_min), ("PA max", &inp.pa_max), cx);
            bar = bar.child(h_flex().gap_3().items_end().flex_wrap().children([ca, pa]));
        }
        if s_more {
            let age = pair_in(
                (self.tr("Age min"), &inp.age_min),
                (self.tr("Age max"), &inp.age_max),
                cx,
            );
            let w_in = labeled_input(self.tr("Max wage (raw)"), &inp.wage_max, 110., cx);
            let c_in = labeled_input(
                self.tr("Contract ends before"),
                &inp.contract_before,
                190.,
                cx,
            );
            let v_in = labeled_input(self.tr("Max value (raw)"), &inp.value_max, 110., cx);
            let f_in = labeled_input(self.tr("Min familiarity"), &inp.familiarity_min, 90., cx);
            let row = h_flex().gap_3().items_end().flex_wrap();
            let row = row.child(age).children([w_in, c_in, v_in, f_in]);
            let note = self.tr(
                "Familiarity applies with a position filter (1–20). Wage and value are raw save units.",
            );
            bar = bar.child(v_flex().gap_2().child(row).child(muted_xs(note, cx)));
        }
        if let Some(sync) = &self.shortlist_sync_status {
            let (c, m) = match sync {
                Ok(m) => (cx.theme().success, m.clone()),
                Err(e) => (cx.theme().danger, e.clone()),
            };
            let el = text_xs(m).debug_selector(|| String::from("shortlist-sync-status"));
            bar = bar.child(el.text_color(c));
        }
        bar.into_any_element()
    }
    fn render_saved_filters(&self, cx: &mut Context<Self>) -> AnyElement {
        let empty = self.saved_filter_name.read(cx).value().trim().is_empty();
        let fs = on_w!(cx, |t, w, cx| t.save_current_filter(w, cx));
        let id = "save-player-filter";
        let sb = btn(id, self.tr("Save filter"), Outline, fs).disabled(empty);
        let tip = self.tr("Keep the filters and toggles as they stand under this name");
        let ni = gpui_component::input::Input::new(&self.saved_filter_name).w(px(180.));
        let mut row = hw().children([tagged("saved-filter-name", ni), tip_b(id, sb, tip)]);
        if self.saved_filters.filters.is_empty() {
            row = row.child(muted_xs(self.tr("No saved filters yet."), cx));
        }
        let bdr = cx.theme().border;
        for (i, saved) in self.saved_filters.filters.iter().enumerate() {
            let (ap, dl) = (saved.name.clone(), saved.name.clone());
            let fa = on_w!(cx, move |t, w, cx| t.apply_saved_filter(&ap, w, cx));
            let fd = on!(cx, move |t, cx| t.delete_saved_filter(&dl, cx));
            let ab = btn(("apply-saved-filter", i), saved.name.clone(), Ghost, fa);
            let ab = ab.tooltip(self.tr("Apply this saved filter"));
            let db = Button::new(("delete-saved-filter", i)).small().ghost();
            let db = db
                .icon(G::Trash)
                .tooltip(self.tr("Delete this saved filter"));
            let a_t = dsel(format!("apply-saved-filter-{i}"), ab);
            let d_t = dsel(format!("delete-saved-filter-{i}"), db.on_click(fd));
            let chip = h_flex().debug_selector(move || format!("saved-filter-{i}"));
            let chip = chip.items_center().rounded_md().border_1();
            row = row.child(chip.border_color(bdr).children([a_t, d_t]));
        }
        row.into_any_element()
    }
    fn init_table(&mut self, w: &mut Window, cx: &mut Context<Self>) -> PlayerTbl {
        use TableEvent as E;
        use players_table::state_with_columns as st_cols;
        let hi = self.managed_club.as_ref().map(|(u, _)| *u);
        let hi_uid = hi.filter(|_| self.highlight_my_club);
        let e_yr = |e: &SaveEntry| Some(e.info.as_ref()?.game_date?.year as i32);
        let sn = self.selected_snapshot();
        let s_yr = || sn?.game_date.as_deref()?.get(..4)?.parse().ok();
        let sy = self.selected_entry().and_then(e_yr).or_else(s_yr);
        let (ps, vis) = (self.players.clone(), self.visible.clone());
        let (gfx, nat) = (self.graphics.clone(), self.nations_map.clone());
        let prefs = self.display_preferences.clone();
        let (col, opt) = (self.table_room(w, cx), prefs.player_columns.clone());
        let t = cx.new(|cx| st_cols(ps, vis, gfx, col, hi_uid, &opt, nat, prefs, sy, w, cx));
        let sub = cx.subscribe(&t, |this, tbl, ev: &E, cx| match ev {
            E::ColumnWidthsChanged(_) => tbl.update(cx, |s, _| s.delegate_mut().resized_by_hand()),
            E::SelectRow(ix) => {
                let d = tbl.read(cx);
                let got = d.delegate().row_at(*ix).map(|(o, r)| (o, r.clone()));
                let _ = d;
                if let Some((o, p)) = got {
                    tbl.update(cx, |s, _| s.delegate_mut().select_uid(p.uid));
                    this.open_player_profile(o, p, cx);
                }
            }
            _ => {}
        });
        (self.player_table_subscription, self.table) = (Some(sub), Some(t.clone()));
        self.show_shortlist_in_table(cx);
        t
    }
    pub(crate) fn render_table(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.visible.is_empty() {
            let has_err = self.search_error.is_some() || self.filter_error.is_some();
            let msg = self.tr(match (self.players.is_empty(), has_err) {
                (true, _) => "This snapshot contains no players.",
                (_, true) => "Check the search or filter error above.",
                _ => "No players match these filters. Try changing or clearing the filters.",
            });
            let d = div().flex_1().min_h(px(0.)).child(pad_m(msg, cx));
            return d.into_any_element();
        }
        let table = self.table.clone().unwrap_or_else(|| self.init_table(w, cx));
        let avail = self.table_room(w, cx);
        table.update(cx, |s, cx| {
            s.delegate_mut().fit_to(avail).then(|| s.refresh(cx))
        });
        let cov = self.player_comparison.is_some() || self.player_profile.is_some();
        let tbl = Table::new(&table).large().stripe(false).bordered(false);
        let bx = div().h(self.data_table_height(w, true)).w_full();
        let bx = bx.child(tbl.scrollbar_visible(!cov, !cov));
        let wrap = v_flex().flex_1().min_h(px(0.)).w_full().child(bx);
        div().flex_1().min_h(px(0.)).child(wrap).into_any_element()
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToggleCount {
    Active(usize),
    Saved(usize),
}
pub(crate) fn filter_toggle_label(label: &str, count: ToggleCount) -> String {
    match count {
        ToggleCount::Active(0) | ToggleCount::Saved(0) => String::from(label),
        ToggleCount::Active(n) => format!("{label} · {n}"),
        ToggleCount::Saved(n) => format!("{label} ({n} saved)"),
    }
}
