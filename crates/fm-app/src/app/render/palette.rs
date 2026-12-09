//! Renders the global Command Palette (`Ctrl+K`) overlay.

use super::super::*;
use super::ui::{Btn::*, *};
use std::rc::Weak;

struct PaletteQuery {
    text: String,
    players: Weak<Vec<PlayerView>>,
    clubs: Weak<Vec<CatalogRow>>,
    staff: Weak<Vec<CatalogRow>>,
}

/// Weak references keep the allocation identities reserved without keeping old catalogs loaded.
#[derive(Default)]
pub(crate) struct PaletteCache {
    key: Option<PaletteQuery>,
    players: Vec<(usize, PlayerRow)>,
    clubs: Vec<CatalogRow>,
    staff: Vec<CatalogRow>,
}
impl PaletteCache {
    pub(crate) fn query(
        &mut self,
        q: &str,
        ps: &Rc<Vec<PlayerView>>,
        cs: &Rc<Vec<CatalogRow>>,
        ss: &Rc<Vec<CatalogRow>>,
    ) -> (&[(usize, PlayerRow)], &[CatalogRow], &[CatalogRow]) {
        let cached = self.key.as_ref().is_some_and(|key| {
            key.text == q
                && key.players.as_ptr() == Rc::as_ptr(ps)
                && key.clubs.as_ptr() == Rc::as_ptr(cs)
                && key.staff.as_ptr() == Rc::as_ptr(ss)
        });
        if !cached {
            let p_it = ps.iter().enumerate().filter(|(_, v)| {
                mq(&v.row.name, q) || v.row.club.as_deref().is_some_and(|club| mq(club, q))
            });
            self.players = p_it.take(8).map(|(o, v)| (o, v.row.clone())).collect();
            let cat = |rs: &[CatalogRow]| -> Vec<CatalogRow> {
                let ok =
                    |r: &&CatalogRow| q.is_empty() || r.cells.iter().flatten().any(|c| mq(c, q));
                rs.iter().filter(ok).take(5).cloned().collect()
            };
            (self.clubs, self.staff) = (cat(cs), cat(ss));
            self.key = Some(PaletteQuery {
                text: q.to_owned(),
                players: Rc::downgrade(ps),
                clubs: Rc::downgrade(cs),
                staff: Rc::downgrade(ss),
            });
        }
        (&self.players, &self.clubs, &self.staff)
    }
}
const POPULAR: &str = "game_state,game_advance,game_inbox_list,game_tactic_effectiveness_read,game_team_sheet,game_opposition_report_read,game_medical_read,save_finances_read";
fn hit(
    id: impl Into<gpui::ElementId>,
    ls: (SharedString, Option<String>),
    rhs: Option<(String, bool)>,
    f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let t = cx.theme();
    let (hov, gb) = (t.list_hover, t.group_box);
    let m = div().text_sm().font_weight(gpui::FontWeight::MEDIUM);
    let mut lhs = v_flex().flex_1().min_w(px(0.)).gap_0p5();
    lhs = lhs.child(ellipsis(m).child(ls.0));
    lhs = lhs.children(ls.1.map(|s| ellipsis(muted_xs(s, cx))));
    let r = rhs.map(|(txt, p)| {
        let d = muted_xs(txt, cx).flex_shrink_0();
        d.when(p, |d| d.px_1p5().py_0p5().rounded_sm().bg(gb))
    });
    let row = h_flex().id(id).w_full().gap_2().px_2().py_1p5();
    let row = row.rounded_md().items_center().justify_between();
    let row = row.cursor_pointer().hover(move |s| s.bg(hov));
    row.on_click(f).child(lhs).children(r).into_any_element()
}
impl FmScoutr {
    fn pal_go(&mut self, v: View, cx: &mut Context<Self>) {
        (self.palette_open, self.show_settings) = (false, false);
        self.set_view(v, cx);
    }
    fn pal_close(&mut self, settings: bool, cx: &mut Context<Self>) {
        (self.palette_open, self.show_settings) = (false, self.show_settings || settings);
        cx.notify();
    }
    pub(crate) fn render_command_palette(
        &mut self,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let raw = self.palette_input.read(cx).value().trim().to_owned();
        // `?` turns the palette into a question for the Chat.
        if let Some(question) = raw.strip_prefix('?').map(str::trim) {
            let res = self.palette_question(question, cx);
            return self.palette_frame(res, cx);
        }
        let q = raw.to_lowercase();
        let mut tabs = Vec::new();
        for (i, v) in View::ALL.into_iter().enumerate() {
            let (lbl, hint) = (self.tr(v.label()), v.shortcut_hint());
            let hay = [v.label(), lbl, v.slug(), hint];
            if q.is_empty() || hay.iter().any(|s| mq(s, &q)) {
                let f = on!(cx, move |t, cx| (t.palette_open = false, t.set_view(v, cx)));
                let r = Some((hint.into(), false));
                tabs.push(hit(("palette-tab", i), (lbl.into(), None), r, f, cx));
            }
        }
        let sl = self.tr("Settings");
        if q.is_empty() || mq("Settings", &q) || mq(sl, &q) {
            let f = on!(cx, |t, cx| t.pal_close(true, cx));
            let r = Some((self.tr("Preferences").into(), false));
            tabs.push(hit("palette-settings", (sl.into(), None), r, f, cx));
        }
        let cat = &self.manage.catalog;
        let ms = |s: &fm_mcp::engine::ActionSpec| (s.name, s.title, s.domain.label());
        let specs: Vec<_> = if q.is_empty() {
            let find = |n| cat.iter().find(|s| s.name == n).map(ms);
            let pop: Vec<_> = POPULAR.split(',').filter_map(find).collect();
            match pop.is_empty() {
                true => cat.iter().take(8).map(ms).collect(),
                false => pop,
            }
        } else {
            let ok = |s: &&fm_mcp::engine::ActionSpec| {
                let xs = [s.name, s.title, &s.description, s.domain.label()];
                xs.iter().any(|x| mq(x, &q))
            };
            cat.iter().filter(ok).take(15).map(ms).collect()
        };
        let mut acts = Vec::new();
        for (i, (nm, ttl, dom)) in specs.into_iter().enumerate() {
            let f = on_w!(cx, move |t, w, cx| {
                t.pal_go(View::Manage, cx);
                t.select_manage_action(nm, None, true, w, cx);
            });
            let (ls, r) = ((ttl.into(), Some(nm.into())), Some((dom.into(), true)));
            acts.push(hit(("palette-action", i), ls, r, f, cx));
        }
        let (p, c) = (self.players.clone(), self.clubs_catalog.rows.clone());
        let s = self.staff_catalog.rows.clone();
        let (ps, cs, ss) = {
            let (p, c, s) = self.palette_cache.query(&q, &p, &c, &s);
            (p.to_vec(), c.to_vec(), s.to_vec())
        };
        let mut p_items = Vec::new();
        for (i, (ord, row)) in ps.into_iter().enumerate() {
            let (base, pos) = (
                row.club.as_deref().unwrap_or(self.tr("Free agent")),
                row.position(),
            );
            let sub = match pos.is_empty() {
                true => base.to_owned(),
                false => format!("{base} · {pos}"),
            };
            let (nm, ca) = (row.name.clone(), format!("CA {}", row.current_ability));
            let f = on!(cx, move |t, cx| {
                t.pal_go(View::Players, cx);
                t.open_player_profile(ord, row.clone(), cx);
            });
            let (ls, r) = ((nm.into(), Some(sub)), Some((ca, true)));
            p_items.push(hit(("palette-player", i), ls, r, f, cx));
        }
        let mut secs = vec![(self.tr("Jump to tab"), tabs)];
        secs.extend([(self.tr("Actions"), acts), (self.tr("Players"), p_items)]);
        let c1 = (CatalogView::Clubs, cs, "palette-club", "Clubs");
        let c2 = (CatalogView::Staff, ss, "palette-staff", "Staff");
        for (cv, rows, pre, hk) in [c1, c2] {
            let mut items = Vec::new();
            for (i, row) in rows.into_iter().enumerate() {
                let c0 = row.cells.first().and_then(|c| c.clone());
                let pri = c0.unwrap_or_else(|| format!("#{}", row.uid));
                let sec = row.cells.get(1).and_then(|c| c.clone()).unwrap_or_default();
                let f = on!(cx, move |t, cx| {
                    t.pal_go(View::Catalog(cv), cx);
                    match cv {
                        CatalogView::Clubs => t.open_club_profile(row.clone(), cx),
                        CatalogView::Staff => t.open_staff_profile(row.clone(), cx),
                    }
                });
                let r = (!sec.is_empty()).then_some((sec, false));
                items.push(hit((pre, i), (pri.into(), None), r, f, cx));
            }
            secs.push((self.tr(hk), items));
        }
        let mut res = v_flex().id("command-palette-results").flex_1();
        res = res.min_h(px(0.)).overflow_y_scroll().gap_3().p_3();
        let mf = cx.theme().muted_foreground;
        if secs.iter().all(|(_, xs)| xs.is_empty()) {
            let m = muted_sm(self.tr("No matching commands"), cx);
            res = res.child(div().p_4().child(m));
        }
        for (h, items) in secs {
            if !items.is_empty() {
                let hd = bold_xs(h.to_uppercase()).px_2().text_color(mf);
                res = res.child(v_flex().gap_1().child(hd).children(items));
            }
        }
        self.palette_frame(res.into_any_element(), cx)
    }

    /// The single row a `?` query shows: the question, asked in the Chat.
    fn palette_question(&mut self, question: &str, cx: &mut Context<Self>) -> AnyElement {
        let mut res = v_flex().id("command-palette-results").flex_1();
        res = res.min_h(px(0.)).overflow_y_scroll().gap_3().p_3();
        let mf = cx.theme().muted_foreground;
        let hd = bold_xs(self.tr("Chat").to_uppercase())
            .px_2()
            .text_color(mf);
        if question.is_empty() {
            let m = muted_sm(self.tr("Type a question after ?"), cx);
            return res.child(hd).child(div().p_2().child(m)).into_any_element();
        }
        let label = format!("{}: \u{201c}{question}\u{201d}", self.tr("Ask the Chat"));
        let q = question.to_owned();
        let f = on_w!(cx, move |t, w, cx| {
            t.pal_close(false, cx);
            t.ask_chat(&q, w, cx);
        });
        let row = hit(
            "palette-ask-chat",
            (label.into(), None),
            Some(("Ctrl+J".into(), true)),
            f,
            cx,
        );
        let row = div()
            .debug_selector(|| String::from("palette-ask-chat"))
            .child(row);
        res.child(v_flex().gap_1().child(hd).child(row))
            .into_any_element()
    }

    /// Enter in the palette: a `?` question goes to the Chat.
    pub(crate) fn palette_enter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let raw = self.palette_input.read(cx).value().trim().to_owned();
        let Some(question) = raw.strip_prefix('?').map(str::trim) else {
            return;
        };
        if question.is_empty() {
            return;
        }
        let question = question.to_owned();
        self.pal_close(false, cx);
        self.ask_chat(&question, w, cx);
    }

    fn palette_frame(&mut self, res: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.theme();
        let (mf, bg_c, bdr, ov) = (t.muted_foreground, t.background, t.border, t.overlay);
        let fc = on!(cx, |t, cx| t.pal_close(false, cx));
        let close = btn("palette-close", self.tr("Close"), CGhost, fc);
        let right = h_flex().gap_2().items_center().child(muted_xs("Esc", cx));
        let title = bold_xs(self.tr("Command Palette").to_uppercase()).text_color(mf);
        let top = h_flex().w_full().gap_2().px_3().pt_3().pb_2();
        let top = top.items_center().justify_between();
        let top = top.children([title, right.child(close)]);
        let inp = div().px_3().pb_3().border_b_1().border_color(bdr);
        let inp = inp.child(gpui_component::input::Input::new(&self.palette_input));
        let p = v_flex().debug_selector(|| String::from("command-palette-panel"));
        let p = p.relative().occlude().w(px(640.)).max_w(relative(0.92));
        let p = p.max_h(relative(0.8)).rounded_lg().bg(bg_c).border_1();
        let stop = |_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App| cx.stop_propagation();
        let p = p.border_color(bdr).children([top, inp]).child(res);
        let p = p.on_mouse_down(gpui::MouseButton::Left, stop);
        let cbg = cx.listener(|t, _, _, cx| t.pal_close(false, cx));
        let bg = div().absolute().inset_0().occlude().bg(ov);
        let bg = bg.on_mouse_down(gpui::MouseButton::Left, cbg);
        let root = div().debug_selector(|| String::from("command-palette-overlay"));
        let root = root.absolute().inset_0().flex().items_start();
        let root = root.justify_center().pt(px(64.)).children([bg, p]);
        root.into_any_element()
    }
}
fn mq(h: &str, nl: &str) -> bool {
    if nl.is_empty() {
        return true;
    }
    if h.is_ascii() && nl.is_ascii() {
        let (hb, nb) = (h.as_bytes(), nl.as_bytes());
        return hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb));
    }
    h.to_lowercase().contains(nl)
}
