//! The selected player's lightweight, dismissible profile drawer.

use super::super::*;
use super::player_profile_sections::{compact_money, compact_money_range, percent_bar, readable};
use super::ui::{Btn::*, *};
use crate::app::player_profile_data::*;
use Glyph as G;
use serde_json::Value;

type RR = tactical_ai::RoleRating;
type CachedJson = (Option<Rc<Value>>, Option<Rc<Vec<RR>>>);
type HeroCtx<'a> = (Option<&'a Value>, Option<&'a [RR]>, Option<i32>);
fn ds(s: &'static str, d: Div) -> Div {
    d.debug_selector(move || s.into())
}
fn fl1(d: Div) -> Div {
    d.flex_1().min_w(px(0.))
}
fn tip_b(sel: &'static str, b: Button, tip: impl Into<SharedString>) -> Div {
    tagged(sel, b.tooltip(tip))
}
fn ttip(s: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    let s = s.into();
    move |w, cx| gpui_component::tooltip::Tooltip::new(s.clone()).build(w, cx)
}
impl FmScoutr {
    pub(crate) fn render_player_profile(
        &mut self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(p) = self.player_profile.clone() else {
            return div().into_any_element();
        };
        let pl = &p.row;
        let (pw, full) = drawer_width_for(self.table_room(w, cx), 500.);
        let e_yr = |e: &SaveEntry| Some(i32::from(e.info.as_ref()?.game_date?.year));
        let sn = self.selected_snapshot();
        let s_yr = || sn?.game_date.as_deref()?.get(..4)?.parse().ok();
        let sy = self.selected_entry().and_then(e_yr).or_else(s_yr);
        let editing = matches!(&self.player_edit, Some(e) if e.uid == pl.uid as u32);
        let ready_json = match &p.detail {
            PlayerProfileLoad::Ready(j) => Some(j),
            _ => None,
        };
        let (parsed, roles) = self.cached_profile_json(ready_json);
        let (uid, starred) = (pl.uid, self.is_shortlisted(pl.uid));
        let f_st = on!(cx, move |t, cx| t.toggle_shortlist(uid, cx));
        let st_l = self.tr(["Shortlist", "Saved"][usize::from(starred)]);
        let t0 = self.tr("Star this player in the career's shortlist; the save is not changed");
        let t1 = self.tr("Remove this player from the career's shortlist");
        let (sid, sst) = ("toggle-player-shortlist", Btn::ctoggle(starred));
        let st_b = ibtn(sid, G::Star, st_l, sst, f_st);
        let star_act = tip_b(
            "player-shortlist-toggle",
            st_b,
            [t0, t1][usize::from(starred)],
        );
        let cand = self.compare_candidate.clone();
        let lang = self.display_preferences.language;
        let cmp_act = ready_json.cloned().map(|json| {
            let row = pl.clone();
            let is_c = matches!(&cand, Some(c) if c.uid == row.uid);
            let cur = cand.as_ref().map(|c| (c.uid, c.name.as_str()));
            let (_, tip) = crate::player_compare::compare_button_text(cur, row.uid);
            let fc = on!(cx, move |t, cx| {
                t.select_for_comparison(row.clone(), &json, cx);
            });
            let lbl = self.tr(["Compare", "Comparing"][usize::from(is_c)]);
            let (id, st) = ("select-player-for-compare", Btn::ctoggle(is_c));
            let b = ibtn(id, G::Compare, lbl, st, fc);
            tip_b("player-compare-select", b, tip)
        });
        let cmp_note = match (&cand, &self.compare_error) {
            (_, Some(e)) => Some(danger_xs(e.clone(), cx)),
            (Some(c), None) if !c.name.is_empty() && c.uid != uid => {
                let n = &c.name;
                let m = match lang {
                    Language::English => {
                        format!("{n} is selected for comparison; open another player to compare.")
                    }
                    Language::Portuguese => format!(
                        "{n} está selecionado para comparação; abre outro jogador para comparar."
                    ),
                };
                Some(muted_xs(m, cx))
            }
            _ => None,
        };
        let (edit_ready, edit_uid) = (ready_json.is_some(), uid as u32);
        let refusal = (!editing).then(|| self.player_edit_refusal()).flatten();
        let edit_act = (edit_ready || editing).then(|| {
            let lbl = self.tr(["Edit", "Stop editing"][usize::from(editing)]);
            let dtip = self.tr("Stage fixed-width changes and write them to a verified copy");
            let tip = refusal.unwrap_or(dtip);
            let fe = on!(cx, move |t, cx| {
                match &t.player_edit {
                    Some(e) if e.uid == edit_uid => (t.player_edit, t.edit_error) = (None, None),
                    _ => t.start_player_edit(cx),
                }
                cx.notify();
            });
            let b = ibtn("toggle-player-edit", G::FileText, lbl, COutline, fe);
            tip_b("player-edit-toggle", b.disabled(refusal.is_some()), tip)
        });
        let edit_note = match (&self.edit_error, &self.player_edit) {
            (None, _) if edit_ready && refusal.is_some() => {
                let el = muted_xs(refusal.unwrap_or_default(), cx);
                Some(ds("player-edit-refusal", el))
            }
            (Some(e), _) => Some(danger_xs(e.clone(), cx)),
            (None, Some(e)) if e.uid == edit_uid => {
                let a =
                    self.tr("Applied to a new save copy. The editor keeps the journal for undo.");
                let m = match &e.status {
                    EditStatus::Applied { .. } => a.into(),
                    EditStatus::Undone { .. } => {
                        self.tr("The edit was undone into a new save copy.").into()
                    }
                    _ => match lang {
                        Language::English => format!(
                            "{} change(s) staged. Editing writes a new save copy; the source is never touched.",
                            e.changed_count()
                        ),
                        Language::Portuguese => format!(
                            "{} alteração(ões) preparada(s). A edição cria uma nova cópia; o ficheiro original nunca é alterado.",
                            e.changed_count()
                        ),
                    },
                };
                Some(muted_xs(m, cx))
            }
            _ => None,
        };
        let f_cl = on!(cx, |t, cx| t.close_profile(cx));
        let b = ibtn(
            "close-player-profile",
            G::ArrowLeft,
            self.tr("Back"),
            CGhost,
            f_cl,
        );
        let back = tip_b(
            "player-profile-close",
            b,
            self.tr("Return to the players table"),
        );
        let t_nm = ellipsis(fl1(title_sm(pl.name.clone())));
        let left = h_flex().flex_1().min_w(px(150.)).gap_1p5();
        let left = left.items_center().children([back.flex_shrink_0(), t_nm]);
        let right = h_flex().gap_1().items_center().flex_shrink_0();
        let ask_name = pl.name.clone();
        let f_ask = on_w!(cx, move |t, w, cx| t
            .ask_chat_about_player(&ask_name, uid, w, cx));
        let ask_b = ibtn(
            "player-ask-chat",
            G::Sparkles,
            self.tr("Ask the Chat"),
            CGhost,
            f_ask,
        );
        let ask_act = tip_b(
            "player-ask-chat-tip",
            ask_b,
            self.tr("Open the Chat with this player named"),
        );
        let right = right
            .child(star_act)
            .children(cmp_act)
            .children(edit_act)
            .child(ask_act);
        let top = h_flex().gap_2().items_center().justify_between();
        let top = top.flex_wrap().children([left, right]);
        let fixed_tabs = (!editing && edit_ready).then(|| self.render_profile_tabs(cx));
        let body: AnyElement = if editing {
            self.render_player_edit(cx)
        } else {
            let (pr, rs) = (parsed.as_deref(), roles.as_deref().map(Vec::as_slice));
            let hero = self.hero(&p, (pr, rs, sy), cx);
            let msg = |h, sub| v_flex().p_3().gap_2().children([h, sub]).into_any_element();
            let tab_body = match &p.detail {
                PlayerProfileLoad::Loading => {
                    let h = div()
                        .text_sm()
                        .child(self.tr("Loading this player's full profile…"));
                    let m = self.tr("Reading one archived record; the save file is not reopened.");
                    msg(h, muted_xs(m, cx))
                }
                PlayerProfileLoad::Failed(e) => {
                    let h = div().text_sm().text_color(cx.theme().danger);
                    msg(h.child(self.tr("Profile unavailable")), text_xs(e.clone()))
                }
                PlayerProfileLoad::Ready(j) => self.render_profile_tab_body(j, pr, pw, sy, cx),
            };
            let all = self.player_profile_all_fields;
            let sc_id = self.player_profile_section.scroller_id(all);
            let inner = v_flex().gap_3().pb_3().child(hero).child(h_rule(cx));
            let sc = div().id(sc_id).flex_1().min_h(px(0.)).overflow_y_scroll();
            sc.pr_1().child(inner.child(tab_body)).into_any_element()
        };
        let mut kids = vec![top.into_any_element()];
        let ns = [cmp_note, edit_note].into_iter().flatten();
        kids.extend(ns.map(IntoElement::into_any_element));
        kids.extend(fixed_tabs);
        let foot = muted_xs(self.tr("From the selected imported snapshot"), cx);
        kids.extend([body, foot.into_any_element()]);
        let ov = gpui::black().opacity(if cx.theme().is_dark() { 0.5 } else { 0.28 });
        let on_bg = cx.listener(|t, _, _, cx| t.close_profile(cx));
        let (bd, pop) = ("player-profile-backdrop", "player-profile-popup");
        drawer(bd, pop, pw, full, ov, kids, on_bg, cx)
    }
    fn close_profile(&mut self, cx: &mut Context<Self>) {
        (self.player_profile, self.player_edit, self.edit_error) = (None, None, None);
        cx.notify();
    }
    fn cached_profile_json(&mut self, json: Option<&Rc<str>>) -> CachedJson {
        let Some(j) = json else {
            return (None, None);
        };
        if let Some((_, v, r)) = self
            .profile_json_cache
            .as_ref()
            .filter(|c| Rc::ptr_eq(&c.0, j))
        {
            return (Some(v.clone()), Some(r.clone()));
        }
        let Ok(val) = serde_json::from_str::<Value>(j) else {
            return (None, None);
        };
        let roles = Rc::new(tactical_ai::evaluate_player_value(&val));
        let val = Rc::new(val);
        self.profile_json_cache = Some((j.clone(), val.clone(), roles.clone()));
        (Some(val), Some(roles))
    }
    fn hero(&self, p: &OpenPlayerProfile, h: HeroCtx<'_>, cx: &mut Context<Self>) -> AnyElement {
        let ((parsed, roles, sy), pl) = (h, &p.row);
        let t = cx.theme();
        let (m, mf, pri, link) = (t.muted, t.muted_foreground, t.primary, t.link);
        let (gb, bdr, sec) = (t.group_box, t.border, t.secondary);
        let (warn_r, ok_r) = (readable(t.warning, cx), readable(t.success, cx));
        let pri_r = readable(pri, cx);
        let face = self.graphics.player_portrait(pl);
        let pic = crate::graphics::picture(face, &pl.name, 76., m, mf);
        let j_nat = parsed.and_then(|v| match v.get("nation_id")? {
            Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            Value::Number(num) => num.as_i64().map(|id| crate::nations::label(Some(id)).text),
            _ => None,
        });
        let nation = j_nat.or_else(|| pl.nation_id.map(|id| crate::nations::label(Some(id)).text));
        let pos_pill = (!pl.positions.is_empty()).then(|| {
            tinted_pill(pl.positions.join(", "), pri.opacity(0.14), pri_r).flex_shrink_0()
        });
        let pnm = ellipsis(fl1(div()).text_base()).child(pl.name.clone());
        let pnm = pnm.font_weight(gpui::FontWeight::SEMIBOLD);
        let club_el = if let Some(club) = &pl.club {
            let fc = club.clone();
            let cid = pl.club_uid.and_then(|u| self.graphics.club(u));
            let cr = crate::graphics::crest(cid, club, 20., m, mf);
            let f = on_w!(cx, move |t, w, cx| t.filter_by_club(&fc, w, cx));
            let lnk = ds("player-profile-club", ellipsis(fl1(div()))).id("player-profile-club");
            let lnk = lnk.text_sm().text_color(link).cursor_pointer();
            let lnk = lnk.hover(|l| l.underline());
            let lnk = lnk.tooltip(ttip(self.tr("Show this club's players in the table")));
            let row = h_flex().gap_1p5().items_center().child(cr);
            row.child(lnk.on_click(f).child(club.clone()))
        } else {
            muted_xs(self.tr("Free agent"), cx)
        };
        let mut meta = h_flex().gap_2().items_center().flex_wrap();
        meta = meta.text_xs().text_color(mf);
        if let Some(n) = nation {
            let r = h_flex().gap_1().items_center();
            meta = meta.child(r.child(small_icon(G::Globe, mf)).child(n));
        }
        meta = meta.children(pl.age.map(|a| format!("{} {a}", self.tr("Age"))));
        let top_h = h_flex().gap_1p5().items_center();
        let top_h = top_h.child(pnm).children(pos_pill);
        let id_m = meta.child(format!("ID · {}", pl.uid));
        let info = fl1(v_flex().gap_1()).children([top_h, club_el, id_m]);
        let pa_d = pl.potential_ability.map(|v| v.to_string());
        let pa_d = pa_d.or_else(|| parsed.and_then(potential_range_label));
        let pa_d = pa_d.unwrap_or_else(|| "—".into());
        let tv = parsed.and_then(|v| v.get("transfer_value")?.as_i64());
        let real = pl.transfer_value.or(tv);
        let (a, w, ca) = (pl.age, pl.wage, pl.current_ability);
        let (pa, ce) = (pl.potential_ability, pl.contract_end.as_deref());
        let est = estimate_market_value(a, Some(ca), pa, w, ce, sy);
        let c3 = [None, Some(ok_r), Some(warn_r)];
        let tier = |v, h, m| c3[usize::from(v >= m) + usize::from(v >= h)];
        let ca_c = tier(ca, 160, 135).or((ca >= 110).then_some(pri_r));
        let pa_c = pl.potential_ability.and_then(|v| tier(v, 170, 145));
        let prefs = &self.display_preferences;
        let lang = prefs.language;
        let val_s = real.map_or_else(|| self.tr("Not listed").into(), |v| compact_money(v, prefs));
        let est_s = est.map_or_else(|| "—".into(), |(a, b)| compact_money_range(a, b, prefs));
        let fm = |v| prefs.money(v);
        let est_t = est.map(|(a, b)| match lang {
            Language::English => format!("Estimated market value: {} – {}", fm(a), fm(b)),
            Language::Portuguese => format!("Valor de mercado estimado: {} – {}", fm(a), fm(b)),
        });
        let wg_s = pl.wage.map_or_else(|| "—".into(), |w| prefs.wage(w));
        let kpis = [
            ("CA", pl.current_ability.to_string(), ca_c, None),
            ("PA", pa_d, pa_c, None),
            (self.tr("Value"), val_s, None, real.map(|v| prefs.money(v))),
            (self.tr("Est. Value"), est_s, None, est_t),
            (self.tr("Wage"), wg_s, None, None),
        ];
        let mut stats = h_flex().gap_1p5().flex_wrap();
        for (i, (lbl, val, col, tip)) in kpis.into_iter().enumerate() {
            let v_el = ellipsis(bold_xs(val));
            let v_el = v_el.when_some(col, |d, c| d.text_color(c));
            let mw = px([66., 92.][usize::from(i == 3)]);
            let tile = v_flex().id(("player-hero-kpi", i)).min_w(mw).flex_1();
            let tile = tile.gap_0p5().px_2().py_1p5().rounded_md().bg(gb);
            let tile = tile.border_1().border_color(bdr);
            let tile = tile.children([ellipsis(muted_xs(lbl, cx)), v_el]);
            stats = stats.child(tile.when_some(tip, |d, t| d.tooltip(ttip(t))));
        }
        let cond = parsed.and_then(condition_percent);
        let sharp = parsed.and_then(sharpness_percent);
        let fitness = (cond.is_some() || sharp.is_some()).then(|| {
            let c = cond.map(|v| percent_bar(G::HeartPulse, self.tr("Condition"), v, cx));
            let s = sharp.map(|v| percent_bar(G::Activity, self.tr("Sharpness"), v, cx));
            h_flex().gap_3().flex_wrap().children(c).children(s)
        });
        let best_roles = roles.and_then(|rs| {
            let top: Vec<_> = rs.iter().filter(|r| r.score > 0.0).take(3).collect();
            if top.is_empty() {
                return None;
            }
            let pills = top.into_iter().map(|r| {
                let sc =
                    [mf, pri_r, ok_r][usize::from(r.score >= 60.0) + usize::from(r.score >= 75.0)];
                let p = h_flex().gap_1().items_center().px_2().py_0p5();
                let p = p.rounded_sm().bg(sec).text_xs();
                let s_el = bold_xs(format!("{:.0}/100", r.score)).text_color(sc);
                let rn = format!("{} ({})", r.role_name, r.best_position);
                p.child(rn).child(s_el)
            });
            let r = ds("player-best-roles", h_flex().gap_1p5().items_center());
            let r = r.flex_wrap().child(muted_xs(self.tr("Best Roles:"), cx));
            Some(r.children(pills))
        });
        let acts = "Report:game_player_read,Offer:game_transfer_offer,Shortlist:game_shortlist_manage,Status:game_transfer_status,Talk:game_player_talk,Actions:game_player_action";
        let mut live = ds("player-live-actions", h_flex().gap_1().items_center());
        live = live.flex_wrap().child(muted_xs(self.tr("Live:"), cx));
        for (i, pair) in acts.split(',').enumerate() {
            if let Some((lbl, act)) = pair.split_once(':') {
                let t_lbl = self.tr(lbl);
                let n = pl.name.clone();
                let tip = match lang {
                    Language::English => format!("Open {t_lbl} for {n} in Manage"),
                    Language::Portuguese => format!("Abrir {t_lbl} para {n} em Gerir"),
                };
                let f = on_w!(cx, move |t, w, cx| t
                    .open_player_live_action(act, &n, w, cx));
                let b = btn(("player-live-action", i), t_lbl, CGhost, f);
                live = live.child(b.tooltip(tip));
            }
        }
        let nc = self.note_card(pl.uid, cx);
        let hero = h_flex().gap_3().items_center().child(pic).child(info);
        let col = v_flex().gap_2().children([hero, stats]).children(fitness);
        let col = col.children(best_roles).children([live, nc]);
        col.into_any_element()
    }
    fn note_card(&self, uid: i64, cx: &mut Context<Self>) -> Div {
        let k = NoteKind::Player;
        let ent = self.selected_entry();
        let saved = ent.and_then(|e| self.notes.get(&e.name, k, uid));
        let saved = saved.map(str::to_owned);
        let editing = self.note_target == Some((k, uid));
        let t = cx.theme();
        let (mf, bdr, gb) = (t.muted_foreground, t.border, t.group_box);
        let mut c = ds("player-note-section", v_flex().gap_1().p_2());
        c = c.rounded_md().border_1().border_color(bdr).bg(gb);
        if editing {
            let fs = on!(cx, move |t, cx| t.save_entity_note(k, uid, cx));
            let fd = on!(cx, |t, cx| (t.note_target = None, cx.notify()));
            let inp = fl1(div()).child(gpui_component::input::Input::new(&self.note_input));
            let (s, id) = ("player-note-save", "save-player-note");
            let sb = tbtn(s, id, self.tr("Save note"), Primary, fs);
            let db = btn("done-player-note", self.tr("Done"), Ghost, fd);
            let row = h_flex().gap_1p5().items_center().children([inp, sb]);
            let h = bold_xs(self.tr("Manager Note")).text_color(mf);
            c = c.children([h, row.child(db)]);
        } else {
            let fe = on_w!(cx, move |t, w, cx| (
                t.sync_note_input_for(k, uid, w, cx),
                cx.notify()
            ));
            let (s, id) = ("player-note-edit", "edit-player-note");
            let lbl = self.tr(["Add note", "Edit note"][usize::from(saved.is_some())]);
            let eb = tbtn(s, id, lbl, COutline, fe);
            let s_txt = saved
                .as_deref()
                .unwrap_or(self.tr("No note yet"))
                .to_owned();
            let txt = ellipsis(fl1(text_xs(s_txt)));
            let txt = txt.when(saved.is_none(), |d| d.text_color(mf));
            let h = bold_xs(self.tr("Manager Note:")).text_color(mf);
            let lhs = fl1(h_flex().gap_1p5().items_center()).children([h, txt]);
            let row = h_flex().gap_2().items_center().justify_between();
            c = c.child(row.children([lhs, eb]));
        }
        c.children(self.notes_error.clone().map(|e| danger_xs(e, cx)))
    }
}
