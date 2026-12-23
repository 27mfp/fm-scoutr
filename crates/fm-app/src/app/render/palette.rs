//! Renders the global Command Palette (`Ctrl+K`) overlay.

use super::super::*;
use super::ui::{Btn::*, *};
use fm_mcp::engine::{ActionSpec, ParamKind};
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
/// No cap: a domain or broad description search must not hide a matching action.
fn matching_tools<'a>(catalog: &'a [ActionSpec], q: &str) -> Vec<&'a ActionSpec> {
    let q = q.trim().to_lowercase();
    let words: Vec<_> = q.split_whitespace().collect();
    let rank = |s: &ActionSpec| {
        if q.is_empty() || s.name.eq_ignore_ascii_case(&q) {
            return Some(0);
        }
        let fields = [s.name, s.title, s.domain.label(), &s.description];
        let mut worst = 0;
        for word in &words {
            let at = fields.iter().position(|field| mq(field, word))?;
            worst = worst.max(at);
        }
        Some(worst + if s.name.starts_with(&q) { 1 } else { 2 })
    };
    let mut hits: Vec<_> = catalog.iter().filter_map(|s| Some((rank(s)?, s))).collect();
    hits.sort_by_key(|(score, _)| *score);
    hits.into_iter().map(|(_, s)| s).collect()
}

/// A standalone embedded view can render the form without a gpui-component Root;
/// its input implementation requires a Root before it can register keyboard focus.
fn focus_input(input: &InputState, w: &mut Window, cx: &mut Context<InputState>) {
    if w.root::<gpui_component::Root>().flatten().is_some() {
        input.focus(w, cx);
    }
}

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
// Keep the final row off the rounded bottom edge. The inset belongs to the scrolling
// results (including question mode), not to the overlay or its fixed input/header.
fn palette_result_list() -> gpui::Stateful<Div> {
    v_flex()
        .id("command-palette-results")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .gap_3()
        .px_3()
        .pt_3()
        .pb_5()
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
    /// Reuse Manage's schema-driven form and guarded result viewer, never execute on selection.
    /// A preview from an earlier visit must not authorize a fresh invocation of the same tool.
    fn open_palette_tool(&mut self, name: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        self.pal_go(View::Manage, cx);
        self.manage.tab = manage_view::ManageTab::AllActions;
        self.manage.begin_runner_visit();
        self.manage.search_query.clear();
        set_inp(&self.manage_search_input, String::new(), w, cx);
        self.select_manage_action(name, None, false, w, cx);
        // Give the keyboard to a visible text control, not the now-hidden search box.
        w.blur();
        if let Some(input) = self.manage.form.as_ref().and_then(|f| {
            f.spec
                .params
                .iter()
                .filter(|p| {
                    matches!(
                        p.kind,
                        ParamKind::String | ParamKind::Number | ParamKind::Integer { .. }
                    )
                })
                .min_by_key(|p| !p.required)
                .and_then(|p| self.manage_param_inputs.get(&p.name))
        }) {
            input.update(cx, |s, cx| focus_input(s, w, cx));
        }
    }

    fn palette_actions(&self, query: &str, browse: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        let catalog = &self.manage.catalog;
        let specs = if !browse && query.is_empty() {
            POPULAR
                .split(',')
                .filter_map(|n| catalog.iter().find(|s| s.name == n))
                .collect()
        } else {
            matching_tools(catalog, query)
        };
        let mut rows = Vec::new();
        if !browse && query.is_empty() {
            let title = format!("{} ({})", self.tr("All Actions"), catalog.len());
            let browse = on_w!(cx, |t, w, cx| {
                t.palette_input.update(cx, |input, cx| {
                    input.set_value("> ", w, cx);
                    focus_input(input, w, cx);
                });
                cx.notify();
            });
            rows.push(hit(
                "palette-browse-tools",
                (title.into(), None),
                Some((">".into(), true)),
                browse,
                cx,
            ));
        }
        rows.extend(
            specs
                .into_iter()
                .map(|spec| self.palette_tool_row(spec, false, cx)),
        );
        rows
    }

    fn palette_tool_row(&self, spec: &ActionSpec, recent: bool, cx: &Context<Self>) -> AnyElement {
        let name = spec.name;
        let prefix = if recent {
            "palette-recent"
        } else {
            "palette-tool"
        };
        let id = format!("{prefix}-{name}");
        let open = on_w!(cx, move |t, w, cx| t.open_palette_tool(name, w, cx));
        let row = hit(
            gpui::SharedString::from(id.clone()),
            (spec.title.into(), Some(name.into())),
            Some((spec.domain.label().into(), true)),
            open,
            cx,
        );
        div()
            .debug_selector(move || id.clone())
            .child(row)
            .into_any_element()
    }

    fn palette_recent_tools(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        self.manage
            .recent_tools
            .iter()
            .filter_map(|&name| self.manage.catalog.iter().find(|spec| spec.name == name))
            .map(|spec| self.palette_tool_row(spec, true, cx))
            .collect()
    }

    pub(crate) fn render_command_palette(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The palette is mounted by Ctrl+K as well as by mouse. Focus the input just once
        // per opening; leave Tab navigation alone on subsequent frames.
        let lang = self.display_preferences.language;
        let input = self.palette_input.clone();
        w.use_keyed_state(("palette-input-mounted", lang as usize), cx, |w, cx| {
            let hint = match lang {
                Language::English => "Search tabs, people and tools · > all tools · ? chat",
                Language::Portuguese => {
                    "Pesquisar separadores, pessoas e ferramentas · > ferramentas · ? conversa"
                }
            };
            input.update(cx, |s, cx| {
                // A fresh opening starts empty; the previous query would otherwise stick.
                if !s.value().is_empty() {
                    s.set_value(String::new(), w, cx);
                }
                s.set_placeholder(hint, w, cx);
                focus_input(s, w, cx);
            });
        });
        let raw = self.palette_input.read(cx).value().trim().to_owned();
        // `?` turns the palette into a question for the Chat.
        if let Some(question) = raw.strip_prefix('?').map(str::trim) {
            let res = self.palette_question(question, cx);
            return self.palette_frame(res, cx);
        }
        if let Some(q) = raw.strip_prefix('>') {
            let rows = self.palette_actions(q.trim(), true, cx);
            let section = (self.tr("All Actions"), rows);
            let mut sections = Vec::new();
            if q.trim().is_empty() {
                sections.push((self.tr("Recent"), self.palette_recent_tools(cx)));
            }
            sections.push(section);
            return self.palette_results(sections, cx);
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
        let acts = self.palette_actions(&q, false, cx);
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
        let mut secs = Vec::new();
        if q.is_empty() {
            secs.push((self.tr("Recent"), self.palette_recent_tools(cx)));
        }
        secs.push((self.tr("Jump to tab"), tabs));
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
        self.palette_results(secs, cx)
    }

    fn palette_results(
        &mut self,
        secs: Vec<(&str, Vec<AnyElement>)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut res = palette_result_list();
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
        let res = palette_result_list();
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

    /// Enter activates the top row of the first result section that holds a match,
    /// in the order the list renders them: tabs, Settings, actions, players, clubs,
    /// staff. Tools still open only when unambiguous (or in explicit `>` mode).
    /// Never submit form arguments or enable Apply as a side effect of pressing Enter here.
    pub(crate) fn palette_enter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.palette_open {
            return;
        }
        let raw = self.palette_input.read(cx).value().trim().to_owned();
        if let Some(question) = raw.strip_prefix('?').map(str::trim) {
            if !question.is_empty() {
                self.pal_close(false, cx);
                self.ask_chat(question, w, cx);
            }
            return;
        }
        let scoped = raw.strip_prefix('>').map(str::trim);
        let q = scoped.unwrap_or(&raw);
        if q.is_empty() {
            return;
        }
        let hits = matching_tools(&self.manage.catalog, q);
        if scoped.is_some() {
            if let Some(first) = hits.first() {
                self.open_palette_tool(first.name, w, cx);
            }
            return;
        }
        let ql = raw.to_lowercase();
        for v in View::ALL {
            let (lbl, hint) = (self.tr(v.label()), v.shortcut_hint());
            if [v.label(), lbl, v.slug(), hint].iter().any(|s| mq(s, &ql)) {
                self.pal_go(v, cx);
                return;
            }
        }
        let sl = self.tr("Settings");
        if mq("Settings", &ql) || mq(sl, &ql) {
            self.pal_close(true, cx);
            return;
        }
        if !hits.is_empty() {
            if let Some(first) = hits.first()
                && (hits.len() == 1 || first.name.eq_ignore_ascii_case(&raw))
            {
                self.open_palette_tool(first.name, w, cx);
            }
            return;
        }
        let (p, c) = (self.players.clone(), self.clubs_catalog.rows.clone());
        let s = self.staff_catalog.rows.clone();
        let (ps, cs, ss) = {
            let (p, c, s) = self.palette_cache.query(&ql, &p, &c, &s);
            (p.to_vec(), c.to_vec(), s.to_vec())
        };
        if let Some((ord, row)) = ps.first() {
            self.pal_go(View::Players, cx);
            self.open_player_profile(*ord, row.clone(), cx);
            return;
        }
        if let Some(row) = cs.first() {
            self.pal_go(View::Catalog(CatalogView::Clubs), cx);
            self.open_club_profile(row.clone(), cx);
            return;
        }
        if let Some(row) = ss.first() {
            self.pal_go(View::Catalog(CatalogView::Staff), cx);
            self.open_staff_profile(row.clone(), cx);
            return;
        }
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

#[cfg(test)]
mod tool_tests {
    use super::*;
    use crate::app::ui_tests::scratch_catalog;
    use fm_mcp::engine;
    use gpui::TestAppContext;

    #[test]
    fn browse_and_search_include_the_complete_engine_catalogue() {
        let catalog = engine::catalog();
        let all = matching_tools(&catalog, "");
        assert_eq!(all.len(), catalog.len());
        assert_eq!(
            all.iter().map(|s| s.name).collect::<Vec<_>>(),
            catalog.iter().map(|s| s.name).collect::<Vec<_>>()
        );
        let broad = matching_tools(&catalog, "game_");
        assert!(broad.len() > 15);
        for spec in &catalog {
            assert_eq!(matching_tools(&catalog, spec.name)[0].name, spec.name);
            if spec.name.starts_with("game_") {
                assert!(broad.iter().any(|a| a.name == spec.name));
            }
        }
        let staff = catalog
            .iter()
            .find(|s| s.name == "game_staff_read")
            .unwrap();
        let detail = staff.description.split_whitespace().last().unwrap();
        let words = format!("{} {}", staff.domain.label(), detail);
        assert!(
            matching_tools(&catalog, &words)
                .iter()
                .any(|s| s.name == staff.name)
        );
        assert!(matching_tools(&catalog, "no-such-tool-xyz").is_empty());
    }

    #[gpui::test]
    fn entering_a_write_tool_from_ctrl_k_only_opens_its_typed_form(cx: &mut TestAppContext) {
        let path = scratch_catalog("palette-typed-tool");
        // Use the real root so GPUI keyboard focus and the Enter action are exercised.
        cx.update(gpui_component::init);
        let mut view = None;
        let (_, cx) = cx.add_window_view(|w, cx| {
            let fm = cx
                .new(|cx| FmScoutr::with_save_roots(path.clone(), Instant::now(), w, cx, Vec::new));
            crate::app::bind_switcher_keys(cx, fm.downgrade());
            view = Some(fm.clone());
            gpui_component::Root::new(fm, w, cx)
        });
        let view = view.unwrap();
        cx.simulate_keystrokes("ctrl-k");
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!cx.update(|_, app| view.read(app).palette_open));
        cx.simulate_keystrokes("ctrl-k");
        cx.run_until_parked();
        cx.update(|window, app| {
            view.update(app, |this, cx| {
                this.palette_input.update(cx, |s, cx| {
                    s.set_value("> game_preferences_set", window, cx)
                });
            });
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("palette-tool-game_preferences_set")
                .is_some()
        );
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.update(|_, app| {
            let state = view.read(app);
            assert!(!state.palette_open);
            assert_eq!(state.view, View::Manage);
            assert_eq!(state.manage.tab, manage_view::ManageTab::AllActions);
            let form = state.manage.form.as_ref().unwrap();
            assert_eq!(form.spec.name, "game_preferences_set");
            assert!(form.spec.params.iter().any(|p| p.name == "language"));
            assert!(state.manage.history.is_empty());
            assert!(state.manage.running_action.is_none());
            assert!(state.manage.current_preview().is_none());
        });
        assert!(cx.debug_bounds("manage-preview-action").is_some());
        let _ = std::fs::remove_file(path);
    }
}
