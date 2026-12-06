//! Renders the Manager Home Dashboard: live game status, blocker alert banner, next match,
//! recent results strip, squad health, finances snapshot and quick navigation grid.

use super::super::*;
use super::ui::{Btn::*, *};
use crate::dashboard_view::DashboardData;
use crate::fixtures_view::FixtureRow;
use crate::manage_view::ManageTab;
use Glyph as G;
use serde_json::json;

fn ds(s: &'static str, d: Div) -> Div {
    d.debug_selector(move || s.into())
}
fn bar_card(sel: &'static str, cx: &App) -> Div {
    let t = cx.theme();
    let b = ds(sel, h_flex().w_full().rounded_lg().bg(t.group_box));
    let b = b.border_1().border_color(t.border);
    b.items_center().justify_between().flex_wrap()
}
fn scard(sel: &'static str, ttl: impl Into<SharedString>, r: Option<AnyElement>, cx: &App) -> Div {
    ds(sel, card_lg(cx)).child(section_header(ttl, r))
}
fn hw() -> Div {
    h_flex().gap_2().flex_wrap()
}
fn h15() -> Div {
    h_flex().gap_1p5().items_center().flex_wrap()
}
impl FmScoutr {
    pub(crate) fn render_home(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pane = ds("home-pane", v_flex().flex_1().min_h(px(0.)));
        let pane = pane.id("home-pane").w_full().overflow_y_scroll();
        let pane = pane.gap_3().pb_4().child(self.home_live_bar(cx));
        let pane = pane.children(self.home_blocker(cx));
        let qnav = self.home_quick_nav(cx);
        if self.selected_entry().is_none() {
            let ob = self.home_onboarding(cx);
            return pane.children([ob, qnav]).into_any_element();
        }
        if self.dashboard.is_reading() {
            let m = "Reading squad, fixtures, finances and injuries from the selected save.";
            let c = card_lg(cx).children([title_sm("Loading club dashboard…"), muted_xs(m, cx)]);
            return pane.children([c, qnav]).into_any_element();
        }
        if let Some(err) = self.dashboard.error().map(str::to_owned) {
            let fr = on!(cx, |t, cx| (t.dashboard.reset(), t.start_dashboard(cx)));
            let fi = on!(cx, |t, cx| t.start_import(cx));
            let fm = on!(cx, |t, cx| t.open_manage_view(cx));
            let (l1, l2, l3) = (
                self.tr("Refresh data"),
                self.tr("Import save"),
                self.tr("Manage Game"),
            );
            let imp = self.selected_snapshot_id().is_none().then(|| {
                let b = ibtn("home-error-import", G::Download, l2, Primary, fi);
                b.disabled(self.import_running())
            });
            let b1 = ibtn("home-retry-dashboard", G::Refresh, l1, Outline, fr);
            let b3 = ibtn("home-error-manage", G::Shield, l3, Ghost, fm);
            let acts = hw().child(b1).children(imp).child(b3);
            let h = title_sm(format!("Dashboard read stopped: {err}"));
            let c = card_lg(cx).children([h.text_color(cx.theme().danger), acts]);
            return pane.children([c, qnav]).into_any_element();
        }
        let Some(data) = self.dashboard.data().cloned() else {
            let ob = self.home_onboarding(cx);
            return pane.children([ob, qnav]).into_any_element();
        };
        let nm = self.home_next_match(&data, cx);
        let fin = self.home_finances(&data, cx);
        let mid = h_flex().w_full().gap_3().items_start().flex_wrap();
        let c1 = self.home_club_header(&data, cx);
        let c3 = self.home_recent_results(&data, cx);
        let c4 = self.home_squad_health(&data, cx);
        let cards = [c1, mid.children([nm, fin]), c3, c4, qnav];
        pane.children(cards).into_any_element()
    }
    fn home_live_bar(&mut self, cx: &mut Context<Self>) -> Div {
        let (st_txt, conn) = self.manage.connection_summary();
        let prob = self.manage.probing_live;
        let busy = self.manage.running_action.is_some();
        let t = cx.theme();
        let dot_c = if conn { t.success } else { t.muted_foreground };
        let ic = small_icon(G::Clock, dot_c);
        let left = h_flex().gap_2().items_center().min_w(px(0.));
        let left = left.child(status_dot(conn, cx)).child(ic);
        let left = left.child(title_sm(st_txt));
        let fp = on!(cx, |t, cx| t.probe_live_game(cx));
        let fm = on!(cx, |t, cx| t.open_manage_view(cx));
        let fk = on!(cx, |t, cx| {
            (t.palette_open, t.palette_selected) = (true, 0);
            cx.notify();
        });
        let pl = self.tr(["Check State", "Checking…"][usize::from(prob)]);
        let ml = self.tr("Manage Game");
        let b1 = ibtn("home-probe-live", G::Refresh, pl, Outline, fp);
        let b2 = ibtn("home-open-manage", G::Shield, ml, Primary, fm);
        let b3 = ibtn("home-open-palette", G::Search, "Ctrl+K", Ghost, fk);
        let r = h15().children([b1.disabled(prob || busy), b2, b3]);
        let b = bar_card("home-live-bar", cx).gap_2().p_3();
        b.children([left, r])
    }
    fn home_blocker(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let st = self.manage.live.as_ref().filter(|s| s.connected)?;
        let ok = |f: &&str| !f.eq_ignore_ascii_case("CanContinue") && !f.is_empty();
        let blk = st.flow_state.as_deref().filter(ok);
        if st.is_live_match != Some(true) && blk.is_none() {
            return None;
        }
        let headline = match (st.is_live_match == Some(true), st.match_screen.as_deref()) {
            (true, Some(s)) => format!("Live match active ({s})"),
            (true, None) => "Live match active".into(),
            _ => format!(
                "Action required before continuing: {}",
                blk.unwrap_or("Blocked")
            ),
        };
        let busy = self.manage.running_action.is_some();
        let fi = on_w!(cx, |t, w, cx| {
            t.open_manage_view(cx);
            t.select_manage_tab(ManageTab::Inbox, w, cx);
            t.run_manage_action("game_inbox_list", json!({}), false, cx);
        });
        let fm = on_w!(cx, |t, w, cx| {
            t.open_manage_view(cx);
            t.select_manage_tab(ManageTab::MatchDay, w, cx);
        });
        let fc = on_w!(cx, |t, w, cx| {
            t.open_manage_view(cx);
            t.select_manage_action("game_continue", None, true, w, cx);
        });
        let cl = self.tr("Continue");
        let b1 = btn("home-blocker-inbox", "Open Inbox", Outline, fi).disabled(busy);
        let b2 = btn("home-blocker-match", "Open Match Day", Outline, fm);
        let b3 = btn("home-blocker-continue", cl, Primary, fc).disabled(busy);
        let acts = h_flex().gap_1().items_center().flex_wrap();
        let acts = acts.children([b1, b2, b3]);
        let warn = cx.theme().warning;
        let bar = ds("home-blocker-banner", h_flex().gap_2().p_3());
        let bar = bar.rounded_lg().bg(warn.opacity(0.14)).border_l_2();
        let bar = bar.border_color(warn).items_center().justify_between();
        let ttl = bold_xs(headline).flex_1().min_w(px(180.));
        Some(bar.flex_wrap().children([ttl, acts]))
    }
    fn home_onboarding(&mut self, cx: &mut Context<Self>) -> Div {
        let fm = on!(cx, |t, cx| t.open_manage_view(cx));
        let fs = on!(cx, |t, cx| (t.show_settings = true, cx.notify()));
        let msg = "Select a Football Manager save in the sidebar to inspect squad health, upcoming fixtures, and club finances — or jump straight into Manage Game.";
        let (l1, l2) = (self.tr("Manage Game"), self.tr("Settings"));
        let b1 = ibtn("home-onboard-manage", G::Shield, l1, Primary, fm);
        let b2 = ibtn("home-onboard-settings", G::Settings, l2, Outline, fs);
        let c = ds("home-onboarding", card_lg(cx)).child(title_sm("Welcome to Scoutr"));
        c.child(muted_xs(msg, cx)).child(hw().children([b1, b2]))
    }
    fn home_club_header(&mut self, data: &DashboardData, cx: &mut Context<Self>) -> Div {
        let name = data.club_name.as_deref().unwrap_or("Managed Club");
        let (m, mf) = (cx.theme().muted, cx.theme().muted_foreground);
        let cid = data
            .club_uid
            .and_then(|id| self.graphics.club(i64::from(id)));
        let crest = crate::graphics::crest(cid, name, 48., m, mf);
        let d_fn = |d| self.display_preferences.game_date_text(d);
        let date = data.in_game_date.as_deref().map(d_fn);
        let date = date.as_deref().unwrap_or("Date unknown");
        let (ft, tot) = (data.squad_first_team, data.squad_total);
        let sub = format!("In-game date: {date} · {ft} first-team ({tot} total)");
        let info = v_flex().gap_0p5().min_w(px(0.));
        let info = info.children([title_lg(name.to_owned()).truncate(), muted_xs(sub, cx)]);
        let left = h_flex().gap_3().items_center().min_w(px(0.));
        let left = left.child(crest).child(info);
        let fq = on!(cx, |t, cx| t.set_view(View::Squad, cx));
        let ff = on!(cx, |t, cx| t.set_view(View::Fixtures, cx));
        let (l1, l2) = (self.tr("Squad"), self.tr("Fixtures"));
        let b1 = ibtn("home-hdr-squad", G::Squad, l1, Outline, fq);
        let b2 = ibtn("home-hdr-fixtures", G::CalendarClock, l2, Outline, ff);
        let r = h_flex().gap_1p5().children([b1, b2]);
        let b = bar_card("home-club-header", cx).gap_3().p_4();
        b.children([left, r])
    }
    fn home_next_match(&mut self, data: &DashboardData, cx: &mut Context<Self>) -> Div {
        let ff = on!(cx, |t, cx| t.set_view(View::Fixtures, cx));
        let b = btn("home-next-fixtures", "Full Schedule", CGhost, ff).into_any_element();
        let card = scard("home-next-match", "Next Match", Some(b), cx);
        let card = card.flex_1().min_w(px(280.));
        if let Some(m) = &data.next_match {
            let (vt, vbg) = venue_badge(&m.venue, cx);
            let date = self.display_preferences.game_date_text(&m.date);
            let p = tinted_pill(vt, vbg, cx.theme().foreground);
            let nm = title_sm(m.opponent.clone()).truncate();
            let opp = h_flex().gap_2().items_center().children([p, nm]);
            let sub = muted_xs(format!("{date} · {}", m.competition), cx);
            card.children([opp, sub])
        } else {
            card.child(muted_xs("No upcoming fixture scheduled in this save.", cx))
        }
    }
    fn home_finances(&mut self, data: &DashboardData, cx: &mut Context<Self>) -> Div {
        let mo = data.latest_finance_month.as_deref();
        let mo = mo.map(|m| self.display_preferences.game_date_text(m));
        let title = mo.map_or_else(|| String::from("Finances"), |m| format!("Finances · {m}"));
        let card = scard("home-finances", title, None, cx)
            .flex_1()
            .min_w(px(280.));
        let (err, ok) = (cx.theme().danger, cx.theme().success);
        let bal_c = data.latest_balance.map(|v| [ok, err][usize::from(v < 0)]);
        let items = [
            (Some(G::Money), "Balance", data.latest_balance, bal_c),
            (None, "Income", data.latest_income, None),
            (None, "Expenditure", data.latest_expenditure, None),
        ];
        let p = &self.display_preferences;
        let mk = |(ic, l, v, c): (_, _, Option<i64>, _)| {
            v.map(|n| stat_chip(ic, l, p.signed_money(n), c, cx))
        };
        let chips: Vec<_> = items.into_iter().filter_map(mk).collect();
        let empty = "No monthly finance record found for this club.";
        match chips.is_empty() {
            true => card.child(muted_xs(empty, cx)),
            false => card.child(hw().children(chips)),
        }
    }
    fn home_recent_results(&mut self, data: &DashboardData, cx: &mut Context<Self>) -> Div {
        let card = scard("home-recent-results", "Recent Results", None, cx);
        if data.recent_results.is_empty() {
            return card.child(muted_xs("No recent played fixtures recorded.", cx));
        }
        let rs = data.recent_results.iter().take(6).enumerate();
        let pills = rs.map(|(i, r)| self.result_pill(i, r, cx));
        card.child(hw().children(pills))
    }
    fn result_pill(&self, i: usize, r: &FixtureRow, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let tag = r.result_tag.unwrap_or("—");
        let (bg, fg) = result_tag_colors(tag, cx);
        let score = r.score.as_deref().unwrap_or("—");
        let date = self.display_preferences.game_date_text(&r.date);
        let (vt, _) = venue_badge(&r.venue, cx);
        let t = cx.theme();
        let (bg_c, bdr, hov) = (t.background, t.border, t.list_hover);
        let l1 = bold_xs(format!("{} {score}", r.opponent));
        let l2 = muted_xs(format!("{date} · {vt}"), cx);
        let p = h_flex().id(("home-result-pill", i)).gap_2().px_2p5();
        let p = p
            .py_1p5()
            .rounded_md()
            .bg(bg_c)
            .border_1()
            .border_color(bdr);
        let p = p.items_center().cursor_pointer().hover(move |e| e.bg(hov));
        let f = on!(cx, |t, cx| t.set_view(View::Fixtures, cx));
        let txt = v_flex().children([l1, l2]);
        p.on_click(f).children([tinted_pill(tag, bg, fg), txt])
    }
    fn home_squad_health(&mut self, data: &DashboardData, cx: &mut Context<Self>) -> Div {
        let (warn, err) = (cx.theme().warning, cx.theme().danger);
        let f1 = |v: Option<f64>| v.map_or_else(|| "—".into(), |x| format!("{x:.1}"));
        let f0 = |v: Option<f64>| v.map_or_else(|| "—".into(), |x| format!("{x:.0}"));
        let nz = |n, c| (n > 0).then_some(c);
        let (ft, ex) = (data.squad_first_team, data.expiring_6m);
        let (ij, su) = (data.injured_count, data.suspended);
        let (gc, gh) = (Some(G::CalendarClock), Some(G::HeartPulse));
        let chips = [
            (Some(G::Squad), "First Team", ft.to_string(), None),
            (None, "Avg Age", f1(data.avg_age), None),
            (None, "Avg CA", f0(data.avg_ca), None),
            (gc, "Expiring 6m", ex.to_string(), nz(ex, warn)),
            (gh, "Injured", ij.to_string(), nz(ij, err)),
            (None, "Loaned In", data.loaned_in.to_string(), None),
            (None, "Loaned Out", data.loaned_out.to_string(), None),
            (None, "Suspensions", su.to_string(), nz(su, warn)),
        ];
        let row = hw().children(
            chips
                .into_iter()
                .map(|(ic, l, v, c)| stat_chip(ic, l, v, c, cx)),
        );
        let inj = (!data.injured_players.is_empty()).then(|| {
            let p = &self.display_preferences;
            let rs = data.injured_players.iter().take(8);
            let rs = rs.map(|(n, d)| kv_row(n.clone(), format_injury_detail(p, d), cx));
            v_flex().gap_1().children(rs)
        });
        scard("home-squad-health", "Squad Health", None, cx)
            .child(row)
            .children(inj)
    }
    fn home_quick_nav(&mut self, cx: &mut Context<Self>) -> Div {
        let links = [
            ("Players", G::Players, View::Players),
            ("Squad", G::Squad, View::Squad),
            ("Fixtures", G::CalendarClock, View::Fixtures),
            ("Manage", G::Shield, View::Manage),
            ("Clubs", G::Building, View::Catalog(CatalogView::Clubs)),
            ("Staff", G::Person, View::Catalog(CatalogView::Staff)),
            ("Compare", G::Compare, View::Compare),
            ("Saves", G::Archive, View::Saves),
        ];
        let btns = links.into_iter().enumerate().map(|(i, (lbl, ic, v))| {
            let f = on!(cx, move |t, cx| t.set_view(v, cx));
            ibtn(("home-nav", i), ic, self.tr(lbl), Outline, f)
        });
        let c = ds("home-quick-nav", card_lg(cx)).child(bold_xs("Quick Navigation"));
        c.child(h15().children(btns))
    }
}
fn stat_chip(ic: Option<G>, l: &'static str, v: String, c: Option<gpui::Hsla>, cx: &App) -> Div {
    let t = cx.theme();
    let ic_el = ic.map(|g| small_icon(g, c.unwrap_or(t.muted_foreground)));
    let hdr = h_flex().gap_1().items_center().children(ic_el);
    let hdr = hdr.child(muted_xs(l, cx));
    let chip = v_flex().gap_0p5().px_3().py_2().min_w(px(110.));
    let chip = chip.rounded_md().bg(t.background).border_1();
    let chip = chip.border_color(t.border);
    let v_el = title_sm(v).text_color(c.unwrap_or(t.foreground));
    chip.children([hdr, v_el])
}
fn format_injury_detail(prefs: &Preferences, detail: &str) -> String {
    match detail.rsplit_once(" · since ") {
        Some((pre, raw)) => format!("{pre} · since {}", prefs.game_date_text(raw.trim())),
        None => detail.to_owned(),
    }
}
fn venue_badge(venue: &str, cx: &App) -> (&'static str, gpui::Hsla) {
    let t = cx.theme();
    match venue {
        "Home" => ("H", t.primary.opacity(0.22)),
        "Away" => ("A", t.secondary),
        "Neutral" => ("N", t.warning.opacity(0.22)),
        _ => ("?", t.warning.opacity(0.22)),
    }
}
fn result_tag_colors(tag: &str, cx: &App) -> (gpui::Hsla, gpui::Hsla) {
    let t = cx.theme();
    match tag {
        "W" => (t.success.opacity(0.22), t.success),
        "L" => (t.danger.opacity(0.22), t.danger),
        "D" => (t.warning.opacity(0.22), t.warning),
        _ => (t.secondary, t.muted_foreground),
    }
}

#[cfg(test)]
mod tests {
    use super::format_injury_detail;
    use crate::preferences::{DateStyle, Preferences};

    #[test]
    fn format_injury_detail_formats_since_date_with_user_preference() {
        let mut prefs = Preferences {
            date_style: DateStyle::European,
            ..Preferences::default()
        };
        assert_eq!(
            format_injury_detail(&prefs, "Pulled Hamstring · since 2026-07-31"),
            "Pulled Hamstring · since 31/07/2026"
        );
        prefs.date_style = DateStyle::Iso;
        assert_eq!(
            format_injury_detail(&prefs, "Pulled Hamstring · since 2026-07-31"),
            "Pulled Hamstring · since 2026-07-31"
        );
        assert_eq!(
            format_injury_detail(&prefs, "Pulled Hamstring"),
            "Pulled Hamstring"
        );
    }
}
