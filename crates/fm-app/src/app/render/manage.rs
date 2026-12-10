//! Renders the Manage workspace: live bar, sub-tabs, inbox, action workbench, result and history.

use super::super::*;
use super::ui::{self, Btn, btn as b, tagged as tg};
use crate::manage_view::{self, ActionForm, ActionRun, ManageTab};
use Btn::{CGhost as CG, COutline as CO, Danger as D, Ghost as G, Outline as O, Primary as P};
use fm_mcp::engine::{ParamKind, ParamSpec};
use fm_mcp::setup::Status as CheckStatus;
use gpui::{ClipboardItem, FontWeight as FW};
use gpui_component::{input::Input, tooltip::Tooltip};
use serde_json::json;

fn inset_box(cx: &App) -> Div {
    ui::card(cx).gap_1().p_2().bg(cx.theme().background)
}
fn lg_card(sel: &'static str, cx: &App) -> Div {
    ui::card(cx).rounded_lg().debug_selector(move || sel.into())
}
fn warn_banner(sel: &'static str, cx: &App) -> Div {
    let w = cx.theme().warning;
    let d = h2().debug_selector(move || sel.into()).p_2();
    let d = d.rounded_md().bg(w.opacity(0.14)).border_l_2();
    d.border_color(w).justify_between()
}
fn yn<T>(c: bool, a: T, b: T) -> T {
    if c { a } else { b }
}
fn hrow(gap2: bool) -> Div {
    let r = h_flex().items_center().flex_wrap();
    if gap2 { r.gap_2() } else { r.gap_1() }
}
fn h2() -> Div {
    h_flex().gap_2().items_center()
}
fn flex_el(d: Div) -> Div {
    d.flex_1().min_w(px(0.))
}

impl FmScoutr {
    pub(crate) fn render_manage(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let board = self.render_manage_domain_board(cx);
        let in_ok = self.manage.tab == ManageTab::Inbox && !self.manage.inbox_messages.is_empty();
        let inbox = in_ok.then(|| self.render_manage_inbox_strip(cx));
        let a = self.render_manage_live_bar(cx);
        let b = self.render_manage_subtabs(cx);
        let c = self.render_manage_shortcuts(cx);
        let el = v_flex().id("manage-pane").flex_1().min_h(px(0.)).gap_3();
        let el = el.debug_selector(|| "manage-pane".into());
        let el = el.children([a, b, c]).children(inbox).children(board);
        el.child(self.render_manage_workspace(w, cx))
            .into_any_element()
    }
    fn render_manage_live_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (st_txt, conn) = self
            .manage
            .connection_summary_in(self.display_preferences.language);
        let is_live = self.manage.live.as_ref().and_then(|s| s.is_live_match) == Some(true);
        let running = self.manage.running_action.clone();
        let (busy, has_save) = (running.is_some(), self.selected_entry().is_some());
        let dp = &self.display_preferences;
        let (probing, fog, poll) = (self.manage.probing_live, dp.fog_of_war, dp.auto_poll_live);
        let pl_en = yn(poll, "Auto-poll 5s: ON", "Auto-poll 5s: OFF");
        let pl_tr = self.tr(yn(poll, "Auto-poll · On", "Auto-poll · Off"));
        let poll_lbl = yn(dp.language == Language::English, pl_en, pl_tr);
        let p_cb = on!(cx, |t, cx| t.probe_live_game(cx));
        let p_lbl = self.tr(yn(probing, "Checking…", "Check State"));
        let probe = b("manage-probe-live", p_lbl, O, p_cb).icon(Glyph::Refresh);
        let poll_cb = on!(cx, move |t, cx| t.set_auto_poll_live(!poll, cx));
        let tip = self.tr("Automatically poll live game state every 5 seconds");
        let st = Btn::toggle(poll);
        let poll_b = b("manage-autopoll-toggle", poll_lbl, st, poll_cb);
        let mut ctrls = hrow(false).child(probe.disabled(probing || busy));
        ctrls = ctrls.child(tg("manage-autopoll-toggle", poll_b.tooltip(tip)));
        if let Some(rn) = &running {
            let status = ui::muted_xs(format!("Waiting for {rn}…"), cx)
                .debug_selector(|| "manage-action-pending".into());
            ctrls = ctrls.child(status);
        }
        for (id, lbl, act) in [
            ("manage-quick-launch", "Launch", "game_launch"),
            ("manage-quick-load", "Load Career", "game_load_career"),
            ("manage-quick-save", "Save", "game_save"),
            ("manage-quick-continue", "Continue", "game_continue"),
            ("manage-quick-advance", "Advance", "game_advance"),
        ] {
            let cb = on_w!(cx, move |t, w, cx| {
                t.select_manage_action(act, None, true, w, cx)
            });
            let st = Btn::toggle(act == "game_advance");
            ctrls = ctrls.child(b(id, self.tr(lbl), st, cb).disabled(busy));
            if id == "manage-quick-load" && has_save {
                let l = self.tr("Load Selected");
                let cb = on_w!(cx, |t, w, cx| t.open_load_selected_save_in_game(w, cx));
                let btn = b("manage-quick-load-selected", l, O, cb);
                ctrls = ctrls.child(btn.disabled(busy));
            }
        }
        let f_lbl = self.tr(yn(fog, "Fog of War · On", "Fog of War · Off"));
        let f_cb = on!(cx, move |t, cx| t.set_fog_of_war(!fog, cx));
        let f_tip = self.tr("When On, save queries hide CA/PA and other clubs' private data");
        let fog_b = b("manage-fog-toggle", f_lbl, G, f_cb).tooltip(f_tip);
        ctrls = ctrls.child(tg("manage-fog-toggle", fog_b));
        let st_el = ui::title_sm(st_txt).debug_selector(|| "manage-connection-status".into());
        let (wb, fg) = (cx.theme().warning.opacity(0.2), cx.theme().foreground);
        let lp = is_live.then(|| ui::tinted_pill(self.tr("Live match active"), wb, fg));
        let left = h2().children([ui::status_dot(conn, cx), st_el]);
        let top = hrow(true).justify_between();
        let mut bar = lg_card("manage-live-bar", cx);
        bar = bar.child(top.children([left.children(lp), ctrls]));
        if let Some(offer) = self.render_incoming_offer(cx) {
            bar = bar.child(offer);
        }
        let Some(st) = &self.manage.live else {
            return bar.into_any_element();
        };
        if st.connected {
            let blk = st.flow_state.as_deref();
            let blk = blk.filter(|f| !f.eq_ignore_ascii_case("CanContinue") && !f.is_empty());
            if st.is_live_match == Some(true) || blk.is_some() {
                bar = bar.child(self.render_blocker_banner(blk, busy, cx));
            }
        } else {
            let (run, addr) = (self.manage.doctor_running, &st.addr);
            let m = self.tr(
                "Start FM with the FmAgent plugin to run live actions, or use Save Tools offline.",
            );
            let msg = format!("Game bridge offline ({addr}). {m}");
            let lbl = self.tr(yn(run, "Checking…", "Check Bridge Setup"));
            let cb = on!(cx, |t, cx| t.start_bridge_doctor(cx));
            let doc = b("manage-doctor", lbl, G, cb).disabled(run);
            let note = flex_el(ui::muted_xs(msg, cx));
            let has_c = !self.manage.doctor_checks.is_empty();
            let checks = has_c.then(|| self.render_doctor_checks_list(cx));
            let row = hrow(true).justify_between().child(note).child(doc);
            bar = bar.child(row).children(checks);
        }
        bar.into_any_element()
    }
    pub(super) fn render_incoming_offer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let offer = self.manage.incoming_offer.as_ref()?;
        let busy = self.manage.running_action.is_some();
        let cb = on_w!(cx, |t, w, cx| t.review_incoming_offer(w, cx));
        let button = b("review-incoming-offer", self.tr("Review offer"), P, cb).disabled(busy);
        let title = ui::bold_xs(offer.title.clone()).flex_1().min_w(px(180.));
        Some(
            warn_banner("incoming-offer-blocker", cx)
                .flex_wrap()
                .child(title)
                .child(tg("review-incoming-offer", button))
                .into_any_element(),
        )
    }

    fn render_blocker_banner(&self, blk: Option<&str>, busy: bool, cx: &mut Context<Self>) -> Div {
        let st = self.manage.live.as_ref();
        let is_live = st.and_then(|s| s.is_live_match) == Some(true);
        let scr = st.and_then(|s| s.match_screen.as_deref());
        let hl = if is_live {
            let ps = [scr, blk];
            let det = ps.into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let fb = "Live Match active — match-day attention required".into();
            yn(det.is_empty(), fb, format!("Live Match active ({det})"))
        } else {
            let bs = blk.unwrap_or("Blocked");
            format!("Action required before continuing: {bs}")
        };
        let cb1 = on_w!(cx, |t, w, cx| {
            t.select_manage_tab(ManageTab::Inbox, w, cx);
            t.run_manage_action("game_inbox_list", json!({}), false, cx);
        });
        let cb2 = on_w!(cx, |t, w, cx| t.select_manage_tab(
            ManageTab::Tactics,
            w,
            cx
        ));
        let cb3 = on_w!(cx, |t, w, cx| t.select_manage_tab(
            ManageTab::MatchDay,
            w,
            cx
        ));
        let cb4 = on_w!(cx, |t, w, cx| {
            t.select_manage_action("game_continue", None, true, w, cx)
        });
        let bs = [
            b("blocker-open-inbox", self.tr("Open Inbox"), O, cb1).disabled(busy),
            b("blocker-open-tactics", self.tr("Open Tactics"), O, cb2),
            b("blocker-open-matchday", self.tr("Open Match Day"), O, cb3),
            b("blocker-continue", self.tr("Continue"), P, cb4).disabled(busy),
        ];
        let hl_el = ui::bold_xs(hl).flex_1().min_w(px(180.));
        let ban = warn_banner("manage-blocker-banner", cx).flex_wrap();
        ban.children([hl_el, hrow(false).children(bs)])
    }
    pub(crate) fn render_doctor_checks_list(&self, cx: &Context<Self>) -> AnyElement {
        let t = cx.theme();
        let rows = self.manage.doctor_checks.iter().map(|chk| {
            let (bg, col) = match chk.status {
                CheckStatus::Ok => ("OK", t.success),
                CheckStatus::Warn => ("WARN", t.warning),
                CheckStatus::Fail => ("FAIL", t.danger),
            };
            let b_el = ui::bold_xs(format!("[{bg}] {}", chk.name)).text_color(col);
            let det = ui::ellipsis(flex_el(ui::text_xs(chk.detail.clone())));
            let top = h2().children([b_el, det]);
            let nxt = chk.next.as_deref();
            let fix = nxt.map(|n| ui::muted_xs(format!("Fix: {n}"), cx).pl_2());
            v_flex().gap_0p5().child(top).children(fix)
        });
        let el = inset_box(cx).debug_selector(|| "bridge-doctor-checks".into());
        el.children(rows).into_any_element()
    }
    fn render_manage_subtabs(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let cat_n = self.manage.catalog.len();
        let tabs = ManageTab::ALL.into_iter().enumerate().map(|(i, tab)| {
            let title = self.tr(tab.label());
            let alt = format!("{title} ({cat_n})");
            let lbl = yn(tab == ManageTab::AllActions, alt, title.into());
            let cb = on_w!(cx, move |t, w, cx| t.select_manage_tab(tab, w, cx));
            let st = Btn::ctoggle(self.manage.tab == tab);
            let btn = b(("manage-tab", i), lbl, st, cb);
            let d = div().debug_selector(move || format!("manage-tab-{}", tab.slug()));
            d.child(btn)
        });
        let row = hrow(false).debug_selector(|| "manage-subtabs".into());
        row.children(tabs).into_any_element()
    }
    fn render_manage_shortcuts(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.manage.tab == ManageTab::AllActions {
            let n = self.manage.actions_for_tab(ManageTab::AllActions).len();
            let inp = tg("manage-all-search", Input::new(&self.manage_search_input));
            let cnt = ui::muted_xs(format!("{n} matching actions"), cx);
            return hrow(true)
                .children([inp.flex_1().min_w(px(180.)).max_w(px(360.)), cnt])
                .into_any_element();
        }
        let scs = manage_view::shortcuts_for(self.manage.tab);
        if scs.is_empty() {
            return div().into_any_element();
        }
        let busy = self.manage.running_action.is_some();
        let btns = scs.into_iter().enumerate().map(|(i, sc)| {
            let (act, args, now) = (sc.action, sc.default_args, sc.run_immediately);
            let cb = on_w!(cx, move |t, w, cx| {
                t.select_manage_action(act, Some(&args), false, w, cx);
                if now {
                    t.run_manage_action(act, args.clone(), false, cx);
                }
            });
            b(("manage-shortcut", i), sc.label, yn(now, CO, CG), cb).disabled(busy && now)
        });
        let r = h_flex().gap_1p5().flex_wrap().items_center();
        let r = r.debug_selector(|| "manage-shortcuts".into());
        r.children(btns).into_any_element()
    }
    fn render_manage_inbox_strip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let msgs = self.manage.inbox_messages.clone();
        let opts = self.manage.inbox_options.clone();
        let sel = self.manage.selected_inbox;
        let busy = self.manage.running_action.is_some();
        let t = cx.theme();
        let (la, lh) = (t.list_active, t.list_hover);
        let (wb, fg) = (t.warning.opacity(0.2), t.foreground);
        let rows = msgs.iter().take(200).map(|m| {
            let (idx, on) = (m.index, sel == Some(m.index));
            let s_d = [m.sender.as_deref(), m.date.as_deref()];
            let meta = s_d.into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let ttl = ui::ellipsis(flex_el(ui::text_xs(format!("#{idx} {}", m.title))));
            let ttl = ttl.when(m.unread || on, |t| t.font_weight(FW::SEMIBOLD));
            let cb = on_w!(cx, move |t, w, cx| t.select_inbox_message(idx, w, cx));
            let r = h_flex().id(("inbox-row", idx as usize)).gap_2();
            let r = r.px_2().py_1().rounded_sm().cursor_pointer();
            let r = r.when(on, |r| r.bg(la)).hover(move |r| r.bg(lh));
            let m_el = (!meta.is_empty()).then(|| ui::muted_xs(meta, cx));
            let d_el = m
                .is_blocker
                .then(|| ui::tinted_pill(self.tr("Decision"), wb, fg));
            r.on_click(cb).child(ttl).children(m_el).children(d_el)
        });
        let lang = self.display_preferences.language;
        let load = sel.map(|idx| {
            let cb = on!(cx, move |t, cx| t.load_inbox_options(idx, cx));
            let l = match lang {
                Language::English => format!("Load Options for #{idx}"),
                Language::Portuguese => format!("Carregar opções de #{idx}"),
            };
            b("inbox-load-options", l, O, cb).disabled(busy)
        });
        let r_cb = on!(cx, |t, cx| {
            t.run_manage_action("game_inbox_list", json!({}), false, cx)
        });
        let rfr = b("inbox-strip-refresh", self.tr("Refresh"), G, r_cb).icon(Glyph::Refresh);
        let hdr = h_flex().gap_1p5().items_center().children(load);
        let hdr = hdr.child(rfr.disabled(busy)).into_any_element();
        let list = ui::scroll_box("manage-inbox-scroll", 240., v_flex().gap_1().children(rows));
        let ttl = match lang {
            Language::English => format!("Live Inbox ({} messages)", msgs.len()),
            Language::Portuguese => format!(
                "Caixa de Entrada em Direto ({} {})",
                msgs.len(),
                if msgs.len() == 1 {
                    "mensagem"
                } else {
                    "mensagens"
                }
            ),
        };
        let card = ui::card(cx).p_2();
        let card = card.debug_selector(|| "manage-inbox-list".into());
        let mut card = card.child(ui::section_header(ttl, Some(hdr))).child(list);
        if let Some(mid) = sel.filter(|_| !opts.is_empty()) {
            let btns: Vec<_> = opts
                .into_iter()
                .map(|o| {
                    let c = o.requires_confirmation;
                    let args =
                        json!({"index": mid, "option_index": o.index, "accept_confirmation": c});
                    let (id, a) = (("inbox-opt", o.index as usize), "game_inbox_respond");
                    self.manage_select_btn(id, o.label, a, args, false, false, cx)
                })
                .collect();
            let r = h_flex().gap_1p5().flex_wrap().items_center();
            card = card.child(
                r.child(ui::muted_xs(self.tr("Reply options:"), cx))
                    .children(btns),
            );
        }
        card.into_any_element()
    }
    fn render_manage_workspace(&mut self, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        let raw = self.manage.actions_for_tab(self.manage.tab);
        let actions: Vec<_> = raw.into_iter().cloned().collect();
        let sel_name = self.manage.form.as_ref().map(|f| f.spec.name);
        let narrow = self.table_room(w, cx) < 680.;
        let tl = self.tr(self.manage.tab.label());
        let n = actions.len();
        let hdr = match self.display_preferences.language {
            Language::English => {
                format!("{tl} · {n} {}", if n == 1 { "action" } else { "actions" })
            }
            Language::Portuguese => {
                format!("{tl} · {n} {}", if n == 1 { "ação" } else { "ações" })
            }
        };
        let t = cx.theme();
        let (pr, mf, wn) = (t.primary, t.muted_foreground, t.warning);
        let (la, lh) = (t.list_active, t.list_hover);
        let list = ui::card(cx).id("manage-action-list").gap_1().p_2();
        let list = list.debug_selector(|| "manage-action-list".into());
        let list = list.overflow_y_scroll().child(ui::muted_xs(hdr, cx).pb_1());
        let list = list.when(narrow, |d| d.w_full().max_h(px(190.)));
        let mut list = list.when(!narrow, |d| d.w(px(270.)).flex_shrink_0().h_full());
        for (i, sp) in actions.into_iter().enumerate() {
            let (on, name) = (sel_name == Some(sp.name), sp.name);
            let wb = yn(
                sp.destructive,
                (self.tr("Write !"), wn),
                (self.tr("Write"), pr),
            );
            let (bg, col) = yn(sp.read_only, (self.tr("Read"), mf), wb);
            let fw = yn(on, FW::SEMIBOLD, FW::MEDIUM);
            let ttl = ui::ellipsis(flex_el(ui::text_xs(sp.title))).font_weight(fw);
            let top = h_flex().gap_1().justify_between().items_center();
            let top = top.children([ttl, ui::text_xs(bg).text_color(col)]);
            let bk = manage_view::ManageView::backend_label(sp.backend);
            let sub = ui::ellipsis(ui::muted_xs(format!("{bk} · {name}"), cx));
            let bc = yn(on, pr, gpui::transparent_black());
            let cb = on_w!(cx, move |t, w, cx| {
                t.select_manage_action(name, None, false, w, cx)
            });
            let r = v_flex().id(("manage-action-item", i)).gap_0p5().px_2();
            let r = r.py_1p5().rounded_sm().cursor_pointer().border_l_2();
            let r = r.debug_selector(move || format!("manage-action-{name}"));
            let r = r.border_color(bc).when(on, |r| r.bg(la));
            let r = r.hover(move |r| r.bg(lh)).on_click(cb);
            list = list.child(r.children([top, sub]));
        }
        let hist = (!self.manage.history.is_empty()).then(|| self.render_manage_history(cx));
        let detail = v_flex().id("manage-detail-scroll").flex_1().min_w(px(0.));
        let detail = detail.min_h(px(0.)).h_full().gap_3().overflow_y_scroll();
        let kids = [self.render_manage_form(cx), self.render_manage_result(cx)];
        let detail = detail.children(kids).children(hist);
        let wrap = yn(narrow, v_flex(), h_flex().items_start());
        let wrap = wrap.flex_1().min_h(px(0.)).gap_3();
        wrap.children([list, detail]).into_any_element()
    }
    fn render_manage_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = self.manage.form.clone() else {
            let msg = self.tr("Choose an action on the left to inspect its parameters and run it.");
            let el = div().p_3().rounded_md().bg(cx.theme().group_box);
            return el.child(ui::muted_sm(msg, cx)).into_any_element();
        };
        let sp = &form.spec;
        let running = self.manage.running_action.clone();
        let busy = running.is_some();
        let preview = self.manage.current_preview();
        let planned = preview.and_then(|run| run.planned_count);
        let full = sp.description.clone();
        let sum = concise_action_summary(&full);
        let trunc = sum != full.split_whitespace().collect::<Vec<_>>().join(" ");
        let t = cx.theme();
        let m_p = (
            t.warning.opacity(0.2),
            self.tr("Mutates game · Dry-run guarded"),
        );
        let w_p = (t.primary.opacity(0.16), self.tr("Write · Dry-run guarded"));
        let wr = yn(sp.destructive, m_p, w_p);
        let (m_bg, m_lbl) = yn(sp.read_only, (t.secondary, self.tr("Read-only")), wr);
        let ttl = div().text_base().font_weight(FW::SEMIBOLD).child(sp.title);
        let bk = ui::pill(manage_view::ManageView::backend_label(sp.backend), cx);
        let pill = ui::tinted_pill(m_lbl, m_bg, t.foreground);
        let top = hrow(true).children([ttl, bk.text_color(t.muted_foreground), pill]);
        let desc = div().id("manage-action-description").text_xs();
        let desc = desc.text_color(t.muted_foreground).child(sum);
        let tip = move |w: &mut Window, cx: &mut App| Tooltip::new(full.clone()).build(w, cx);
        let desc = desc.when(trunc, |el| el.tooltip(tip));
        let hdr = v_flex().gap_1().child(top).child(desc);
        let mut card = lg_card("manage-action-form", cx).gap_3().child(hdr);
        if sp.params.is_empty() {
            card = card.child(ui::muted_xs(
                self.tr("This action takes no parameters."),
                cx,
            ));
        } else {
            let fields = sp.params.iter().enumerate().map(|(i, p)| {
                let (pn, l) = (&p.name, labels::label(&p.name));
                let lbl = yn(p.required, format!("{l} *"), l);
                let ctrl = self.param_ctrl(i, p, cx);
                let hdr = h2().children([ui::medium_xs(lbl), ui::muted_xs(pn.clone(), cx)]);
                let note =
                    (!p.description.is_empty()).then(|| ui::muted_xs(p.description.clone(), cx));
                v_flex().gap_1().child(hdr).child(ctrl).children(note)
            });
            card = card.child(v_flex().gap_2p5().children(fields));
        }
        let ve = form.validation_error.as_deref();
        let err = ve
            .map(|e| ui::danger_xs(e.to_owned(), cx).debug_selector(|| "manage-form-error".into()));
        let mut btns = hrow(true);
        let p_cb = on!(cx, |t, cx| t.submit_manage_form(false, cx));
        let r_t = ("manage-run-action", self.tr(yn(busy, "Running…", "Run")), P);
        let p_t = ("manage-preview-action", self.tr("Preview (Dry Run)"), O);
        let (id, lbl, st) = yn(sp.read_only, r_t, p_t);
        btns = btns.child(tg(id, b(id, lbl, st, p_cb).disabled(busy)));
        if !sp.read_only {
            let pl = planned.filter(|_| sp.has_expect_guard);
            let al = pl.map_or_else(
                || self.tr("Apply Change").into(),
                |c| format!("{} ({c})", self.tr("Apply")),
            );
            let a_cb = on!(cx, |t, cx| t.submit_manage_form(true, cx));
            let ab = b("manage-apply-action", al, yn(sp.destructive, D, P), a_cb);
            btns = btns.child(tg(
                "manage-apply-action",
                ab.disabled(busy || preview.is_none()),
            ));
        }
        if !sp.params.is_empty() {
            let cb = on_w!(cx, |t, w, cx| {
                let _ = t.manage.form.as_mut().map(ActionForm::clear);
                t.rebuild_manage_param_inputs(w, cx);
                cx.notify();
            });
            btns = btns.child(b("manage-clear-form", self.tr("Clear"), G, cb).disabled(busy));
        }
        let run_el = running.map(|label| ui::muted_xs(format!("Waiting for {label}…"), cx));
        let card = card.children(err).child(btns).children(run_el);
        card.into_any_element()
    }
    fn param_ctrl(&self, i: usize, p: &ParamSpec, cx: &mut Context<Self>) -> AnyElement {
        let Some(f) = self.manage.form.as_ref() else {
            return div().into_any_element();
        };
        let pn = &p.name;
        match &p.kind {
            ParamKind::Boolean => {
                let cur = f.bool_values.get(pn).copied().flatten();
                let mut row = h_flex().gap_1();
                let opts = [
                    ("bool-unset", self.tr("Default"), None),
                    ("bool-true", self.tr("Yes (true)"), Some(true)),
                    ("bool-false", self.tr("No (false)"), Some(false)),
                ];
                for &(id, l, v) in &opts[usize::from(p.required)..] {
                    let n = pn.clone();
                    let cb = on!(cx, move |t, cx| {
                        let _ = t.manage.form.as_mut().map(|f| f.set_bool(&n, v));
                        cx.notify();
                    });
                    row = row.child(b((id, i), l, Btn::toggle(cur == v), cb));
                }
                row.into_any_element()
            }
            ParamKind::Enum(cs) => {
                let cur = f.text_values.get(pn).map(String::as_str);
                let mut row = h_flex().gap_1().flex_wrap();
                let mk = |id: (&'static str, usize), v: Option<&str>| {
                    let (n, val) = (pn.clone(), v.unwrap_or("").to_owned());
                    let cb = on!(cx, move |t, cx| {
                        let _ = t.manage.form.as_mut().map(|f| f.set_text(&n, val.clone()));
                        cx.notify();
                    });
                    let lbl = v.map_or_else(|| self.tr("Default").into(), labels::label);
                    b(id, lbl, Btn::toggle(cur == v), cb)
                };
                if !p.required {
                    row = row.child(mk(("enum-clear", i), None));
                }
                for (ci, ch) in cs.iter().enumerate() {
                    row = row.child(mk(("enum-opt", i * 100 + ci), Some(ch)));
                }
                row.into_any_element()
            }
            ParamKind::String | ParamKind::Integer { .. } | ParamKind::Number => {
                let Some(inp) = self.manage_param_inputs.get(pn) else {
                    return div().into_any_element();
                };
                let d = div().w_full().max_w(px(460.)).child(Input::new(inp));
                d.into_any_element()
            }
            ParamKind::Json => self.json_param(i, f, pn, cx),
        }
    }
    fn json_param(&self, i: usize, f: &ActionForm, pn: &str, cx: &mut Context<Self>) -> AnyElement {
        use manage_forms::StructuredKind as SK;
        let ps = manage_forms::param_schema(&f.spec.input_schema, pn);
        let sk = manage_forms::structured_kind(f.spec.name, pn, ps);
        let raw = f.text_values.get(pn).cloned().unwrap_or_default();
        if sk == SK::RawJson || self.manage_raw_json_params.contains(pn) {
            let Some(inp) = self.manage_param_inputs.get(pn) else {
                return div().into_any_element();
            };
            let (ok, pt) = (manage_forms::is_valid_json_or_empty(&raw), pn.to_owned());
            let back = (sk != SK::RawJson).then(|| {
                let cb = on!(cx, move |t, cx| {
                    t.manage_raw_json_params.remove(&pt);
                    cx.notify();
                });
                b(("struct-back-toggle", i), self.tr("Structured"), CO, cb)
            });
            let inp_el = flex_el(div()).child(Input::new(inp));
            let top = h_flex().gap_1p5().items_center().child(inp_el);
            let err = (!ok).then(|| ui::danger_xs(self.tr("Invalid JSON syntax"), cx));
            let el = v_flex().w_full().max_w(px(560.)).gap_1();
            let el = el.child(top.children(back)).children(err);
            return el.into_any_element();
        }
        let (sel_n, p_tog, p_add) = (pn.to_owned(), pn.to_owned(), pn.to_owned());
        let hint = match sk {
            SK::IntList => self.tr("List of integers").into(),
            SK::StringList | SK::RawJson => self.tr("List of items").into(),
            SK::KeyValueList {
                key_label: k,
                val_label: v,
                ..
            } => format!("{} / {}", self.tr(k), self.tr(v)),
        };
        let t_cb = on!(cx, move |t, cx| {
            t.manage_raw_json_params.insert(p_tog.clone());
            cx.notify();
        });
        let tog = b(("struct-raw-toggle", i), self.tr("Raw JSON"), CG, t_cb);
        let hdr = h2().justify_between().child(ui::muted_xs(hint, cx));
        let el = inset_box(cx).gap_1p5().w_full().max_w(px(560.));
        let sel = move || format!("manage-struct-param-{sel_n}");
        let mut el = el.debug_selector(sel).child(hdr.child(tog));
        let sec_bg = cx.theme().secondary;
        let is_kv = matches!(sk, SK::KeyValueList { .. });
        let tag = yn(is_kv, "struct-rm-kv", "struct-rm-item");
        let rm_btn = |ii: usize, cx: &mut Context<Self>| {
            let p = pn.to_owned();
            let cb = on_w!(cx, move |t, w, cx| t
                .remove_structured_param_item(&p, sk, ii, w, cx));
            b((tag, i * 1000 + ii), "×", CG, cb)
        };
        let mut kids = Vec::new();
        if is_kv {
            let es = manage_forms::parse_entries(&raw, pn);
            for (ii, e) in es.into_iter().enumerate() {
                let val = yn(e.value.is_empty(), "—".into(), e.value);
                let k = ui::ellipsis(flex_el(ui::medium_xs(e.key)));
                let v = ui::ellipsis(flex_el(ui::muted_xs(val, cx)));
                let r = h2().px_2().py_0p5().rounded_sm().bg(sec_bg);
                kids.push(r.children([k, v]).child(rm_btn(ii, cx)));
            }
        } else {
            let mut items = manage_forms::parse_string_list(&raw);
            if sk != SK::StringList {
                let ns = manage_forms::parse_int_list(&raw);
                items = ns.into_iter().map(|n| n.to_string()).collect();
            }
            for (ii, it) in items.into_iter().enumerate() {
                let c = h_flex().gap_1().items_center().px_1p5().py_0p5();
                let c = c.rounded_sm().bg(sec_bg).child(ui::text_xs(it));
                kids.push(c.child(rm_btn(ii, cx)));
            }
        }
        let m = self.tr(yn(is_kv, "No entries added yet.", "No items added yet."));
        let empty = kids.is_empty();
        let l = yn(is_kv, v_flex().gap_1(), h_flex().gap_1().flex_wrap());
        el = el.child(yn(empty, ui::muted_xs(m, cx), l.children(kids)));
        if let Some((ki, vi)) = self.manage_struct_inputs.get(pn) {
            let k_el = flex_el(div()).child(Input::new(ki));
            let v_el = is_kv.then(|| flex_el(div()).child(Input::new(vi)));
            let cb = on_w!(cx, move |t, w, cx| t
                .add_structured_param_item(&p_add, sk, w, cx));
            let add = b(("struct-add", i), self.tr("+ Add"), O, cb);
            let r = h_flex().gap_1p5().items_center().child(k_el);
            el = el.child(r.children(v_el).child(add));
        }
        el.into_any_element()
    }
    fn render_manage_result(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(run) = self.manage.displayed_run().cloned() else {
            let m = self.tr("Action results appear here as structured cards and tables.");
            let el = div().p_3().rounded_md().bg(cx.theme().group_box);
            let el = el.debug_selector(|| "manage-result-empty".into());
            return el.child(ui::muted_xs(m, cx)).into_any_element();
        };
        let t = cx.theme();
        let ok_c = yn(run.is_dry_run(), t.warning, t.success);
        let scol = yn(run.outcome.is_err(), t.danger, ok_c);
        let sum = ui::text_xs(run.summary_line()).text_color(scol);
        let hdr = hrow(true).children([ui::title_sm(run.action_title.clone()), sum]);
        let run_id = run.id;
        let c_lbl = self.tr(yn(self.manage.copied_notice, "Copied JSON", "Copy JSON"));
        let c_cb = on!(cx, move |t, cx| t.copy_manage_result(run_id, cx));
        let copy = tg("manage-result-copy", b("manage-copy-json", c_lbl, G, c_cb));
        let top = hrow(true).justify_between().child(hdr).child(copy);
        let Ok(value) = &run.outcome else {
            let err = run.outcome.as_ref().unwrap_err();
            let s = format!("[{}] {}", err.code, err.message);
            let msg = div().text_sm().text_color(t.danger).child(s);
            let next = ui::muted_xs(format!("Next step: {}", err.next_step), cx);
            let el = lg_card("manage-result", cx).border_color(t.danger);
            return el.children([top, msg, next]).into_any_element();
        };
        let fmt = manage_view::format_result(value);
        let mut card = lg_card("manage-result", cx).gap_3().child(top);
        if run.is_dry_run() {
            let current = self.manage.current_preview().is_some();
            let busy = self.manage.running_action.is_some();
            let cb = on!(cx, |t, cx| t.submit_manage_form(true, cx));
            let apply = b("manage-apply-from-preview", self.tr("Apply Now"), P, cb).disabled(busy);
            let msg = self.tr(if current {
                "Review this preview before applying."
            } else {
                "Run a new preview to apply the current form."
            });
            let banner = warn_banner("manage-dry-run-banner", cx);
            card = card.child(
                banner
                    .child(flex_el(ui::text_xs(msg)))
                    .children(current.then_some(apply)),
            );
        }
        if !fmt.scalars.is_empty() {
            let f = |(k, v): &(String, String)| ui::metric_chip(labels::label(k), v.clone(), cx);
            let row = h_flex().gap_2().flex_wrap();
            card = card.child(row.children(fmt.scalars.iter().map(f)));
        }
        let (bd, mf) = (cx.theme().border, cx.theme().muted_foreground);
        let st = cx.theme().secondary.opacity(0.35);
        let cell = |s: String| ui::ellipsis(ui::text_xs(s).flex_1().min_w(px(70.)));
        for tbl in &fmt.tables {
            let more = tbl.total_rows > tbl.rows.len();
            let extra = yn(more, format!(", showing {}", tbl.rows.len()), String::new());
            let (tl, n) = (labels::label(&tbl.title), tbl.total_rows);
            let ttl = format!("{tl} ({n} rows{extra})");
            let th_c = |c: &String| cell(labels::label(c)).text_color(mf);
            let f = |c: &String| th_c(c).font_weight(FW::SEMIBOLD);
            let cs = tbl.columns.iter().map(f);
            let th = h_flex().gap_2().pb_1().border_b_1().border_color(bd);
            let trs = tbl.rows.iter().enumerate().map(|(ri, vals)| {
                let r = h_flex().gap_2().py_0p5().px_1().rounded_sm();
                let r = r.when(ri % 2 == 1, |r| r.bg(st));
                r.children(vals.iter().cloned().map(cell))
            });
            let b_el = inset_box(cx).children([ui::bold_xs(ttl), th.children(cs)]);
            card = card.child(b_el.children(trs));
        }
        for (title, items) in &fmt.lists {
            let ttl = ui::bold_xs(format!("{} ({})", labels::label(title), items.len()));
            card = card.child(inset_box(cx).children([ttl, ui::muted_xs(items.join(" · "), cx)]));
        }
        for (title, pairs) in &fmt.nested {
            let f = |(k, v): &(String, String)| ui::kv_row(labels::label(k), v.clone(), cx);
            let b_el = inset_box(cx).child(ui::bold_xs(labels::label(title)));
            card = card.child(b_el.children(pairs.iter().map(f)));
        }
        card.into_any_element()
    }
    fn copy_manage_result(&mut self, run_id: u64, cx: &mut Context<Self>) {
        let Some(run) = self.manage.displayed_run().filter(|r| r.id == run_id) else {
            return;
        };
        if let Ok(json) = run.clipboard_json() {
            cx.write_to_clipboard(ClipboardItem::new_string(json));
            self.manage.copied_notice = true;
            cx.notify();
        }
    }
    fn render_manage_history(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let runs: Vec<ActionRun> = self.manage.history.iter().take(12).cloned().collect();
        let t = cx.theme();
        let (lh, dg, mf) = (t.list_hover, t.danger, t.muted_foreground);
        let rows = runs.into_iter().map(|run| {
            let (rc, name, args) = (run.clone(), run.action_name.clone(), run.arguments.clone());
            let col = yn(run.outcome.is_err(), dg, mf);
            let sum = ui::ellipsis(flex_el(ui::text_xs(run.summary_line())));
            let cb = on_w!(cx, move |t, w, cx| {
                t.manage.preview_id = None; // Inspecting a historical preview is not permission to apply.
                t.manage.last_run = Some(rc.clone());
                t.select_manage_action(&name, Some(&args), false, w, cx);
            });
            let r = h_flex().id(("manage-hist", run.id as usize)).gap_2();
            let r = r.px_2().py_1().rounded_sm().cursor_pointer();
            let r = r.hover(move |r| r.bg(lh)).on_click(cb);
            r.children([ui::medium_xs(run.action_title.clone()), sum.text_color(col)])
        });
        let s = format!(
            "{} ({})",
            self.tr("Recent Actions"),
            self.manage.history.len()
        );
        let ttl = ui::muted_xs(s, cx).font_weight(FW::SEMIBOLD);
        let c = lg_card("manage-history", cx).gap_1().child(ttl);
        c.children(rows).into_any_element()
    }
}

/// Produce a concise 1-sentence desktop UI summary from a verbose MCP tool description.
fn concise_action_summary(desc: &str) -> String {
    let norm = desc.split_whitespace().collect::<Vec<_>>().join(" ");
    let (bs, mut out, mut i) = (norm.as_bytes(), String::with_capacity(norm.len()), 0);
    let lo_s = |r: &str| r.as_bytes().first().is_some_and(u8::is_ascii_lowercase);
    let pfx = "game_ save_ desktop_ server_ fm_";
    let is_t = |w: &str| pfx.split(' ').any(|p| w.strip_prefix(p).is_some_and(lo_s));
    let sep = |c: char| !c.is_ascii_alphanumeric() && c != '_';
    while i < bs.len() {
        if bs[i] == b'(' {
            let (mut d, mut j) = (1usize, i + 1);
            while j < bs.len() && d > 0 {
                d = d + usize::from(bs[j] == b'(') - usize::from(bs[j] == b')');
                j += 1;
            }
            if d == 0 && norm[i + 1..j - 1].split(sep).any(is_t) {
                out.truncate(out.trim_end_matches(' ').len());
                i = j;
                continue;
            }
        }
        let ch = norm[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    let mut stripped = String::with_capacity(out.len());
    for w in out.split_whitespace() {
        if !stripped.is_empty() && !w.starts_with(['.', ',', ';', ':']) {
            stripped.push(' ');
        }
        stripped.push_str(w);
    }
    let (mut depth, mut sent) = (0usize, stripped.as_str());
    let no_a = |r: &str| !r.as_bytes().last().is_some_and(u8::is_ascii_alphabetic);
    for (idx, ch) in stripped.char_indices() {
        depth = (depth + usize::from(ch == '(')).saturating_sub(usize::from(ch == ')'));
        if ch == '.' && depth == 0 {
            let (pre, rest) = (&stripped[..idx], &stripped[idx + 1..]);
            let sp = rest.is_empty() || rest.starts_with(char::is_whitespace);
            let lo = pre.to_ascii_lowercase();
            let is_a = |a| lo.strip_suffix(a).is_some_and(no_a);
            if sp && !pre.ends_with('.') && !"e.g i.e etc vs mr mrs dr no".split(' ').any(is_a) {
                sent = &stripped[..=idx];
                break;
            }
        }
    }
    if sent.chars().count() <= 160 {
        return sent.to_owned();
    }
    let end = sent.char_indices().nth(160).map_or(sent.len(), |x| x.0);
    let mut sl = &sent[..end];
    let sp = sl.rfind(char::is_whitespace).filter(|&s| s >= 20);
    sl = &sl[..sp.unwrap_or(sl.len())];
    let (mut d, mut open) = (0usize, None);
    for (i, ch) in sl.char_indices() {
        if ch == '(' && d == 0 {
            open = Some(i);
        }
        d = (d + usize::from(ch == '(')).saturating_sub(usize::from(ch == ')'));
        open = open.filter(|_| d > 0);
    }
    sl = &sl[..open.filter(|&p| p >= 30).unwrap_or(sl.len())];
    fn trim_p(s: &str) -> &str {
        s.trim_end_matches(|c: char| c.is_whitespace() || ",;:-—–(".contains(c))
    }
    fn cut(x: &str) -> Option<&str> {
        const STOP: &str = " and| or| a| an| the| of| to| for| with| in| on";
        STOP.split('|').find_map(|w| x.strip_suffix(w))
    }
    let mut s = trim_p(sl);
    while let Some(r) = (s.len() > 40).then(|| cut(s)).flatten() {
        s = trim_p(r);
    }
    yn(s.ends_with(['.', '…']), s.to_owned(), format!("{s}…"))
}

#[cfg(test)]
mod summary_tests {
    use super::concise_action_summary;

    #[test]
    fn strips_internal_mcp_tool_parens_and_keeps_first_sentence() {
        let desc = "Attend and answer a live press conference on PressConferenceCard (opened via game_inbox_open_action with \"Ir à Conferência de Imprensa\"). Omit `choices` and `auto` to read the current question.";
        assert_eq!(
            concise_action_summary(desc),
            "Attend and answer a live press conference on PressConferenceCard."
        );
    }

    #[test]
    fn summarizes_advance_game_concisely_without_tool_list() {
        let desc = "Play the career forward without a click: press Continue, clear the inbox on the way (send the assistant to each press conference, then mark the rest read) and stop where the game needs a decision this tool does not take: a new message with options to choose. Returns next_step (game_inbox_respond, game_trade_offer).";
        let out = concise_action_summary(desc);
        assert!(out.chars().count() <= 165, "too long: {out}");
        assert!(!out.contains("game_inbox_respond"));
        assert!(!out.contains("game_trade_offer"));
        assert!(out.ends_with('…'));
        assert!(!out.ends_with("and…"));
    }

    #[test]
    fn preserves_short_descriptions_verbatim() {
        let desc = "Save the current career to disk.";
        assert_eq!(concise_action_summary(desc), desc);
    }
}
