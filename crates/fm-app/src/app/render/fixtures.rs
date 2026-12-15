//! Renders the Fixtures & Calendar tab: filterable fixture list and per-player match depth.

use super::super::*;
use super::ui::{Btn::*, *};
use crate::fixtures_view::{FixtureFilter as FF, FixtureRow, MatchPlayerStat};
use crate::manage_view::ManageTab;
use Glyph as G;
use gpui::FontWeight as FW;
use serde_json::json;

fn pick<T>(c: bool, a: T, b: T) -> T {
    if c { a } else { b }
}
fn ds<E: gpui::InteractiveElement>(s: &'static str, e: E) -> E {
    e.debug_selector(move || s.into())
}
fn hc() -> Div {
    h_flex().gap_2().items_center()
}
fn fx(d: Div, w: f32) -> Div {
    d.w(px(w)).flex_shrink_0()
}
fn fl1(d: Div) -> Div {
    d.flex_1().min_w(px(0.))
}
fn pad_m(m: &'static str, cx: &App) -> AnyElement {
    div().p_4().child(muted_sm(m, cx)).into_any_element()
}
impl FmScoutr {
    pub(crate) fn render_fixtures(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (up_n, pl_n) = (self.fixtures.upcoming.len(), self.fixtures.played.len());
        let (active, reading) = (self.fixtures.filter, self.fixtures.is_reading());
        let mut chips = h_flex().gap_1p5().items_center().flex_wrap();
        for (i, flt) in FF::ALL.into_iter().enumerate() {
            let n = match flt {
                FF::All => up_n + pl_n,
                FF::Upcoming => up_n,
                FF::Played => pl_n,
            };
            let f = on!(cx, move |t, cx| (t.fixtures.set_filter(flt), cx.notify()));
            let (lbl, st) = (
                format!("{} ({n})", self.tr(flt.label())),
                Btn::toggle(active == flt),
            );
            let b = btn(("fixtures-filter", i), lbl, st, f);
            let sel = format!("fixtures-filter-{}", flt.label().to_ascii_lowercase());
            chips = chips.child(div().debug_selector(move || sel.clone()).child(b));
        }
        let mk_ref = || on!(cx, |t, cx| (t.fixtures.clear(), t.start_fixtures(cx)));
        let rlbl = self.tr("Reload");
        let ref_b = ibtn("fixtures-refresh", G::Refresh, rlbl, Outline, mk_ref());
        let club_el = self.fixtures.club_name.clone().map(|c| muted_xs(c, cx));
        let ic = small_icon(G::CalendarClock, cx.theme().primary);
        let top_l = hc().child(ic).child(title_lg(self.tr("Fixtures")));
        let sub = match self.display_preferences.language {
            Language::English => {
                format!("{up_n} upcoming · {pl_n} played · Click any played match for player stats")
            }
            Language::Portuguese => format!(
                "{up_n} próximos · {pl_n} jogados · Clica num jogo disputado para ver estatísticas"
            ),
        };
        let left = v_flex().gap_0p5().min_w(px(0.));
        let left = left.children([top_l.children(club_el), muted_xs(sub, cx)]);
        let right = hc().flex_wrap().child(chips).child(ref_b.disabled(reading));
        let hdr = h_flex().w_full().gap_3().items_center();
        let hdr = hdr.justify_between().flex_wrap().children([left, right]);
        let body: AnyElement = if reading {
            pad_m(self.tr("Reading fixtures from the save file…"), cx)
        } else if let Some(err) = self.fixtures.error.clone() {
            let rb = ibtn("fixtures-retry", G::Refresh, rlbl, Outline, mk_ref());
            let err_s = match self.display_preferences.language {
                Language::English => format!("Fixtures read stopped: {err}"),
                Language::Portuguese => format!("Leitura do calendário interrompida: {err}"),
            };
            let msg = danger_xs(err_s, cx).text_sm();
            card_lg(cx).child(msg).child(rb).into_any_element()
        } else {
            let vis = self.fixtures.visible_fixtures();
            let vis: Vec<_> = vis.into_iter().cloned().collect();
            if vis.is_empty() {
                let ea = "No fixtures found for the managed club in this save.";
                let m = self.tr(pick(up_n + pl_n == 0, ea, "No fixtures match this filter."));
                pad_m(m, cx)
            } else {
                let sel_ix = self.fixtures.selected_fixture;
                let sel_pl = self.fixtures.selected_row().filter(|r| r.played).cloned();
                let mut list = v_flex().id("fixtures-list").flex_1().min_h(px(0.));
                list = list.min_w(px(0.)).overflow_y_scroll().gap_1p5().pr_1();
                for (i, r) in vis.iter().enumerate() {
                    list = list.child(self.fixture_row(i, r, sel_ix == Some(i), cx));
                }
                match sel_pl {
                    Some(sel) => {
                        let wide = self.table_room(w, cx) >= 860.;
                        let depth = self.fixture_depth(&sel, wide, cx);
                        let bx = pick(wide, h_flex().items_start(), v_flex());
                        let bx = bx.flex_1().min_h(px(0.)).w_full().gap_3();
                        bx.child(list).child(depth).into_any_element()
                    }
                    None => list.into_any_element(),
                }
            }
        };
        let root = ds("fixtures-pane", v_flex().id("fixtures-pane"));
        let root = root.flex_1().min_h(px(0.)).w_full().gap_3();
        root.child(hdr).child(body).into_any_element()
    }
    pub(super) fn fixture_opponent_art(
        &self,
        row: &FixtureRow,
        size: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let t = cx.theme();
        let image = row
            .opponent_uid
            .and_then(|uid| self.graphics.save_club(&self.save_artwork, uid));
        crate::graphics::crest(image, &row.opponent, size, t.muted, t.muted_foreground)
    }

    pub(super) fn fixture_competition_art(
        &self,
        row: &FixtureRow,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let image = self
            .graphics
            .save_competition(&self.save_artwork, row.competition_id?)?;
        let t = cx.theme();
        Some(crate::graphics::crest(
            Some(image),
            &row.competition,
            16.,
            t.muted,
            t.muted_foreground,
        ))
    }

    fn fixture_row(
        &self,
        i: usize,
        row: &FixtureRow,
        sel: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let date = self.display_preferences.game_date_text(&row.date);
        let right: Div = match row.played {
            true => {
                let tag = row.result_tag.unwrap_or("—");
                let (bg, fg) = result_colors(tag, cx);
                let s = row.score.as_deref().unwrap_or("—").to_owned();
                let sc = div().text_sm().font_weight(FW::BOLD).child(s);
                let p = tinted_pill(tag, bg, fg).px_2();
                hc().flex_shrink_0().children([sc, p])
            }
            false => {
                let fm = on_w!(cx, |t, w, cx| {
                    t.set_view(View::Manage, cx);
                    t.select_manage_tab(ManageTab::MatchDay, w, cx);
                });
                let fo = on_w!(cx, |t, w, cx| {
                    t.set_view(View::Manage, cx);
                    t.select_manage_action("game_opposition_report_read", None, true, w, cx);
                    t.run_manage_action("game_opposition_report_read", json!({}), false, cx);
                });
                let b1 = btn(("fixture-match-day", i), self.tr("Match Day"), COutline, fm);
                let id2 = ("fixture-opp-report", i);
                let b2 = btn(id2, self.tr("Opposition Report"), CGhost, fo);
                let rh = h_flex().gap_1().items_center().flex_shrink_0();
                rh.children([b1, b2])
            }
        };
        let (vc, vbg) = venue_style(&row.venue, cx);
        let vchip = fx(div(), 26.).py_0p5().rounded_sm().bg(vbg);
        let vchip = vchip.text_center().text_xs().font_weight(FW::BOLD);
        let comp = h_flex().gap_1().items_center().min_w(px(0.));
        let comp = comp
            .children(self.fixture_competition_art(row, cx))
            .child(comp_chip(&row.competition, cx));
        let label =
            fl1(v_flex().gap_0p5()).children([ellipsis(title_sm(row.opponent.clone())), comp]);
        let opp = fl1(h_flex().gap_2().items_center().min_w(px(0.)))
            .child(self.fixture_opponent_art(row, 26., cx))
            .child(label);
        let d_el = fx(muted_xs(date, cx), 88.);
        let left = fl1(hc())
            .min_w(px(180.))
            .children([d_el, vchip.child(vc), opp]);
        let t = cx.theme();
        let bg = pick(sel, t.list_active, t.group_box);
        let (bdr, hov) = (pick(sel, t.primary, t.border), t.list_hover);
        let mut line = h_flex().id(("fixture-row", i));
        line = line.debug_selector(move || format!("fixture-row-{i}"));
        line = line
            .w_full()
            .gap_x_3()
            .gap_y_1p5()
            .px_3()
            .py_2()
            .rounded_md();
        line = line.items_center().justify_between().flex_wrap().bg(bg);
        line = line.border_1().border_color(bdr).children([left, right]);
        if row.played {
            let fs = on!(cx, move |t, cx| t.select_fixture_row(i, cx));
            line = line.cursor_pointer().hover(move |s| s.bg(hov)).on_click(fs);
        }
        line.into_any_element()
    }
    fn fixture_depth(&self, sel: &FixtureRow, side: bool, cx: &mut Context<Self>) -> AnyElement {
        let date = self.display_preferences.game_date_text(&sel.date);
        let (tag, stats) = (sel.result_tag.unwrap_or("—"), &self.fixtures.match_stats);
        let (tbg, tfg) = result_colors(tag, cx);
        let rs = stats.iter().filter_map(|s| s.rating).filter(|r| *r > 0.0);
        let top_r = rs.reduce(f64::max);
        let t = cx.theme();
        let (pri, mf, bdr) = (t.primary, t.muted_foreground, t.border);
        let fc = on!(cx, |t, cx| {
            t.fixtures.selected_fixture = None;
            t.fixtures.match_stats.clear();
            cx.notify();
        });
        let close = btn("fixture-depth-close", self.tr("Close"), Ghost, fc);
        let bsm = |s: String| div().text_sm().font_weight(FW::BOLD).child(s);
        let k_hdr = h_flex().gap_1p5().items_center();
        let k_hdr = k_hdr.child(small_icon(G::Activity, pri));
        let k_hdr = k_hdr.child(bold_xs(self.tr("MATCH PLAYER STATS")).text_color(mf));
        let lang = self.display_preferences.language;
        let sc = sel.score.as_deref().unwrap_or("—").to_owned();
        let opp = bsm(format!("vs {}", sel.opponent));
        let p = tinted_pill(tag, tbg, tfg);
        let m_row = hc().flex_wrap().children([opp, bsm(sc), p]);
        let venue = venue_label(&sel.venue, lang);
        let d_txt = muted_xs(format!("{date} · {venue}"), cx);
        let meta = h_flex().gap_1p5().items_center().flex_wrap();
        let meta = meta.children([d_txt, comp_chip(&sel.competition, cx)]);
        let hl = fl1(v_flex().gap_0p5()).children([k_hdr, m_row, meta]);
        let hdr = h_flex().w_full().gap_2().items_start().justify_between();
        let body: AnyElement = match stats.is_empty() {
            true => {
                let m = self.tr("No per-player match stats available for this fixture.");
                div().py_3().child(muted_xs(m, cx)).into_any_element()
            }
            false => {
                let cs = "Pos:40:0,Min:34:1,G:24:1,A:24:1,Rat:38:1,Sub:56:1";
                let th_cs = cs.split(',').map(|c| {
                    let mut it = c.split(':');
                    let l = i18n::tr(lang, it.next().unwrap_or(""));
                    let w = it.next().unwrap_or("0").parse().unwrap_or(0.);
                    let r = it.next() == Some("1");
                    let d = fx(div(), w).when(r, |d| d.text_right());
                    d.child(l)
                });
                let th = h_flex().w_full().gap_2().px_2().py_1().border_b_1();
                let th = th.border_color(bdr).text_xs().font_weight(FW::SEMIBOLD);
                let th = th.text_color(mf).child(fl1(div()).child(self.tr("Player")));
                let rows = stats.iter().map(|s| {
                    let top = top_r.is_some_and(|b| s.rating.is_some_and(|r| (r - b).abs() < 1e-4));
                    stat_row(s, top, lang, cx)
                });
                let sc = v_flex().id("fixture-match-depth-rows").flex_1();
                let sc = sc.min_h(px(0.)).overflow_y_scroll().gap_1();
                let sc = sc.child(th.children(th_cs)).children(rows);
                sc.into_any_element()
            }
        };
        let hdr = hdr.child(hl).child(close);
        let p = ds("fixture-match-depth", card(cx).rounded_lg());
        let p = p.children([hdr, h_rule(cx)]).child(body);
        let p = match side {
            true => p.w(px(460.)).flex_shrink_0().min_h(px(0.)),
            false => p.w_full().max_h(px(320.)),
        };
        p.into_any_element()
    }
}
fn venue_label(v: &str, lang: Language) -> &str {
    if v.eq_ignore_ascii_case("home") {
        match lang {
            Language::English => "Home",
            Language::Portuguese => "Casa",
        }
    } else {
        i18n::tr(lang, v)
    }
}
fn comp_chip(comp: &str, cx: &App) -> Div {
    let t = cx.theme();
    let c = h_flex().gap_1().items_center().px_1p5().py_0p5();
    let c = c.rounded_sm().bg(t.secondary).min_w(px(0.));
    let c = c.child(small_icon(G::Trophy, t.muted_foreground));
    c.child(ellipsis(muted_xs(comp.to_owned(), cx)))
}
fn stat_num(n: u32, w: f32) -> Div {
    let (fw, txt) = match n > 0 {
        true => (FW::BOLD, n.to_string()),
        false => (FW::NORMAL, "·".into()),
    };
    fx(div(), w).text_right().font_weight(fw).child(txt)
}
fn stat_row(s: &MatchPlayerStat, top: bool, lang: Language, cx: &App) -> Div {
    let t = cx.theme();
    let rcol = match s.rating {
        Some(r) if r >= 7.5 => t.success,
        Some(r) if r < 6.3 => t.danger,
        _ => t.foreground,
    };
    let sub = match (lang, s.started, s.entered, s.left) {
        (Language::English, false, Some(m), _) => format!("On {m}'"),
        (Language::Portuguese, false, Some(m), _) => format!("Ent. {m}'"),
        (_, false, None, _) => i18n::tr(lang, "Sub").into(),
        (Language::English, true, _, Some(off)) => format!("Off {off}'"),
        (Language::Portuguese, true, _, Some(off)) => format!("Saiu {off}'"),
        (_, true, _, None) => String::from("XI"),
    };
    let fw = pick(top, FW::SEMIBOLD, pick(s.started, FW::MEDIUM, FW::NORMAL));
    let nm = ellipsis(fl1(div())).font_weight(fw);
    let ic = top.then(|| small_icon(G::Award, t.warning_active));
    let nbox = fl1(h_flex().gap_1().items_center());
    let nbox = nbox.children(ic).child(nm.child(s.player.clone()));
    let mins = s.minutes.map_or_else(|| "—".into(), |m| format!("{m}'"));
    let rat = s.rating.map_or_else(|| "—".into(), |r| format!("{r:.1}"));
    let r_el = fx(div(), 38.).text_right().font_weight(FW::SEMIBOLD);
    let pos_el = ellipsis(fx(muted_xs(s.position.clone(), cx), 40.));
    let min_el = fx(div(), 34.).text_right().child(mins);
    let sub_el = fx(muted_xs(sub, cx), 56.).text_right();
    let (g, a) = (
        stat_num(s.goals as u32, 24.),
        stat_num(s.assists as u32, 24.),
    );
    let r_el = r_el.text_color(rcol).child(rat);
    let r = row_box(cx).w_full().text_xs();
    let r = r.when(top, |r| r.border_1().border_color(t.warning.opacity(0.6)));
    r.children([nbox, pos_el, min_el, g, a, r_el, sub_el])
}
fn venue_style(v: &str, cx: &App) -> (&'static str, gpui::Hsla) {
    let t = cx.theme();
    match v.to_ascii_lowercase().as_str() {
        "home" => ("H", t.primary.opacity(0.18)),
        "away" => ("A", t.warning.opacity(0.18)),
        _ => ("N", t.muted),
    }
}
fn result_colors(tag: &str, cx: &App) -> (gpui::Hsla, gpui::Hsla) {
    let t = cx.theme();
    match tag {
        "W" => (t.success.opacity(0.2), t.success),
        "L" => (t.danger.opacity(0.2), t.danger),
        "D" => (t.warning.opacity(0.2), t.warning_active),
        _ => (t.muted, t.muted_foreground),
    }
}
