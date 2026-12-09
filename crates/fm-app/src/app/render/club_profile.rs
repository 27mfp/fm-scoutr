//! The club drawer: a read-only tabbed panel over the Clubs table with the club's crest,
//! financial KPIs, facilities & stadium, staff roster, sponsorships and affiliates.

use super::super::*;
use super::ui::{Btn::*, *};
use crate::club_profile::{ClubStaffItem, Detail, Field, Group};
use Glyph as G;

const CLUB_TABS: &str = "Overview,Finances,Facilities & Stadium,Staff,Affiliates & Sponsors";
const TIERS: &str = "state of the art:20,exceptional:20,superb:18,excellent:16,great:15,good:13,above average:12,average:10,adequate:9,fairly basic:7,below average:6,basic:5,limited:4,poor:3,basic / poor:2,minimal:2";

fn ic_pill(g: G, col: gpui::Hsla, txt: impl Into<SharedString>, cx: &App) -> Div {
    let p = h_flex().gap_1().items_center().px_1p5().py_0p5();
    let p = p.rounded_sm().bg(cx.theme().secondary).text_xs();
    p.child(small_icon(g, col)).child(txt.into())
}
fn ds(s: &'static str, d: Div) -> Div {
    d.debug_selector(move || s.into())
}
fn any(e: impl IntoElement) -> AnyElement {
    e.into_any_element()
}
impl FmScoutr {
    pub(crate) fn render_club_profile(&mut self, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(p) = self.club_profile.clone() else {
            return div().into_any_element();
        };
        let (dw, full) = drawer_width_for(self.table_room(w, cx), 540.);
        let (tab, sum) = (self.club_profile_tab.min(4), p.summary.as_ref());
        let sn = sum.map(|s| s.name.as_str()).filter(|s| !s.is_empty());
        let name = sn.unwrap_or(&p.name);
        let fc = on!(cx, |t, cx| t.close_club_profile(cx));
        let b = ibtn(
            "close-club-profile",
            G::ArrowLeft,
            self.tr("Back"),
            CGhost,
            fc,
        );
        let b = b.tooltip(self.tr("Return to the club table"));
        let back = tagged("club-profile-close", b).flex_shrink_0();
        let fs = on!(cx, |t, cx| {
            if let Some(p) = t.club_profile.take()
                && let Ok(uid) = u32::try_from(p.uid)
            {
                t.show_club_squad(uid, p.name, cx);
            }
        });
        let sq_b = ibtn(
            "club-profile-squad",
            G::Squad,
            self.tr("View squad"),
            COutline,
            fs,
        );
        let sq = tagged("club-profile-squad", sq_b).flex_shrink_0();
        let t_nm = ellipsis(title_sm(name.to_owned()).flex_1().min_w(px(0.)));
        let left = h_flex().flex_1().min_w(px(120.)).gap_1p5();
        let left = left.items_center().children([back, t_nm]);
        let top = h_flex().gap_2().items_center().justify_between();
        let top = top.flex_wrap().children([left, sq]);
        let mut tab_bar = h_flex().gap_1().items_center().flex_wrap().pb_2();
        tab_bar = tab_bar.border_b_1().border_color(cx.theme().border);
        for (i, title) in CLUB_TABS.split(',').enumerate() {
            let tr_title = self.tr(title);
            let lbl = match i == 3 && !p.staff_roster.is_empty() {
                true => format!("{tr_title} ({})", p.staff_roster.len()),
                false => tr_title.to_owned(),
            };
            let f = on!(cx, move |t, cx| (t.club_profile_tab = i, cx.notify()));
            let b = btn(("club-profile-tab-btn", i), lbl, Btn::tab(tab == i), f);
            let w = div().debug_selector(move || format!("club-profile-tab-{i}"));
            tab_bar = tab_bar.child(w.child(b));
        }
        let t = cx.theme();
        let (m, mf, warn, ov) = (t.muted, t.muted_foreground, t.warning, t.overlay);
        let crest = crate::graphics::crest(self.graphics.club(p.uid), name, 64., m, mf);
        let mut badges = h_flex().gap_1p5().items_center().flex_wrap();
        if let Some(n) = sum.and_then(|s| s.nation.as_deref()) {
            badges = badges.child(ic_pill(G::Globe, mf, n.to_owned(), cx));
        }
        let lang = self.display_preferences.language;
        if let Some(g) = sum.and_then(|s| s.gender.as_deref()) {
            badges = badges.child(pill(i18n::tr(lang, g).to_owned(), cx).text_color(mf));
        }
        if let Some(rep) = sum.and_then(|s| s.reputation) {
            let r = format!("Rep {}", crate::preferences::group_thousands(rep));
            badges = badges.child(ic_pill(G::Trophy, warn, r, cx));
        }
        let sh = sum.and_then(|s| s.short_name.as_deref());
        let sh = sh.filter(|s| !s.eq_ignore_ascii_case(name));
        let sh_el = sh.map(|s| ellipsis(muted_xs(s.to_owned(), cx)));
        let h_info = v_flex().flex_1().min_w(px(0.)).gap_1();
        let h_info = h_info.child(ellipsis(title_lg(name.to_owned())));
        let hero = h_flex().gap_3().items_center().child(crest);
        let hero = hero.child(h_info.children(sh_el).child(badges));
        let kpis = sum.map(|s| {
            let wb = s
                .wage_budget
                .as_ref()
                .map(|w| format!("{}: {w}", self.tr("Wage")));
            let cap = s.stadium_capacity.as_ref().map(|c| format!("Cap. {c}"));
            let sc = (s.staff_count > 0).then(|| s.staff_count.to_string());
            let items = [
                (G::Money, self.tr("Balance"), s.latest_balance.clone(), None),
                (
                    G::Money,
                    self.tr("Transfer Budget"),
                    s.transfer_budget.clone(),
                    wb,
                ),
                (G::Building, self.tr("Stadium"), s.stadium_name.clone(), cap),
                (G::Person, self.tr("Staff"), sc, None),
            ];
            h_flex().gap_2().flex_wrap().children(
                items
                    .into_iter()
                    .filter_map(|(ic, l, v, sub)| v.map(|v| club_kpi(ic, l, v, sub, cx))),
            )
        });
        let s1 = [(100, "Finances", Some("Month"))];
        let s2 = [(200, "Facilities", None), (300, "Stadiums", Some("Name"))];
        let s4 = [(400, "Sponsorships", None), (500, "Affiliates", None)];
        let body: AnyElement = match &p.detail {
            Detail::Loading => any(muted_sm(self.tr("Loading club profile…"), cx).p_3()),
            Detail::Failed(e) => {
                let d = danger_xs(e.clone(), cx).text_sm().p_3();
                any(ds("club-profile-error", d))
            }
            Detail::Ready(gs) => match tab {
                0 => self.club_overview(gs, p.staff_roster.len(), p.uid, cx),
                1 => club_sections(gs, &s1, false, lang, cx),
                2 => club_sections(gs, &s2, true, lang, cx),
                3 => self.club_staff_roster(gs, &p.staff_roster, cx),
                _ => club_sections(gs, &s4, true, lang, cx),
            },
        };
        let scroll = v_flex().id("club-profile-scroll").flex_1().min_h(px(0.));
        let scroll = scroll.overflow_y_scroll().gap_3();
        let scroll = scroll.child(hero).children(kpis).child(body);
        let kids = [any(top), any(tab_bar), any(scroll)];
        let on_bg = cx.listener(|t, _, _, cx| t.close_club_profile(cx));
        let (bd, pop) = ("club-profile-backdrop", "club-profile-popup");
        drawer(bd, pop, dw, full, ov, kids, on_bg, cx)
    }
    fn club_note_card(&self, uid: i64, cx: &mut Context<Self>) -> Div {
        let ent = self.selected_entry();
        let existing = ent.and_then(|e| self.notes.get(&e.name, NoteKind::Club, uid));
        let existing = existing.map(str::to_owned);
        let editing = self.note_target == Some((NoteKind::Club, uid));
        let edit_btn = (!editing).then(|| {
            let lbl = self.tr(["Add note", "Edit note"][usize::from(existing.is_some())]);
            let f = on_w!(cx, move |t, w, cx| {
                t.sync_note_input_for(NoteKind::Club, uid, w, cx);
                cx.notify();
            });
            any(tbtn("club-note-edit", "club-note-edit", lbl, CGhost, f))
        });
        let mut c = ds("club-note-section", card(cx));
        c = c.child(section_header(self.tr("Club Notes"), edit_btn));
        if editing {
            let fs = on!(cx, move |t, cx| t.save_entity_note(NoteKind::Club, uid, cx));
            let fc = on!(cx, |t, cx| (t.note_target = None, cx.notify()));
            let id = "club-note-save";
            let sb = tbtn(id, id, self.tr("Save note"), Primary, fs);
            let cb = btn("club-note-cancel", self.tr("Cancel"), Ghost, fc);
            c = c.child(gpui_component::input::Input::new(&self.note_input));
            c = c.child(h_flex().gap_1p5().child(sb).child(cb));
        } else if let Some(txt) = existing {
            c = c.child(text_xs(txt));
        } else {
            c = c.child(muted_xs(self.tr("No notes recorded for this club."), cx));
        }
        c.children(self.notes_error.clone().map(|e| danger_xs(e, cx)))
    }
    fn club_overview(
        &self,
        gs: &[Group],
        n: usize,
        uid: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.display_preferences.language;
        let note = self.club_note_card(uid, cx);
        let det = find_group(gs, "Club")
            .map(|g| club_field_card(self.tr("Club Details"), &g.fields, 0, lang, cx));
        let cnt = |k| match find_group(gs, k) {
            Some(g) if empty_msg(&g.fields).is_none() => split_indexed_records(&g.fields).len(),
            _ => 0,
        };
        let mut chips = h_flex().gap_2().flex_wrap();
        for l in "Finances,Stadiums,Staff,Sponsorships,Affiliates".split(',') {
            let v = if l == "Staff" { n } else { cnt(l) };
            chips = chips.child(metric_chip(self.tr(l), v.to_string(), cx));
        }
        let col = ds("club-profile-fields", v_flex().gap_3());
        col.children(det).children([chips, note]).into_any_element()
    }
    fn club_staff_roster(&self, gs: &[Group], staff: &[ClubStaffItem], cx: &App) -> AnyElement {
        let lang = self.display_preferences.language;
        if staff.is_empty() {
            let m = find_group(gs, "Staff").and_then(|g| empty_msg(&g.fields));
            let m = i18n::tr(lang, m.unwrap_or("None recorded."));
            return club_empty(m, cx);
        }
        let (m, mf) = (cx.theme().muted, cx.theme().muted_foreground);
        let rows = staff.iter().map(|s| {
            let ps = [
                s.age.map(|a| format!("{} {a}", i18n::tr(lang, "Age"))),
                s.ca.map(|c| format!("CA {c}")),
                s.pa.map(|p| format!("PA {p}")),
                s.wage.clone(),
                s.contract_end.clone(),
            ];
            let meta = ps.into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let face = s.unique_id.and_then(|id| self.graphics.face(id));
            let pic = crate::graphics::picture(face, &s.name, 28., m, mf);
            let nm = ellipsis(medium_xs(s.name.clone()));
            let jb = pill(i18n::tr(lang, &s.job).to_owned(), cx);
            let top = h_flex().gap_1p5().items_center().children([nm, jb]);
            let m_el = (!meta.is_empty()).then(|| ellipsis(muted_xs(meta, cx)));
            let info = v_flex().flex_1().min_w(px(0.)).child(top).children(m_el);
            row_box(cx).child(pic).child(info)
        });
        v_flex().gap_1p5().children(rows).into_any_element()
    }
}
fn club_sections(
    gs: &[Group],
    specs: &[(usize, &'static str, Option<&'static str>)],
    pref: bool,
    lang: Language,
    cx: &App,
) -> AnyElement {
    let mut col = v_flex().gap(gpui::rems([0.5, 0.75][usize::from(pref)]));
    let nf = Some("Not imported in this snapshot.");
    for &(gi, title, key_f) in specs {
        let grp = find_group(gs, title);
        let t_title = i18n::tr(lang, title);
        if let Some(m) = grp.map_or(nf, |g| empty_msg(&g.fields)) {
            let tm = i18n::tr(lang, m);
            let pm = pref.then(|| format!("{t_title}: {tm}"));
            col = col.child(club_empty(pm.as_deref().unwrap_or(tm), cx));
            continue;
        }
        let recs = split_indexed_records(&grp.unwrap().fields);
        for (ri, rec) in recs.iter().enumerate() {
            let f0 = key_f.and_then(|k| rec.iter().find(|f| f.label.eq_ignore_ascii_case(k)));
            let h = match (key_f, f0) {
                (Some("Month"), Some(f)) => format!("{} · {}", i18n::tr(lang, "Month"), f.value),
                (Some("Month"), None) => match lang {
                    Language::English => format!("Finance Record #{}", ri + 1),
                    Language::Portuguese => format!("Registo Financeiro #{}", ri + 1),
                },
                (Some("Name"), Some(f)) => f.value.clone(),
                (Some("Name"), None) => format!("{} #{}", i18n::tr(lang, "Stadium"), ri + 1),
                _ if title == "Facilities" => t_title.into(),
                _ => format!("{t_title} #{}", ri + 1),
            };
            col = col.child(club_field_card(&h, rec, gi + ri, lang, cx));
        }
    }
    col.into_any_element()
}
fn club_kpi(ic: G, lbl: &str, val: String, sub: Option<String>, cx: &App) -> Div {
    let t = cx.theme();
    let ic_el = small_icon(ic, t.muted_foreground);
    let hdr = h_flex().gap_1().items_center().child(ic_el);
    let hdr = hdr.child(muted_xs(lbl.to_owned(), cx));
    let tile = v_flex().gap_0p5().px_2p5().py_2().min_w(px(110.));
    let tile = tile.rounded_md().bg(t.group_box).border_1();
    let tile = tile.border_color(t.border).children([hdr, bold_xs(val)]);
    tile.children(sub.map(|s| muted_xs(s, cx)))
}
fn club_field_card(title: &str, fields: &[Field], gix: usize, lang: Language, cx: &App) -> Div {
    let pri = cx.theme().primary;
    let rows = fields.iter().enumerate().map(|(ix, f)| {
        let val = sanitize_null_text(&f.value);
        let fr = facility_rating_fraction(&f.label, &val);
        let bar = fr.map(|v| bar_track(v, None, 4., pri, cx));
        let lbl = i18n::tr(lang, &f.label).to_owned();
        let tr_val = i18n::tr(lang, &val).to_owned();
        let mut r = v_flex().id(("club-field", gix * 1000 + ix));
        r = r.gap_0p5().py_0p5().child(kv_row(lbl, tr_val, cx));
        if let Some(note) = f.note {
            let note = i18n::tr(lang, note);
            r = r.tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(note).build(w, cx));
        }
        r.children(bar)
    });
    card(cx).child(bold_xs(title.to_owned())).children(rows)
}
fn club_empty(msg: &str, cx: &App) -> AnyElement {
    any(card(cx).child(muted_xs(msg.to_owned(), cx)))
}
fn find_group<'a>(groups: &'a [Group], title: &str) -> Option<&'a Group> {
    groups.iter().find(|g| g.title.eq_ignore_ascii_case(title))
}
fn empty_msg(fields: &[Field]) -> Option<&str> {
    (fields.len() == 1 && fields[0].label.is_empty()).then_some(fields[0].value.as_str())
}
fn split_indexed_records(fields: &[Field]) -> Vec<Vec<Field>> {
    let mut recs: Vec<(Option<usize>, Vec<Field>)> = Vec::new();
    for f in fields {
        let (ix, label) = match f.label.split_once(" · ") {
            Some((h, r)) if !h.is_empty() && h.bytes().all(|b| b.is_ascii_digit()) => {
                (h.parse().ok(), r.to_owned())
            }
            _ => (None, f.label.clone()),
        };
        let cleaned = Field {
            label,
            value: f.value.clone(),
            note: f.note,
        };
        match recs.iter_mut().find(|(k, _)| *k == ix) {
            Some((_, b)) => b.push(cleaned),
            None => recs.push((ix, vec![cleaned])),
        }
    }
    recs.into_iter().map(|(_, f)| f).collect()
}
fn sanitize_null_text(raw: &str) -> String {
    let ok = |s: &&str| !s.is_empty() && !s.eq_ignore_ascii_case("null");
    let ps: Vec<_> = raw.split(',').map(str::trim).filter(ok).collect();
    match ps.is_empty() {
        true => "—".into(),
        false => ps.join(", "),
    }
}
fn facility_rating_fraction(label: &str, value: &str) -> Option<f32> {
    let low = label.to_ascii_lowercase();
    let keys = "facilit,training,youth,academy,recruitment,coaching,corporate,data";
    if !keys.split(',').any(|k| low.contains(k)) {
        return None;
    }
    let tr = value.trim();
    if let Some(n) = tr.parse::<u64>().ok().filter(|&n| n <= 20) {
        return Some((n as f32) / 20.0);
    }
    let v = tr.to_ascii_lowercase();
    let hit = |p: &str| {
        p.split_once(':')
            .filter(|(k, _)| *k == v)?
            .1
            .parse::<f32>()
            .ok()
    };
    TIERS.split(',').find_map(hit).map(|t| t / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_indexed_club_records_and_maps_facility_ratings() {
        let fields = vec![
            Field {
                label: "1 · Name".into(),
                value: "Estádio A".into(),
                note: None,
            },
            Field {
                label: "1 · Capacity".into(),
                value: "50,000".into(),
                note: None,
            },
            Field {
                label: "2 · Name".into(),
                value: "Estádio B".into(),
                note: None,
            },
        ];
        let records = split_indexed_records(&fields);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0][0].label, "Name");
        assert_eq!(records[0][1].label, "Capacity");
        assert_eq!(records[1][0].value, "Estádio B");
        assert_eq!(
            facility_rating_fraction("Training Facilities", "18"),
            Some(0.9)
        );
        assert_eq!(
            facility_rating_fraction("Corporate Facilities", "Fairly Basic"),
            Some(0.35)
        );
        assert_eq!(facility_rating_fraction("Club UID", "12"), None);
        assert_eq!(
            sanitize_null_text("Benfica, null, Estoril"),
            "Benfica, Estoril"
        );
    }
}
