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
macro_rules! grp {
    ($s:expr; $cx:expr; $id:expr; $l:expr; $ic:expr; $f:ident; $c:expr) => {{
        let on = $s.$f;
        let ic = [$ic, G::ChevronDown][usize::from(on)];
        let lbl = filter_toggle_label($l, $c);
        let b = ibtn($id, ic, lbl, Outline, ftgl!($cx; $f));
        tagged($id, b.selected(on))
    }};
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
        let avail = table_available_width(w, self.sidebar_collapsed);
        let hint = matches!(&self.table, Some(t) if t.read(cx).delegate().overflows(avail));
        let cnt = players_table::count_label(self.visible.len(), self.players.len());
        let mut sum = if ready { cnt } else { String::new() };
        sum += match (hint, ready) {
            (true, _) => " · Scroll for columns · Click a row for profile",
            (_, true) => " · Click a row for profile",
            _ => "",
        };
        let err = self.filter_error.as_ref().or(self.shortlist_error.as_ref());
        let err = err.or(self.saved_filters_error.as_ref());
        let err = err.or(self.search_error.as_ref());
        let status = match (err, self.name_query_pending(), &self.export) {
            (Some(e), _, _) => danger_xs(e.clone(), cx),
            (_, true, _) => muted_xs("Searching names…", cx),
            (_, _, Some(Ok(m))) => muted_xs(m.clone(), cx),
            (_, _, Some(Err(e))) => danger_xs(e.clone(), cx),
            _ => div(),
        };
        let snap = self.selected_snapshot_id().is_some();
        let body = match &self.players_state {
            LoadState::Empty if snap => pad_m("Reading the imported players…", cx),
            LoadState::Empty => pad_m("Import this save to browse its players.", cx),
            LoadState::Loading => pad_m("Loading players…", cx),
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
        let hi_btn = self.managed_club.as_ref().map(|(_, club)| {
            let lbl = ["My club · Off", "My club · On"][usize::from(self.highlight_my_club)];
            let f = on!(cx, |t, cx| {
                t.highlight_my_club = !t.highlight_my_club;
                t.update_my_club_highlight(cx);
            });
            let b = ibtn("toggle-my-club-highlight", G::Shield, lbl, Outline, f);
            let tip = format!("Highlight players belonging to {club}");
            tip_b("my-club-highlight", b, tip)
        });
        let fe = on!(cx, |t, cx| t.export_csv(cx));
        let no_e = !ready || self.visible.is_empty();
        let exp = btn("export", "Export CSV", Outline, fe).disabled(no_e);
        let sum_el = (!sum.is_empty()).then(|| muted_xs(sum, cx));
        let title = v_flex().gap_1().child(title_lg("Players")).children(sum_el);
        let acts = h_flex().gap_2().items_center().children(hi_btn).child(exp);
        let hdr = h_flex().gap_3().items_center().flex_wrap();
        let hdr = hdr.justify_between().children([title, acts]);
        let root = v_flex().relative().flex_1().min_h(px(0.));
        let root = root.overflow_hidden().gap_2().child(hdr);
        let root = root.child(self.render_filter_bar(cx)).child(status);
        let root = root.child(body).children(prof);
        root.children(compare).into_any_element()
    }
    pub(crate) fn profile_drawer_shown(&self) -> bool {
        self.player_comparison.is_none()
            && matches!(&self.player_profile, Some(p) if self.selected_snapshot_id() == Some(p.save_id))
    }
    pub(crate) fn render_filter_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::Selectable as _;
        let texts = self.inputs.texts(cx);
        let ab_n = texts[3..7].iter().filter(|t| !t.is_empty()).count();
        let more_n = texts[7..13].iter().filter(|t| !t.is_empty()).count();
        let (s_ab, s_more) = (self.show_ability_filters, self.show_more_filters);
        let (s_sav, s_col) = (self.show_saved_filters, self.show_column_picker);
        let (f_club, f_gen) = (self.my_club_filter, self.same_gender_filter);
        let f_sl = self.shortlist_filter;
        let club_tgl = self.managed_club.is_some().then(|| {
            let (id, st) = ("toggle-my-club-filter", Btn::toggle(f_club));
            let f = ftgl!(cx; my_club_filter; rf);
            let b = ibtn(id, G::Shield, "My club only", st, f);
            let tip = "Keep only players at the club your manager runs";
            tip_b("my-club-filter", b, tip)
        });
        let gen_tgl = self.managed_club_gender().map(|g| {
            let lbl = ["Men only", "Women only"][usize::from(g == 1)];
            let who = ["women's", "men's"][usize::from(g == 1)];
            let f = ftgl!(cx; same_gender_filter; rf);
            let b = btn("toggle-gender-filter", lbl, Btn::toggle(f_gen), f);
            let tip = format!("Hide players at {who} clubs (free agents stay visible)");
            tip_b("gender-filter", b, tip)
        });
        let (id, st) = ("toggle-shortlist-filter", Btn::toggle(f_sl));
        let f_st = ftgl!(cx; shortlist_filter; rf);
        let sl_b = ibtn(id, G::Star, "Shortlist only", st, f_st);
        let sl_tip = "Keep only the players starred in this career";
        let sl_tgl = tip_b("shortlist-filter", sl_b, sl_tip);
        let sy_run = self.shortlist_sync_running;
        let sy_l = ["Sync from Live Game", "Syncing…"][usize::from(sy_run)];
        let f_sy = on!(cx, |t, cx| t.start_shortlist_import_from_game(cx));
        let sy_b = ibtn("sync-shortlist-live", G::Refresh, sy_l, Outline, f_sy);
        let sy_tip = "Import shortlisted players from the running Football Manager session";
        let sy_tgl = tip_b("shortlist-sync-live", sy_b.disabled(sy_run), sy_tip);
        let (cid, f_co) = ("players-columns-toggle", ftgl!(cx; show_column_picker));
        let col_b = ibtn(cid, G::Columns, self.tr("Columns"), Outline, f_co);
        let ctip = "Choose optional columns for the Players table";
        let col_tgl = tip_b(cid, col_b.selected(s_col), ctip);
        let no_flt = texts.iter().all(|t| t.is_empty()) && !f_club && !f_sl;
        let f_cl = on_w!(cx, |t, w, cx| {
            for inp in t.inputs.states() {
                inp.update(cx, |s, cx| s.set_value("", w, cx));
            }
            (t.my_club_filter, t.shortlist_filter) = (false, false);
            t.refilter(cx);
        });
        let cl_id = "clear-player-filters";
        let clr_b = btn(cl_id, "Clear filters", Ghost, f_cl).disabled(no_flt);
        let clr_tgl = tagged(cl_id, clr_b);
        let (c1, c2) = (ToggleCount::Active(ab_n), ToggleCount::Active(more_n));
        let c3 = ToggleCount::Saved(self.saved_filters.filters.len());
        let g1 = grp!(self; cx; "ability-filter-toggle"; "Ability filters"; G::SlidersHorizontal; show_ability_filters; c1);
        let g2 =
            grp!(self; cx; "more-filter-toggle"; "More filters"; G::Filter; show_more_filters; c2);
        let g3 = grp!(self; cx; "saved-filter-toggle"; "Saved filters"; G::Filter; show_saved_filters; c3);
        let toggles = hw().children(club_tgl).children(gen_tgl);
        let toggles = toggles.children([sl_tgl, sy_tgl, g1, g2, g3, col_tgl, clr_tgl]);
        let inp = &self.inputs;
        let i1 = labeled_input("Search by name", &inp.search, 210., cx);
        let i2 = labeled_input("Club", &inp.club, 190., cx);
        let i3 = labeled_input("Position", &inp.position, 120., cx);
        let top = h_flex().flex_wrap().gap_2().items_end();
        let mut bar = v_flex()
            .gap_2()
            .child(top.children([i1, i2, i3]).child(toggles));
        if s_col {
            let cols = &self.display_preferences.player_columns;
            let mut row = hw().debug_selector(|| String::from("players-columns-bar"));
            row = row.child(muted_xs("Columns:", cx));
            for (i, &key) in preferences::OPTIONAL_PLAYER_COLUMNS.iter().enumerate() {
                let on = cols.iter().any(|c| c == key);
                let l = players_table::optional_column_label(key);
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
            let age = pair_in(("Age min", &inp.age_min), ("Age max", &inp.age_max), cx);
            let w_in = labeled_input("Max wage (raw)", &inp.wage_max, 110., cx);
            let c_in = labeled_input("Contract ends before", &inp.contract_before, 190., cx);
            let v_in = labeled_input("Max value (raw)", &inp.value_max, 110., cx);
            let f_in = labeled_input("Min familiarity", &inp.familiarity_min, 90., cx);
            let row = h_flex().gap_3().items_end().flex_wrap();
            let row = row.child(age).children([w_in, c_in, v_in, f_in]);
            let note = "Familiarity applies with a position filter (1–20). Wage and value are raw save units.";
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
        let sb = btn(id, "Save filter", Outline, fs).disabled(empty);
        let tip = "Keep the filters and toggles as they stand under this name";
        let ni = gpui_component::input::Input::new(&self.saved_filter_name).w(px(180.));
        let mut row = hw().children([tagged("saved-filter-name", ni), tip_b(id, sb, tip)]);
        if self.saved_filters.filters.is_empty() {
            row = row.child(muted_xs("No saved filters yet.", cx));
        }
        let bdr = cx.theme().border;
        for (i, saved) in self.saved_filters.filters.iter().enumerate() {
            let (ap, dl) = (saved.name.clone(), saved.name.clone());
            let fa = on_w!(cx, move |t, w, cx| t.apply_saved_filter(&ap, w, cx));
            let fd = on!(cx, move |t, cx| t.delete_saved_filter(&dl, cx));
            let ab = btn(("apply-saved-filter", i), saved.name.clone(), Ghost, fa);
            let ab = ab.tooltip("Apply this saved filter");
            let db = Button::new(("delete-saved-filter", i)).small().ghost();
            let db = db.icon(G::Trash).tooltip("Delete this saved filter");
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
        let (col, opt) = (self.sidebar_collapsed, prefs.player_columns.clone());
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
            let msg = match (self.players.is_empty(), has_err) {
                (true, _) => "This snapshot contains no players.",
                (_, true) => "Check the search or filter error above.",
                _ => "No players match these filters. Try changing or clearing the filters.",
            };
            let d = div().flex_1().min_h(px(0.)).child(pad_m(msg, cx));
            return d.into_any_element();
        }
        let table = self.table.clone().unwrap_or_else(|| self.init_table(w, cx));
        let avail = table_available_width(w, self.sidebar_collapsed);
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
