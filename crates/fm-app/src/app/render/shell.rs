//! Renders the window shell: the sidebar of saves, the main area and the shared table sizing.

use super::super::*;
use super::ui::{self, Btn, tagged as tg};
use gpui::FontWeight as FW;
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{Selectable as _, tooltip::Tooltip};
use saves_list::DEFAULT_VISIBLE_SAVES as VIS;
use std::collections::HashSet;

fn toggle(set: &mut HashSet<String>, key: &str) {
    let _ = set.remove(key) || set.insert(key.into());
}
fn gic(id: &'static str, ic: Glyph, tip: &'static str) -> Button {
    Button::new(id).ghost().icon(ic).tooltip(tip)
}
fn yn<T>(c: bool, a: T, b: T) -> T {
    if c { a } else { b }
}
fn h2() -> Div {
    h_flex().gap_2().items_center()
}
fn gbox(cx: &App) -> Div {
    v_flex().gap_2().p_3().rounded_md().bg(cx.theme().group_box)
}
fn dsel(s: &'static str) -> Div {
    div().debug_selector(move || s.into())
}
fn push_item(list: &mut Vec<AnyElement>, el: AnyElement) {
    let d = div().flex_shrink_0().when(!list.is_empty(), |d| d.mt_1());
    list.push(d.child(el).into_any_element());
}
fn upd(
    cx: &mut Context<FmScoutr>,
    f: impl Fn(&mut FmScoutr) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    on!(cx, move |t, cx| {
        f(t);
        cx.notify();
    })
}

impl FmScoutr {
    pub(crate) fn data_table_height(&self, w: &Window, pf: bool) -> gpui::Pixels {
        let vp = f32::from(w.viewport_size().height);
        let h = self.table_fit.height(self.view, vp).unwrap_or_else(|| {
            let wid = w.viewport_size().width;
            let n = yn(wid < px(780.), 95., yn(wid < px(1120.), 48., 0.));
            let wrap = yn(pf, n + yn(self.show_ability_filters, 62., 0.), 0.);
            let base = yn(pf, 402., 362.) + yn(self.import.is_some(), 145., 0.);
            (vp - (base + wrap)).max(table_fit::MIN_TABLE_HEIGHT)
        });
        self.table_fit.requested(h);
        px(h)
    }
    pub(crate) fn render_sidebar(&mut self, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        let tgt = sidebar_width(w, self.sidebar_collapsed);
        let anim = &mut self.sidebar_animation;
        let (wid, act) = anim.width(tgt, Instant::now(), !cfg!(test));
        if act {
            w.request_animation_frame();
        }
        let body = if wid < 200. {
            let o_cb = upd(cx, |t| t.sidebar_collapsed = false);
            let tip = self.tr("Show careers and saves");
            let open = gic("show-save-list", Glyph::FolderOpen, tip).on_click(o_cb);
            let m_on = !self.show_settings && self.view == View::Manage;
            let m_cb = on!(cx, |t, cx| t.open_manage_view(cx));
            let m = gic(
                "sidebar-rail-manage",
                Glyph::Shield,
                self.tr("Manage Game (Alt+8)"),
            );
            let m = tg("manage-navigation", m.selected(m_on).on_click(m_cb));
            let s_cb = upd(cx, |t| t.show_settings = !t.show_settings);
            let s = gic(
                "sidebar-rail-settings",
                Glyph::Settings,
                self.tr("Settings"),
            );
            let s = s.selected(self.show_settings).on_click(s_cb);
            let s = tg("settings-navigation", s);
            let rail = v_flex().w(px(60.)).h_full().flex_shrink_0().gap_2();
            let rail = rail.p_2().items_center().bg(cx.theme().sidebar);
            let rail = rail.child(self.sidebar_toggle_btn("expand-sidebar", cx));
            let rail = rail.child(open).children([div().flex_1(), m, s]);
            rail.into_any_element()
        } else {
            self.render_expanded_sidebar(w, cx)
        };
        let t = cx.theme();
        let el = v_flex().debug_selector(|| "saves-sidebar".into());
        let el = el.w(px(wid)).h_full().flex_shrink_0().overflow_hidden();
        let el = el.bg(t.sidebar).border_r_1().border_color(t.sidebar_border);
        el.child(body).into_any_element()
    }
    fn sidebar_toggle_btn(&self, id: &'static str, cx: &mut Context<Self>) -> Div {
        let c = self.sidebar_collapsed;
        let ic = yn(c, Glyph::PanelLeftOpen, Glyph::PanelLeftClose);
        let tip = self.tr(yn(
            c,
            "Expand sidebar (Ctrl+B)",
            "Collapse sidebar (Ctrl+B)",
        ));
        let cb = upd(cx, |t| t.sidebar_collapsed = !t.sidebar_collapsed);
        let b = Button::new(id).outline().icon(ic).tooltip(tip);
        tg("sidebar-toggle", b.on_click(cb))
    }
    fn render_expanded_sidebar(&mut self, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (sel, sw) = (self.selected, sidebar_width(w, false));
        let groups = saves_list::group_saves(&self.saves);
        let (mut list, mut sel_blk) = (Vec::new(), None);
        for (pos, g) in groups.iter().enumerate() {
            let open = self.expanded_careers.contains(&g.name);
            let gh = self.render_group_header(pos, g, open, pos == 0, cx);
            push_item(&mut list, gh);
            if open {
                let exp = self.expanded_save_lists.contains(&g.name);
                for (sp, &i) in g.saves.iter().take(yn(exp, g.saves.len(), VIS)).enumerate() {
                    sel_blk = sel_blk.or((sel == Some(i)).then_some(list.len()));
                    let s = &self.saves[i];
                    let r = self.render_save_row(i, s, &g.name, sel == Some(i), sp == 0, cx);
                    push_item(&mut list, r);
                }
                if g.saves.len() > VIS {
                    let (name, n) = (g.name.clone(), g.saves.len() - VIS);
                    let more = saves_list::older_saves_label(n, self.display_preferences.language);
                    let (hv, fg, mf) = (
                        cx.theme().list_hover,
                        cx.theme().foreground,
                        cx.theme().muted_foreground,
                    );
                    let cb = upd(cx, move |t| toggle(&mut t.expanded_save_lists, &name));
                    let el = div().id(("career-more-saves", pos)).px_2().py_1();
                    let el = el.pl(px(22.)).rounded_md().cursor_pointer().text_xs();
                    let el = el.debug_selector(move || format!("career-more-saves-{pos}"));
                    let el = el.text_color(mf).on_click(cb);
                    let el = el.hover(move |s| s.bg(hv).text_color(fg));
                    let lbl = yn(exp, self.tr("Show fewer").into(), more);
                    push_item(&mut list, el.child(lbl).into_any_element());
                }
            }
        }
        if list.is_empty() {
            let t = self.tr(yn(self.scanning, "Finding saves…", "No saves yet"));
            let s1 = "Checking your Football Manager save folders.";
            let sub = self.tr(yn(
                self.scanning,
                s1,
                "New saves appear here automatically.",
            ));
            let b = gbox(cx).children([ui::title_sm(t), ui::muted_xs(sub, cx)]);
            list.push(b.into_any_element());
        }
        let vp = w.viewport_size();
        let lay: (f32, f32, f32) = (vp.width.into(), vp.height.into(), w.rem_size().into());
        let chg = self.sidebar_layout.replace(lay).is_some_and(|b| b != lay);
        self.sidebar_follow = yn(chg, 2, self.sidebar_follow);
        if self.sidebar_follow > 0 {
            self.sidebar_follow -= 1;
            if let Some(b) = sel_blk {
                self.sidebar_scroll.scroll_to_item(b);
            }
            if self.sidebar_follow > 0 {
                w.request_animation_frame();
            }
        }
        let (gb, pr, sb_b, mf, sb_bg) = (
            cx.theme().group_box,
            cx.theme().primary,
            cx.theme().sidebar_border,
            cx.theme().muted_foreground,
            cx.theme().sidebar,
        );
        let ic = Icon::new(Glyph::FolderSearch).with_size(gpui_component::Size::Large);
        let logo = div().p_2().rounded_md().bg(gb);
        let logo = logo.child(ic.text_color(pr));
        let sc = div().text_xl().font_weight(FW::BOLD).child("Scoutr");
        let bt = v_flex().gap_0p5().min_w(px(0.)).child(sc);
        let brand = h2().min_w(px(0.)).children([logo, bt]);
        let r_cb = on!(cx, |t, cx| t.refresh_saves(cx));
        let rb = gic("refresh-saves", Glyph::Refresh, self.tr("Refresh saves")).on_click(r_cb);
        let rfr = tg("refresh-saves", rb);
        let acts = h_flex().gap_1().items_center();
        let acts = acts.children([rfr, self.sidebar_toggle_btn("collapse-sidebar", cx)]);
        let hdr = h2().w_full().justify_between().pb_3().border_b_1();
        let hdr = hdr.border_color(sb_b).children([brand, acts]);
        let hdr = v_flex()
            .gap_3()
            .child(hdr)
            .child(self.render_sidebar_search(cx));
        let cnt = saves_list::careers_count_in(
            groups.len(),
            self.saves.len(),
            self.display_preferences.language,
        );
        let cnt = cnt.map(|c| ui::muted_xs(c, cx).debug_selector(|| "careers-count".into()));
        let ch = ui::bold_xs(self.tr("Careers")).text_color(mf);
        let c_hdr = h_flex().justify_between().items_center().child(ch);
        let saves = v_flex().id("saves").flex_1().overflow_y_scroll();
        let saves = saves.track_scroll(&self.sidebar_scroll).children(list);
        let m_on = !self.show_settings && self.view == View::Manage;
        let conn = self.manage.live.as_ref().is_some_and(|s| s.connected);
        let m_cb = on!(cx, |t, cx| t.open_manage_view(cx));
        let dot = conn.then(|| ui::status_dot(true, cx));
        let lbl = self.tr("Manage Game");
        let mb = ui::nav_row(
            "manage-sidebar-toggle",
            Glyph::Gamepad,
            lbl,
            m_on,
            None,
            cx,
            m_cb,
        );
        let mb = match dot {
            Some(d) => ui::with_tip(mb.child(d), self.tr("Live bridge connected")),
            None => mb,
        };
        let m = tg("manage-navigation", mb).into_any_element();
        let s = self.render_settings_access(cx);
        let root = v_flex().w(px(sw)).h_full().flex_shrink_0().gap_3().p_3();
        let root = root.bg(sb_bg).children([hdr, c_hdr.children(cnt)]);
        root.child(saves).children([m, s]).into_any_element()
    }
    /// The palette's way in, shown as a search field with its shortcut so `Ctrl K` is discoverable.
    fn render_sidebar_search(&self, cx: &mut Context<Self>) -> AnyElement {
        let p_cb = upd(cx, |t| (t.palette_open, t.palette_selected) = (true, 0));
        let t = cx.theme();
        let (mf, bg, hv) = (t.muted_foreground, t.secondary, t.secondary_hover);
        let kbd = gpui::Keystroke::parse("ctrl-k")
            .ok()
            .map(gpui_component::kbd::Kbd::new);
        let row = h_flex()
            .id("sidebar-palette-button")
            .w_full()
            .gap_2()
            .items_center();
        let row = row
            .px_2p5()
            .py_1p5()
            .rounded_md()
            .bg(bg)
            .hover(move |s| s.bg(hv));
        let row = row.cursor_pointer().text_sm().text_color(mf);
        let row = row.child(ui::small_icon(Glyph::Search, mf));
        let row = row.child(div().flex_1().child(self.tr("Search")));
        let row = row.children(kbd).on_click(p_cb);
        tg("sidebar-palette-button", row).into_any_element()
    }
    pub(crate) fn render_group_header(
        &self,
        pos: usize,
        g: &Group,
        open: bool,
        last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (name, mut pri, mut saved) = (g.name.clone(), Vec::new(), None);
        for p in saves_list::group_heading_parts_in(g, &self.saves, &self.display_preferences) {
            match p
                .strip_prefix("saved ")
                .or_else(|| p.strip_prefix("guardado "))
            {
                Some(r) => saved = Some(format!("{} {r}", self.tr("Saved"))),
                None => pri.push(p),
            }
        }
        // The count comes first in the parts; the row reads `in-game date · N saves`.
        pri.rotate_left(1);
        let (toggled, shown) = (name.clone(), name.clone());
        let t = cx.theme();
        let (mf, hv, ok, tint) = (t.muted_foreground, t.list_hover, t.success, t.primary);
        let g_ic = yn(open, Glyph::ChevronDown, Glyph::ChevronRight);
        let ic = ui::small_icon(g_ic, mf).flex_shrink_0();
        let ini = saves_list::career_initials(&name);
        let disc = div().flex_shrink_0().size(px(22.)).rounded_full();
        let disc = disc
            .flex()
            .items_center()
            .justify_center()
            .bg(tint.opacity(0.16));
        let disc = disc
            .text_color(tint)
            .text_xs()
            .font_weight(FW::SEMIBOLD)
            .child(ini);
        let top = h2().child(ic).child(disc);
        let top = top.child(
            ui::title_sm(shown)
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .line_clamp(1)
                .text_ellipsis(),
        );
        let dot = div().size(px(8.)).rounded_full().bg(ok);
        let dot = dot.debug_selector(|| "career-last-played-badge".into());
        let dot = last.then(|| {
            let d = h_flex()
                .id(("career-last-played", pos))
                .flex_shrink_0()
                .child(dot);
            ui::with_tip(d.p_1(), self.tr("Last played"))
        });
        let top = top.children(dot);
        let p_el = ui::ellipsis(ui::muted_xs(pri.join(" · "), cx));
        let meta = h_flex().pl(px(46.)).child(p_el);
        let cb = upd(cx, move |t| toggle(&mut t.expanded_careers, &toggled));
        let el = v_flex()
            .id(("career", pos))
            .gap_0p5()
            .px_2()
            .pt_2()
            .pb_1p5();
        let el = el.debug_selector(move || format!("career-{name}"));
        let el = el.rounded_md().cursor_pointer().on_click(cb);
        let el = el.hover(move |s| s.bg(hv)).children([top, meta]);
        match saved {
            Some(s) => ui::with_tip(el, s).into_any_element(),
            None => el.into_any_element(),
        }
    }
    pub(crate) fn render_save_row(
        &self,
        i: usize,
        entry: &SaveEntry,
        career: &str,
        sel: bool,
        latest: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let file = entry.file_name.clone();
        let units = saves_list::name_units(&saves_list::row_name(entry, career));
        let units = units.into_iter().map(|u| {
            let s = u.replace(' ', "\u{a0}");
            ui::ellipsis(div().min_w(px(0.))).child(s)
        });
        let ne = h_flex().id(("save-name", i)).flex_1().min_w(px(0.));
        let ne = ne.flex_wrap().text_sm().font_weight(FW::SEMIBOLD);
        let tip = move |w: &mut Window, cx: &mut App| Tooltip::new(file.clone()).build(w, cx);
        let ne = ne.children(units).tooltip(tip);
        let ic = ui::small_icon(Glyph::FileText, cx.theme().muted_foreground);
        let s_b = move || format!("save-latest-badge-{i}");
        let lb = latest.then(|| accent_badge(s_b, Glyph::FileCheck, self.tr("Latest"), cx));
        let top = h2().child(ic).child(ne).children(lb);
        let parts = whole_units(saves_list::save_parts_in(entry, &self.display_preferences));
        let parts = parts.text_xs().text_color(cx.theme().muted_foreground);
        let cb = on!(cx, move |t, cx| t.select(i, cx));
        let err = entry.error.as_ref().map(|e| ui::danger_xs(e.clone(), cx));
        let t = cx.theme();
        let (hv, bg, pr) = (t.list_hover, t.list_active, t.primary);
        let row = v_flex().id(("save", i)).gap_0p5().px_2().py_2();
        let row = row.debug_selector(move || format!("save-{i}"));
        let row = row.rounded_md().cursor_pointer().on_click(cb);
        let row = row.hover(move |s| s.bg(hv)).children([top, parts]);
        let row = row.children(err);
        let row = row.when(sel, |r| r.bg(bg).border_l_1().border_color(pr));
        row.into_any_element()
    }
    pub(crate) fn render_main(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        const T: [&str; 3] = ["Finding your saves", "No saves found yet", "Choose a save"];
        const S: [&str; 3] = [
            "Scoutr is checking the folders where Football Manager stores your saves.",
            "Save a career in Football Manager to start exploring players, clubs and squads.",
            "Choose a save in the sidebar to explore its players, clubs and squad.",
        ];
        let content: AnyElement = if self.show_settings {
            self.render_settings(cx)
        } else if let Some(e) = self.selected_entry().cloned() {
            self.render_selected(e, w, cx)
        } else if self.view == View::Manage {
            self.render_manage(w, cx)
        } else if self.view == View::Home {
            self.render_home(w, cx)
        } else if self.view == View::NewGens {
            self.render_newgens(cx)
        } else if !self.scanning && self.saves.is_empty() {
            self.render_empty_saves(cx)
        } else {
            let idx = yn(self.scanning, 0, yn(self.saves.is_empty(), 1, 2));
            let rm = self.remove_message.as_ref();
            let fb = rm.map(|m| remove_feedback(m, false, cx));
            let h = div()
                .text_2xl()
                .font_weight(FW::SEMIBOLD)
                .child(self.tr(T[idx]));
            let el = v_flex().size_full().items_center().justify_center();
            let el = el.gap_3().children(fb);
            let el = el.children([h, ui::muted_sm(self.tr(S[idx]), cx)]);
            el.into_any_element()
        };
        let root = v_flex().flex_1().h_full().min_w(px(0.));
        root.p_4().gap_3().child(content)
    }
    pub(crate) fn render_selected(
        &mut self,
        entry: SaveEntry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let identity = match &entry.info {
            Some(info) => self.render_identity(&entry, info, cx),
            None => {
                let err = entry.error.as_deref().unwrap_or("Unable to read this save");
                let d = div().text_sm().text_color(cx.theme().danger);
                let cs = [ui::title_lg(entry.name.clone()), d.child(err.to_string())];
                v_flex().gap_1().children(cs).into_any_element()
            }
        };
        let sp = &self.saves_pane;
        let busy = self.remove_running.is_some() || self.import_running();
        let busy = busy || sp.backup_action().running() || sp.restore_action().running();
        let lbl = self.tr(yn(self.remove_running.is_some(), "Moving…", "Remove"));
        let this = cx.entity();
        let more = Button::new("remove-save").ghost().icon(Glyph::Ellipsis);
        let more = more.tooltip(self.tr("More actions")).disabled(busy);
        let more = more.dropdown_menu(move |menu, _, _| {
            let this = this.clone();
            let item = PopupMenuItem::new(lbl).icon(Glyph::Trash);
            menu.item(item.on_click(move |_, _, cx| {
                this.update(cx, |t, cx| t.ask_remove_save(cx));
            }))
        });
        let rm = tg("remove-save-action", more);
        let right = h2()
            .flex_shrink_0()
            .child(self.render_import_action(cx))
            .child(rm);
        let id_box = div().flex_1().min_w(px(180.)).child(identity);
        let hdr = h_flex()
            .debug_selector(|| "save-header".into())
            .w_full()
            .gap_x_3()
            .gap_y_2()
            .items_center()
            .justify_between()
            .flex_wrap();
        let rm_msg = self.remove_message.as_ref();
        let msg = rm_msg.map(|m| remove_feedback(m, true, cx));
        let mut content = v_flex().flex_1().min_h(px(0.)).gap_3();
        content = content.child(hdr.children([id_box, right])).children(msg);
        let rp = self.remove_pending.as_ref();
        if let Some(p) = rp.filter(|p| p.path == entry.path) {
            let c_cb = upd(cx, |t| t.remove_pending = None);
            let ok_cb = on!(cx, |t, cx| t.start_remove_save(cx));
            let c = ui::btn("cancel-remove-save", self.tr("Cancel"), Btn::Outline, c_cb);
            let ok = ui::btn(
                "confirm-remove-save",
                self.tr("Move to Trash"),
                Btn::Danger,
                ok_cb,
            );
            let c = tg("remove-save-cancel", c);
            let ok = tg("remove-save-confirm", ok.icon(Glyph::Trash));
            let btns = h_flex().gap_2().children([c, ok]);
            let s = "Only this .fm file will be moved. Imported snapshots and backups stay intact.";
            let el = ui::card(cx).border_color(cx.theme().warning);
            let el = el.debug_selector(|| "remove-save-confirmation".into());
            let ttl = ui::title_sm(format!("Move {} to Trash?", p.file_name));
            let note = ui::muted_xs(format!("{} · {s}", p.path.display()), cx);
            content = content.child(el.children([ttl, note, btns]));
        }
        let show_imp = self.import.as_ref().is_some_and(|i| i.save == entry.path);
        let imp = show_imp.then(|| self.render_import(cx));
        self.table_fit.begin();
        let mut body = match self.view {
            View::Players => self.render_players(w, cx),
            View::Catalog(_) => self.render_catalog_view(w, cx),
            View::Compare => self.render_compare(cx),
            View::Saves => self.render_saves(cx),
            View::Tables => self.render_tables(w, cx),
            View::Squad => self.render_squad(w, cx),
            View::Manage => self.render_manage(w, cx),
            View::Home => self.render_home(w, cx),
            View::Fixtures => self.render_fixtures(w, cx),
            View::NewGens => self.render_newgens(cx),
        };
        if matches!(self.view, View::Players | View::Catalog(_)) {
            let (view, vp) = (self.view, f32::from(w.viewport_size().height));
            let (reg, cnt) = (self.table_fit.clone(), self.table_fit.clone());
            let rc = gpui::canvas(
                move |b, _, _| reg.region(b.size.height.into()),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full();
            let cc = gpui::canvas(
                |b, _, _| b,
                move |b, _, w, _| {
                    if cnt.content(view, vp, b.size.height.into()) {
                        w.on_next_frame(|w, _| w.refresh());
                    }
                },
            )
            .absolute()
            .size_full();
            let inner = dsel("table-pane-content").relative().w_full();
            let inner = inner.child(body).child(cc).into_any_element();
            let outer = dsel("table-pane").id("table-pane").relative();
            let outer = outer.flex_1().min_h(px(0.)).w_full().overflow_y_scroll();
            let outer = outer.children([rc.into_any_element(), inner]);
            body = outer.into_any_element();
        }
        let sw = self.render_view_switcher(w, cx);
        let content = content.children(imp).children([sw, body]);
        content.into_any_element()
    }
    pub(crate) fn render_identity(
        &self,
        entry: &SaveEntry,
        info: &SaveInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = &self.display_preferences;
        let date = info.game_date.map(|d| p.game_date(d));
        let date = date.unwrap_or_else(|| self.tr("date unreadable").into());
        let snap = self.selected_snapshot();
        let saved = p.optional_timestamp(entry.modified);
        let sz = saves_view::bytes_label(entry.size_bytes);
        let mf = cx.theme().muted_foreground;
        let item = |g: Glyph, t: String| h2().gap_1().child(ui::small_icon(g, mf)).child(t);
        let d_tip = self.tr("In-game date");
        let s_tip = self.tr("Saved");
        let d_el = ui::with_tip(item(Glyph::Calendar, date).id("identity-date"), d_tip);
        let s_el = ui::with_tip(item(Glyph::Save, saved).id("identity-saved"), s_tip);
        let z_el = item(Glyph::HardDrive, sz).id("identity-size");
        let z_el = ui::with_tip(z_el, entry.file_name.clone());
        let f_cat = || saves_list::catalog_line(snap, SystemTime::now(), p);
        let cat = match snap {
            Some(_) => ui::muted_xs(f_cat(), cx).into_any_element(),
            None => {
                let w = cx.theme().warning_active;
                let t = ui::tag_icon(Glyph::CircleDashed, self.tr("Not imported yet"), w);
                t.debug_selector(|| "identity-not-imported".into())
                    .into_any_element()
            }
        };
        let dates = h_flex().gap_x_3().gap_y_1().items_center().flex_wrap();
        let dates = dates.debug_selector(|| "identity-dates".into());
        let dates = dates.text_xs().text_color(mf).children([d_el, s_el, z_el]);
        let dates = dates.child(cat);
        let n = div().text_2xl().font_weight(FW::BOLD);
        let n = n.child(entry.name.clone());
        let m1 = "Compatibility mode · some values may differ from the game";
        let w1 = (!info.known_build).then(|| warning_notice("compatibility-warning", m1, cx));
        let m2 = "New save data available. Update the catalog to see the latest changes.";
        let stale = snap.is_some_and(|s| saves_list::written_since_import(entry, s).is_some());
        let w2 = stale.then(|| warning_notice("outdated-warning", m2, cx));
        let el = v_flex()
            .gap_1()
            .children([n.into_any_element(), dates.into_any_element()]);
        el.children(w1).children(w2).into_any_element()
    }
    pub(crate) fn render_import_action(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (imp, running) = (self.selected_snapshot_id().is_some(), self.import_running());
        let ok = self.selected_entry().is_some_and(|e| e.info.is_some());
        let pair = self.selected_entry().zip(self.selected_snapshot());
        let out = pair.is_some_and(|(e, s)| saves_list::written_since_import(e, s).is_some());
        let lbl = yn(out, "Update data", yn(imp, "Refresh data", "Import save"));
        let lbl = self.tr(yn(running, "Importing…", lbl));
        let dis = running || !ok || self.remove_running.is_some();
        let ic = yn(imp, Glyph::Refresh, Glyph::Download);
        let cb = on!(cx, |t, cx| t.start_import(cx));
        let b = ui::btn("import", lbl, Btn::toggle(!(imp && !out)), cb);
        b.icon(ic).disabled(dis)
    }
    pub(crate) fn render_import(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(imp) = &self.import else {
            return div().into_any_element();
        };
        let raw = imp.completed as f32 / imp.total.max(1) as f32;
        let frac = yn(imp.total == 0, 0.0, raw);
        let (c, tot, tbl) = (imp.completed, imp.total, labels::label(&imp.table));
        let txt = match &imp.error {
            Some(e) => format!("Import stopped: {e}"),
            None => format!("{c}/{tot} tables imported · {tbl}"),
        };
        let status = div().text_sm().child(txt);
        let status = status.when(imp.error.is_some(), |d| d.text_color(cx.theme().danger));
        let tr = ui::bar_track(frac, None, 6., cx.theme().primary, cx);
        let bar = h_flex().w_full().child(tr);
        let lines = div().id("import-lines").max_h(px(110.)).overflow_y_scroll();
        let lines = lines.text_xs().text_color(cx.theme().muted_foreground);
        let lines = lines.child(imp.lines.join("\n"));
        let hdr = h_flex()
            .justify_between()
            .child(ui::title_sm(self.tr("Import")));
        let hdr = hdr.child(ui::muted_xs(
            self.tr("Keep browsing while data imports"),
            cx,
        ));
        let el = gbox(cx).children([hdr, bar, status]).child(lines);
        el.into_any_element()
    }
    pub(crate) fn render_view_switcher(
        &mut self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use CatalogView::{Clubs, Staff};
        const GROUPS: [&[View]; 3] = [
            &[View::Home, View::Squad, View::Fixtures],
            &[
                View::Players,
                View::Catalog(Staff),
                View::Catalog(Clubs),
                View::Compare,
            ],
            &[View::Manage, View::Tables, View::Saves, View::NewGens],
        ];
        // Only draw group dividers when all tabs fit on a single row; otherwise a divider can sit
        // stranded at the right edge of a wrapped line.
        let show_dividers = self.table_room(w, cx) >= 960.0;
        let t = cx.theme();
        let (fg, mf, bd) = (t.foreground, t.muted_foreground, t.border);
        let mut row = h_flex().gap_1().items_center().flex_wrap().pb_0();
        row = row.border_b_1().border_color(bd);
        for (gi, group) in GROUPS.iter().enumerate() {
            if gi > 0 && show_dividers {
                row = row.child(div().w(px(1.)).h(px(16.)).mx_1().bg(bd));
            }
            for &v in *group {
                let active = self.view == v;
                let label = self.tr(v.label());
                let tip = format!("{label} ({})", v.shortcut_hint());
                let cb = on!(cx, move |t, cx| t.set_view(v, cx));
                let ic = match v {
                    View::Players => Glyph::Players,
                    View::Catalog(CatalogView::Clubs) => Glyph::Building,
                    View::Catalog(CatalogView::Staff) => Glyph::Person,
                    View::Compare => Glyph::Compare,
                    View::Saves => Glyph::Archive,
                    View::Tables => Glyph::Table,
                    View::Squad => Glyph::Squad,
                    View::Manage => Glyph::Shield,
                    View::Home => Glyph::House,
                    View::Fixtures => Glyph::CalendarClock,
                    View::NewGens => Glyph::Person,
                };
                let c = yn(active, fg, mf);
                let tab = h2().id(v.slug()).gap_1p5().px_2().py_1p5().mb(px(-1.));
                let tab = tab.cursor_pointer().text_sm().text_color(c).border_b_2();
                let tab = tab.border_color(yn(active, fg, gpui::transparent_black()));
                let tab = tab.when(active, |d| d.font_weight(FW::MEDIUM));
                let tab = tab.hover(move |s| s.text_color(fg)).on_click(cb);
                let tab = tab.child(ui::small_icon(ic, c)).child(label);
                let tab = ui::with_tip(tab, tip);
                let d = div().debug_selector(move || format!("tab-{}", v.slug()));
                row = row.child(d.child(tab));
            }
        }
        row.into_any_element()
    }
}

fn accent_badge(sel: impl Fn() -> String + 'static, g: Glyph, l: &'static str, cx: &App) -> Div {
    let pr = cx.theme().primary;
    let b = h_flex().debug_selector(sel).gap_1().items_center();
    let b = b.flex_shrink_0().px_1p5().py_0p5().rounded_full();
    let b = b.bg(pr.opacity(0.14)).text_xs().font_weight(FW::MEDIUM);
    b.text_color(pr).child(ui::small_icon(g, pr)).child(l)
}
fn remove_feedback(msg: &Result<String, String>, xs: bool, cx: &App) -> Div {
    let t = cx.theme();
    let c = yn(msg.is_err(), t.danger, t.muted_foreground);
    let txt = msg.as_deref().unwrap_or_else(|e| e).to_string();
    let el = dsel("remove-save-feedback").text_color(c).child(txt);
    if xs { el.text_xs() } else { el.text_sm() }
}
pub(crate) fn whole_units(parts: Vec<String>) -> gpui::Div {
    let items = parts.into_iter().enumerate().map(|(i, p)| {
        let pre = yn(i == 0, "", "\u{a0}\u{a0}·\u{a0}\u{a0}");
        div().whitespace_nowrap().child(format!("{pre}{p}"))
    });
    h_flex().flex_wrap().children(items)
}
pub(crate) fn warning_notice(
    sel: &'static str,
    text: &'static str,
    cx: &Context<FmScoutr>,
) -> AnyElement {
    let t = cx.theme();
    let body = ui::medium_xs(text).flex_1().min_w(px(0.));
    let body = body.text_color(t.foreground);
    let row = dsel(sel).flex().flex_row().gap_2().items_center();
    let row = row.px_2().py_1().rounded_md().bg(t.warning.opacity(0.14));
    let ic = ui::small_icon(Glyph::Info, t.warning_active);
    let row = row.border_l_2().border_color(t.warning);
    row.child(ic).child(body).into_any_element()
}
