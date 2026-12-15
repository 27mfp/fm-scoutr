//! The staff drawer: a read-only panel over the Staff table with portrait, KPIs and fields.

use super::super::*;
use super::player_profile_sections::readable;
use super::ui::{Btn::*, *};
use crate::graphics::picture;
use crate::staff_profile::{Detail, Group};
use Glyph as G;

fn ftrunc(d: Div) -> Div {
    ellipsis(d.flex_1().min_w(px(0.)))
}
fn any(e: impl IntoElement) -> AnyElement {
    e.into_any_element()
}
fn ic_row(g: G, col: gpui::Hsla, c: impl IntoElement) -> Div {
    h_flex()
        .gap_1()
        .items_center()
        .child(small_icon(g, col))
        .child(c)
}
fn ds(s: &'static str, d: Div) -> Div {
    d.debug_selector(move || s.into())
}

impl FmScoutr {
    pub(crate) fn render_staff_profile(
        &mut self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(p) = self.staff_profile.clone() else {
            return div().into_any_element();
        };
        let (dw, full) = drawer_width_for(self.table_room(w, cx), 500.);
        let fc = on!(cx, |t, cx| t.close_staff_profile(cx));
        let b = ibtn(
            "close-staff-profile",
            G::ArrowLeft,
            self.tr("Back"),
            CGhost,
            fc,
        );
        let b = b.tooltip(self.tr("Return to the staff table"));
        let back = tagged("staff-profile-close", b).flex_shrink_0();
        let nm = ftrunc(title_sm(p.name.clone()));
        let left = h_flex().flex_1().min_w(px(0.)).gap_1p5();
        let left = left.items_center().children([back, nm]);
        let stf = muted_xs(self.tr("STAFF"), cx).flex_shrink_0();
        let top = h_flex().gap_2().items_center().justify_between();
        let top = top.children([left, stf]);

        let t = cx.theme();
        let (m, mf, pri, ov) = (t.muted, t.muted_foreground, t.primary, t.overlay);
        let face = p.unique_id.and_then(|id| self.graphics.face(id));
        let pic = picture(face, &p.name, 64., m, mf);
        let mut meta = h_flex().gap_2().items_center().flex_wrap();
        meta = meta.text_xs().text_color(mf);
        if let Some(n) = &p.nation {
            meta = meta.child(ic_row(G::Globe, mf, n.clone()));
        }
        let lang = self.display_preferences.language;
        if let Some(age) = p.age {
            meta = meta.child(format!("{} {age}", self.tr("Age")));
        }
        let jc = readable(pri, cx);
        let job = p.job.clone().map(|j| {
            tinted_pill(i18n::tr(lang, &j).to_owned(), pri.opacity(0.14), jc).flex_shrink_0()
        });
        let club = p.club_name.clone().map(|c| {
            h_flex()
                .gap_1p5()
                .items_center()
                .child(crate::graphics::crest(
                    p.club_uid.and_then(|uid| self.graphics.club_icon(uid)),
                    &c,
                    18.,
                    m,
                    mf,
                ))
                .child(ftrunc(div().text_sm().child(c)))
        });
        let hrow = h_flex().gap_1p5().items_center();
        let hrow = hrow.child(ftrunc(title_lg(p.name.clone()))).children(job);
        let hinfo = v_flex().flex_1().min_w(px(0.)).gap_1().child(hrow);
        let hinfo = hinfo
            .children(club)
            .child(meta.child(format!("ID · {}", p.uid)));

        let has_kpi =
            p.ca.is_some() || p.pa.is_some() || p.wage.is_some() || p.contract_end.is_some();
        let kpis = has_kpi.then(|| {
            let warn = readable(cx.theme().warning, cx);
            let ok = readable(cx.theme().success, cx);
            let tier = |v, hi, mid, lo| match v {
                Some(x) if x >= hi => Some(warn),
                Some(x) if x >= mid => Some(ok),
                Some(x) if x >= lo => Some(jc),
                _ => None,
            };
            let d = |v: Option<i64>| v.map_or_else(|| "—".into(), |x| x.to_string());
            let s = |v: &Option<String>| v.clone().unwrap_or_else(|| "—".into());
            let t1 = kpi_tile(None, "CA", d(p.ca), tier(p.ca, 150, 125, 100), cx);
            let t2 = kpi_tile(None, "PA", d(p.pa), tier(p.pa, 160, 135, i64::MAX), cx);
            let t3 = kpi_tile(Some(G::Money), self.tr("Wage"), s(&p.wage), None, cx);
            let t4 = kpi_tile(
                Some(G::CalendarClock),
                self.tr("Contract end"),
                s(&p.contract_end),
                None,
                cx,
            );
            h_flex().gap_1p5().flex_wrap().children([t1, t2, t3, t4])
        });

        let acts = [
            ("Offer Contract", "game_staff_hire"),
            ("Dismiss Staff", "game_staff_dismiss"),
            ("Responsibilities", "game_staff_responsibility_assign"),
        ];
        let mut live = ds("staff-live-actions", h_flex().gap_1().items_center());
        live = live.flex_wrap().child(muted_xs(self.tr("Live:"), cx));
        for (i, (lbl, act)) in acts.into_iter().enumerate() {
            let lbl = self.tr(lbl);
            let n = p.name.clone();
            let tip = match lang {
                Language::English => format!("Open {lbl} for {n} in Manage"),
                Language::Portuguese => format!("Abrir {lbl} para {n} em Gerir"),
            };
            let f = on_w!(cx, move |t, w, cx| t
                .open_player_live_action(act, &n, w, cx));
            let b = btn(("staff-live-action", i), lbl, CGhost, f);
            live = live.child(b.tooltip(tip));
        }

        let details = match &p.detail {
            Detail::Loading => any(muted_sm(self.tr("Reading this staff member's fields…"), cx)),
            Detail::Failed(e) => {
                let msg = match lang {
                    Language::English => format!("Could not read the profile: {e}"),
                    Language::Portuguese => format!("Não foi possível ler o perfil: {e}"),
                };
                let d = danger_xs(msg, cx).text_sm();
                any(ds("staff-profile-error", d))
            }
            Detail::Ready(groups) => {
                let cs = groups
                    .iter()
                    .enumerate()
                    .map(|(i, g)| staff_group_card(g, i, lang, cx));
                any(ds("staff-profile-fields", v_flex().gap_3()).children(cs))
            }
        };
        let hero = h_flex().gap_3().items_center().child(pic).child(hinfo);
        let body = v_flex().gap_3().pb_3().child(hero).children(kpis);
        let body = body.children([live, h_rule(cx)]).child(details);
        let sc = div().id("staff-profile-scroll").flex_1().min_h(px(0.));
        let sc = sc.overflow_y_scroll().pr_1().child(body);
        let foot = muted_xs(self.tr("From the selected imported snapshot"), cx);
        let kids = [any(top), any(h_rule(cx)), any(sc), any(foot)];
        let on_bg = cx.listener(|t, _, _, cx| t.close_staff_profile(cx));
        let (bd, pop) = ("staff-profile-backdrop", "staff-profile-popup");
        drawer(bd, pop, dw, full, ov, kids, on_bg, cx)
    }
}

fn kpi_tile(ic: Option<G>, lbl: &str, val: String, acc: Option<gpui::Hsla>, cx: &App) -> Div {
    let t = cx.theme();
    let ic_el = ic.map(|g| small_icon(g, t.muted_foreground));
    let hdr = h_flex().gap_1().items_center().children(ic_el);
    let hdr = hdr.child(ellipsis(muted_xs(lbl.to_owned(), cx)));
    let v_el = ellipsis(bold_xs(val));
    let v_el = v_el.when_some(acc, |d, c| d.text_color(c));
    let tile = v_flex().min_w(px(74.)).flex_1().gap_0p5().px_2().py_1p5();
    let tile = tile.rounded_md().bg(t.group_box).border_1();
    tile.border_color(t.border).children([hdr, v_el])
}

fn rating_colors(r: u64, graded: bool, cx: &App) -> (gpui::Hsla, gpui::Hsla, gpui::Hsla) {
    let t = cx.theme();
    let tier = |b: gpui::Hsla, op| {
        let c = readable(b, cx);
        (c, b.opacity(op), c)
    };
    let mf = t.muted_foreground;
    match (graded, r) {
        (false, _) => (t.foreground, t.secondary, t.primary.opacity(0.6)),
        (true, 18..) => tier(t.warning, 0.20),
        (true, 15..) => tier(t.success, 0.16),
        (true, 11..) => tier(t.primary, 0.14),
        (true, 6..) => (t.foreground, t.secondary, mf.opacity(0.65)),
        _ => (mf, t.muted, mf.opacity(0.35)),
    }
}

fn staff_group_card(group: &Group, gix: usize, lang: Language, cx: &App) -> Div {
    let low = group.title.to_ascii_lowercase();
    let rated = low.contains("attribute") || low.contains("personality");
    let graded = low.contains("attribute");
    let cnt = rated.then(|| {
        muted_xs(
            format!("{} {}", group.fields.len(), i18n::tr(lang, "ratings")),
            cx,
        )
    });
    let hdr = h_flex().items_center().justify_between();
    let hdr = hdr
        .child(title_sm(i18n::tr(lang, &group.title).to_owned()))
        .children(cnt);
    let mut card = border_card(cx).gap_1p5().child(hdr);
    let t = cx.theme();
    let (fg_d, mf, bdr) = (t.foreground, t.muted_foreground, t.border);
    for (fix, f) in group.fields.iter().enumerate() {
        let id = ("staff-field", gix * 1000 + fix);
        let flbl = i18n::tr(lang, &f.label).to_owned();
        if rated
            && let Ok(r) = f.value.trim().parse::<u64>()
            && r <= 20
        {
            let (fg, bg, bar) = rating_colors(r, graded, cx);
            let col = if graded && r >= 15 { fg_d } else { mf };
            let lbl = ftrunc(text_xs(flbl)).text_color(col);
            let trk = bar_track((r as f32) / 20.0, Some(64.), 4., bar, cx);
            let bdg = bold_xs(r.to_string()).w(px(26.)).py_0p5().rounded_sm();
            let bdg = bdg.bg(bg).text_center().text_color(fg);
            let rhs = h_flex().gap_1p5().items_center().flex_shrink_0();
            let rhs = rhs.children([trk, bdg]);
            let row = h_flex().id(id).gap_2().items_center().py_1().border_b_1();
            card = card.child(row.border_color(bdr).children([lbl, rhs]));
        } else {
            let mut val = div().id(id).flex_1().min_w(px(0.)).text_right();
            val = val.text_sm().child(i18n::tr(lang, &f.value).to_owned());
            if let Some(note) = f.note {
                let note = i18n::tr(lang, note);
                val = val
                    .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(note).build(w, cx));
            }
            let lbl = muted_xs(flbl, cx).w(px(136.)).flex_shrink_0();
            let row = h_flex().gap_2().items_start().py_1().border_b_1();
            card = card.child(row.border_color(bdr).child(lbl).child(val));
        }
    }
    card
}
