//! Renders the Squad view: overview, Best XI, bulk actions, and squad rows.
use super::super::*;
use super::ui::{self, Btn, btn as b, ibtn as ib, tagged as tg};
use Btn::{CGhost as CG, COutline as CO, Ghost as G, Outline as O, Primary as P};
use Glyph as Gl;
use gpui::{FontWeight as FW, Hsla};
use gpui_component::input::Input;

type Outcome = Result<EditOutcome, String>;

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
fn chip(ic: Gl, lbl: &str, val: String, acc: Option<Hsla>, cx: &App) -> Div {
    let t = cx.theme();
    let d = h_flex().gap_1p5().px_2().py_1().rounded_md();
    let d = d.border_1().border_color(t.border).bg(t.secondary);
    let i_el = ui::small_icon(ic, acc.unwrap_or(t.muted_foreground));
    let l_el = div().text_color(t.muted_foreground).child(lbl.to_owned());
    let v_el = div().font_weight(FW::SEMIBOLD).child(val);
    let v_el = v_el.text_color(acc.unwrap_or(t.foreground));
    let d = d.items_center().text_xs().child(i_el);
    d.children([l_el, v_el])
}
fn fmt_opt(v: Option<f32>, p: usize) -> String {
    v.map_or_else(|| "—".into(), |x| format!("{x:.p$}"))
}

impl FmScoutr {
    pub(crate) fn render_squad(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let club = self.squad.club().map(str::to_owned);
        let (reading, summary) = (
            self.squad.is_reading(),
            squad_view::localize_summary(self.squad.summary(), self.display_preferences.language),
        );
        let error = self.squad.error().map(str::to_owned);
        let entry = self.selected_entry();
        let chosen = entry.and_then(|e| self.squad.chosen_for(&e.path)).cloned();
        let picked = chosen.is_some();
        let cuid = chosen.as_ref().map(|c| i64::from(c.club_uid));
        let cuid = cuid.or_else(|| self.managed_club.as_ref().map(|(u, _)| i64::from(*u)));
        let cname = club.clone().unwrap_or_else(|| self.tr("Squad").into());
        let crest = (club.is_some() || cuid.is_some()).then(|| {
            let (img, t) = (
                cuid.and_then(|id| self.graphics.save_club(&self.save_artwork, id)),
                cx.theme(),
            );
            crate::graphics::crest(img, &cname, 40., t.muted, t.muted_foreground)
        });
        let ic = ui::small_icon(Gl::Squad, cx.theme().primary);
        let top = h2().child(ic).child(ui::ellipsis(ui::title_lg(cname)));
        let sub = (!summary.is_empty()).then(|| ui::ellipsis(ui::muted_xs(summary, cx)));
        let t_blk = v_flex().flex_1().min_w(px(0.)).gap_0p5().child(top);
        let back = picked.then(|| {
            let cb = on!(cx, |t, cx| t.show_own_squad(cx));
            let btn = ib(
                "squad-own-club",
                Gl::ArrowLeft,
                self.tr("Back to my club"),
                O,
                cb,
            );
            tg("squad-own-club", btn)
        });
        let hdr = h_flex().gap_3().items_center().flex_wrap().children(crest);
        let hdr = hdr.child(t_blk.children(sub)).children(back);
        let lang = self.display_preferences.language;
        let body: AnyElement = match (error, reading, club) {
            (Some(e), _, _) => {
                let d = div().p_3().text_sm().text_color(cx.theme().danger);
                let s = match lang {
                    Language::English => format!("Squad read stopped: {e}"),
                    Language::Portuguese => format!("Leitura do plantel interrompida: {e}"),
                };
                d.child(s).into_any_element()
            }
            (None, false, Some(_)) => self.render_squad_rows(w, cx),
            (None, rd, _) => {
                let rm = self.tr("Reading the club and its players out of the save…");
                let m = ui::muted_sm(yn(rd, rm, self.tr(squad_view::NO_CLUB)), cx);
                div().p_3().child(m).into_any_element()
            }
        };
        let mut root = v_flex().debug_selector(|| "squad-pane".into());
        root = root.flex_1().min_h(px(0.)).gap_2().child(hdr);
        if !self.squad.rows().is_empty() {
            let kids = [self.render_squad_overview(cx), self.render_best_xi_card(cx)];
            root = root.children(kids);
        }
        let act = (!picked || self.bulk_running).then(|| self.render_squad_actions(cx));
        let live = (!picked).then(|| {
            let spec = "Team Sheet:game_team_sheet:1|Register Squad:game_squad_register:0|Squad Numbers:game_squad_numbers_set:0|Captains:game_captains_manage:1|Squad Planner:game_squad_planner_read:1|Dynamics:game_squad_dynamics_read:1";
            let btns = spec.split('|').enumerate().map(|(i, it)| {
                let mut p = it.split(':');
                let (lbl, act, now) = (p.next().unwrap(), p.next().unwrap(), p.next() == Some("1"));
                let cb = on_w!(cx, move |t, w, cx| {
                    t.show_settings = false;
                    t.set_view(View::Manage, cx);
                    t.select_manage_action(act, None, true, w, cx);
                    if now {
                        t.run_manage_action(act, serde_json::json!({}), false, cx);
                    }
                });
                b(("squad-live-shortcut", i), self.tr(lbl), CG, cb)
            });
            let bar = hrow(false).debug_selector(|| "squad-live-actions".into());
            bar.child(ui::muted_xs(self.tr("Live management:"), cx))
                .children(btns)
        });
        let root = root.children(act).children(live);
        root.child(body).into_any_element()
    }
    pub(crate) fn render_squad_overview(&mut self, cx: &Context<Self>) -> AnyElement {
        let info = self.selected_entry().and_then(|e| e.info.as_ref());
        let date = info.and_then(|i| i.game_date).map(|d| d.to_string());
        let ov = self.squad.overview(date.as_deref()).clone();
        let lang = self.display_preferences.language;
        let (gk, df, md, fw, uk_n) = (ov.gk, ov.def, ov.mid, ov.fwd, ov.unknown_position);
        let uk = if uk_n > 0 {
            match lang {
                Language::English => format!(" · Unknown {uk_n}"),
                Language::Portuguese => format!(" · Desconhecida {uk_n}"),
            }
        } else {
            String::new()
        };
        let lines = format!("GK {gk} · DEF {df} · MID {md} · FWD {fw}{uk}");
        let ent = self.selected_entry();
        let picked = ent.and_then(|e| self.squad.chosen_for(&e.path)).is_some();
        let ll = self.tr(yn(
            ov.first_team > 0,
            "First-team lines",
            "All-player lines",
        ));
        let (ft, yr) = (ov.first_team, ov.youth_and_reserves);
        let sq_s = match lang {
            Language::English => format!("{ft} first team · {yr} other slots"),
            Language::Portuguese => format!("{ft} equipa principal · {yr} outros escalões"),
        };
        let ca_s = format!("{} / {}", fmt_opt(ov.avg_ca, 0), fmt_opt(ov.avg_pa, 0));
        let age = fmt_opt(ov.avg_age, 1);
        let (wa, dg) = (cx.theme().warning_active, cx.theme().danger);
        let ch = |ic, l, v, a| chip(ic, l, v, a, cx);
        let opt = |ic, l, n: usize, a| (n > 0).then(|| ch(ic, l, n.to_string(), a));
        let inj = yn(picked, 0, self.squad_injured_count);
        let lo = yn(picked, 0, self.squad_loaned_out_count);
        let c1 = opt(
            Gl::Clock,
            self.tr("Expiring ≤6m"),
            ov.expiring_soon,
            Some(wa),
        );
        let c2 = opt(Gl::Globe, self.tr("Loaned in"), ov.loaned_in, None);
        let c3 = opt(Gl::HeartPulse, self.tr("Injured"), inj, Some(dg));
        let c3 = c3.map(|d| d.debug_selector(|| "squad-injured-badge".into()));
        let c4 = opt(Gl::Globe, self.tr("Loaned out"), lo, None);
        let c4 = c4.map(|d| d.debug_selector(|| "squad-loaned-out-badge".into()));
        let c5 = opt(
            Gl::Info,
            self.tr("Suspension records"),
            ov.suspended,
            Some(wa),
        );
        let base = [
            ch(Gl::Squad, self.tr("Squad"), sq_s, None),
            ch(Gl::Players, ll, lines, None),
            ch(Gl::CalendarClock, self.tr("Avg age"), age, None),
            ch(Gl::Activity, self.tr("Avg CA/PA"), ca_s, None),
        ];
        let r = h_flex().gap_2().flex_wrap().children(base);
        let r = r.debug_selector(|| "squad-overview-card".into());
        let r = r.children([c1, c2, c3, c4, c5].into_iter().flatten());
        r.into_any_element()
    }
    pub(crate) fn render_best_xi_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (open, form) = (self.best_xi_open, self.best_xi_formation);
        let ft = self.best_xi_first_team_only;
        let lbl = self.tr(yn(open, "Best XI & Roles · Hide", "Best XI & Roles"));
        let ic = yn(open, Gl::ChevronDown, Gl::Trophy);
        let cb = on!(cx, |t, cx| {
            t.best_xi_open = !t.best_xi_open;
            if t.best_xi_open && t.best_xi.is_none() {
                t.recompute_best_xi(cx);
            } else {
                cx.notify();
            }
        });
        let tog = ib("squad-best-xi-toggle", ic, lbl, Btn::toggle(open), cb);
        let lang = self.display_preferences.language;
        let sum = self.best_xi.as_ref().map(|r| {
            let (f, avg, n) = (r.formation, r.average_rating, r.considered_players);
            let s = match lang {
                Language::English => format!("{f} · Avg suitability {avg:.1}/100 · {n} candidates"),
                Language::Portuguese => {
                    format!("{f} · Adequação média {avg:.1}/100 · {n} candidatos")
                }
            };
            ui::muted_xs(s, cx)
        });
        let hdr = hrow(true).justify_between();
        let hdr = hdr.child(tg("squad-best-xi-toggle", tog)).children(sum);
        if !open {
            return hdr.into_any_element();
        }
        let forms = tactical_ai::FORMATIONS.iter().enumerate().map(|(i, sp)| {
            let name = sp.name;
            let cb = on!(cx, move |t, cx| {
                t.best_xi_formation = name;
                t.recompute_best_xi(cx);
            });
            let st = Btn::toggle(form == name);
            let btn = b(("best-xi-formation", i), name, st, cb);
            let sel = move || format!("best-xi-formation-{name}");
            div().debug_selector(sel).child(btn)
        });
        let f_row = hrow(false).children(forms);
        let sl = self.tr(yn(ft, "First team only · On", "First team only · Off"));
        let sc_cb = on!(cx, |t, cx| {
            t.best_xi_first_team_only = !t.best_xi_first_team_only;
            t.recompute_best_xi(cx);
        });
        let scope = b("best-xi-first-team-toggle", sl, G, sc_cb);
        let ap_cb = on_w!(cx, move |t, w, cx| {
            let pf = serde_json::json!({ "formation": form });
            t.show_settings = false;
            t.set_view(View::Manage, cx);
            t.select_manage_action("game_tactics_set", Some(&pf), true, w, cx);
        });
        let al = self.tr("Apply Lineup in Live Game");
        let ap = ib("best-xi-apply-live", Gl::Sparkles, al, O, ap_cb);
        let right = hrow(true).child(scope).child(tg("best-xi-apply-live", ap));
        let ctrls = hrow(true).justify_between().children([f_row, right]);
        let panel = ui::card_lg(cx).children([hdr, ctrls]);
        let panel = panel.debug_selector(|| "squad-best-xi-panel".into());
        let Some(r) = self.best_xi.clone() else {
            return panel.into_any_element();
        };
        if r.starters.is_empty() {
            let m = self.tr("No eligible players found for this squad scope.");
            return panel.child(ui::muted_xs(m, cx)).into_any_element();
        }
        let t = cx.theme();
        // All five lines (GK through ATK) must be visible at once: the old 240 px cap
        // pushed the goalkeeper row below the fold.
        let mut pitch = ui::card(cx).id("best-xi-pitch-scroll");
        pitch = pitch.gap_1p5().p_2().bg(t.background);
        for (ri, lbl) in [(4u8, "ATK"), (3, "AM"), (2, "MID"), (1, "DEF"), (0, "GK")] {
            let f = |s: &&tactical_ai::AssignedSlot| s.slot.pitch_row == ri;
            let mut slots: Vec<_> = r.starters.iter().filter(f).collect();
            if !slots.is_empty() {
                slots.sort_by_key(|s| s.slot.pitch_col);
                let cards = slots.into_iter().map(|s| {
                    let lo = yn(s.score >= 60.0, t.primary, t.muted_foreground);
                    let sc = yn(s.score >= 75.0, t.success, lo);
                    let role = format!("{} · {}", s.slot.label, s.role_code);
                    let a = ui::bold_xs(role).text_color(t.muted_foreground);
                    let bv = ui::bold_xs(format!("{:.0}/100", s.score)).text_color(sc);
                    let top = h_flex().gap_1().justify_between().items_center();
                    let c = v_flex().min_w(px(126.)).px_2().py_1().rounded_sm();
                    let c = c.border_1().border_color(t.border).bg(t.secondary);
                    let nm = ui::ellipsis(ui::medium_xs(s.player_name.clone()));
                    c.children([top.children([a, bv]), nm])
                });
                let l_el = ui::bold_xs(lbl).w(px(34.)).flex_shrink_0();
                let l_el = l_el.text_color(t.muted_foreground);
                pitch = pitch.child(hrow(true).child(l_el).children(cards));
            }
        }
        let bench = (!r.bench.is_empty()).then(|| {
            let subs = r.bench.iter().map(|s| {
                let (nm, rc, sc) = (&s.player_name, s.best_role_code, s.best_score);
                ui::pill(format!("{nm} ({rc} {sc:.0})"), cx)
            });
            let bl = ui::bold_xs(self.tr("Bench:")).text_color(t.muted_foreground);
            hrow(false).child(bl).children(subs)
        });
        panel.child(pitch).children(bench).into_any_element()
    }
    pub(crate) fn render_squad_actions(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.squad.rows();
        if rows.is_empty() {
            return div().into_any_element();
        }
        let ft = rows.iter().filter(|r| squad_view::first_team(r)).count();
        let players = yn(self.bulk_first_team_only, ft, rows.len());
        let info = self.selected_entry().and_then(|e| e.info.as_ref());
        let borrowed = info.is_some_and(|i| !i.known_build);
        let dis = self.bulk_running || players == 0;
        let raw_ps = fm_core::patch::builtin_presets();
        let ps = raw_ps.into_iter().enumerate().map(|(i, p)| {
            let (dn, cn) = (p.name.clone(), p.name.clone());
            let cb = on!(cx, move |t, cx| t.ask_bulk_preset(cn.clone(), cx));
            let btn = ib(("squad-preset", i), Gl::Shield, p.name, O, cb).disabled(dis);
            let sel = move || format!("squad-preset-{dn}");
            div().debug_selector(sel).child(btn)
        });
        let cl = self.tr(yn(
            self.custom_bulk_open,
            "Custom edit · Hide",
            "Custom edit…",
        ));
        let c_cb = on!(cx, |t, cx| {
            t.custom_bulk_open = !t.custom_bulk_open;
            cx.notify();
        });
        let c_btn = ib("toggle-custom-bulk", Gl::SlidersHorizontal, cl, G, c_cb);
        let c_el = tg("squad-custom-bulk-toggle", c_btn.disabled(dis));
        let presets = h_flex().gap_2().flex_wrap().children(ps).child(c_el);
        let ic = ui::small_icon(Gl::SlidersHorizontal, cx.theme().primary);
        let ttl = h_flex().gap_1p5().items_center().child(ic);
        let ttl = ttl.child(ui::title_sm(self.tr("Squad actions")));
        let lang = self.display_preferences.language;
        let sc = squad_view::scope_line_in(self.bulk_first_team_only, players, rows.len(), lang);
        let sc = ui::muted_xs(sc, cx).debug_selector(|| "squad-actions-scope".into());
        let bft = self.bulk_first_team_only;
        let fl = self.tr(yn(bft, "First team only · On", "First team only · Off"));
        let f_cb = on!(cx, |t, cx| {
            (t.bulk_first_team_only, t.bulk_pending) = (!t.bulk_first_team_only, None);
            cx.notify();
        });
        let f_btn = b("toggle-bulk-first-team", fl, O, f_cb).disabled(self.bulk_running);
        let note = ui::muted_xs(self.tr("writes a new save copy"), cx);
        let right = hrow(true).children([tg("squad-first-team", f_btn), note]);
        let left = v_flex().gap_0p5().children([ttl, sc]);
        let hdr = hrow(true).justify_between().children([left, right]);
        let card = ui::border_card(cx).w_full().children([hdr, presets]);
        let card = card.debug_selector(|| "squad-actions".into());
        let has_s = !self.custom_presets.presets.is_empty();
        let saved = has_s.then(|| self.render_saved_custom_presets(players, cx));
        let cb_o = self.custom_bulk_open;
        let cbulk = cb_o.then(|| self.render_custom_bulk_panel(players, cx));
        let bp = self.bulk_pending.as_deref();
        let conf = bp.map(|n| self.bulk_confirm(n, players, borrowed, cx));
        let rm = self
            .tr("Restoring the fields through the journal…")
            .to_owned();
        let pl = squad_view::phase_line_in(self.bulk_phase, lang);
        let pm = yn(self.bulk_outcome.is_some(), rm, pl);
        let br = self.bulk_running;
        let ph = br.then(|| ui::muted_xs(pm, cx).debug_selector(|| "squad-bulk-phase".into()));
        let bo = self.bulk_outcome.as_ref();
        let out = bo.map(|o| self.render_bulk_outcome(o, cx));
        let card = card.children(saved).children(cbulk).children(conf);
        card.children(ph).children(out).into_any_element()
    }
    fn render_saved_custom_presets(&self, players: usize, cx: &mut Context<Self>) -> Div {
        let (bd, dis) = (cx.theme().border, self.bulk_running || players == 0);
        let ps = &self.custom_presets.presets;
        let items = ps.iter().enumerate().map(|(i, p)| {
            let (an, dn) = (p.name.clone(), p.name.clone());
            let a_cb = on!(cx, move |t, cx| t.stage_saved_custom_preset(&an, cx));
            let d_cb = on!(cx, move |t, cx| t.delete_custom_preset(&dn, cx));
            let lbl = format!("{} ({})", p.name, p.fields.len());
            let ab = b(("saved-cpreset-apply", i), lbl, G, a_cb).disabled(dis);
            let db = b(("saved-cpreset-del", i), "×", G, d_cb).disabled(self.bulk_running);
            let a_el = div().debug_selector(move || format!("saved-custom-preset-apply-{i}"));
            let d_el = div().debug_selector(move || format!("saved-custom-preset-delete-{i}"));
            let box_el = h_flex().items_center().rounded_md().border_1();
            let box_el = box_el.border_color(bd);
            box_el.children([a_el.child(ab), d_el.child(db)])
        });
        let lbl = ui::muted_xs(format!("{}:", self.tr("Custom Presets")), cx);
        let row = hrow(true).debug_selector(|| "squad-saved-custom-presets".into());
        row.child(lbl).children(items)
    }
    fn render_custom_bulk_panel(&mut self, players: usize, cx: &mut Context<Self>) -> AnyElement {
        let cats = "All:|Core:core|Technical:technical|Mental:mental|Physical:physical|Goalkeeping:goalkeeping|Set Pieces:set pieces|Hidden:hidden";
        let all = crate::custom_presets::all_writable_fields();
        let raw_q = self.custom_field_filter.read(cx).value();
        let q = raw_q.trim().to_ascii_lowercase();
        let lang = self.display_preferences.language;
        let c_btns = cats.split('|').enumerate().map(|(i, it)| {
            let (lbl, qry) = it.split_once(':').unwrap();
            let cb = on_w!(cx, move |t, w, cx| {
                let s = qry.to_owned();
                t.custom_field_filter
                    .update(cx, |i, c| i.set_value(s, w, c));
                cx.notify();
            });
            b(("cbulk-cat", i), self.tr(lbl), Btn::tab(q == qry), cb)
        });
        let fi = Input::new(&self.custom_field_filter);
        let f_in = div().w(px(200.)).child(fi);
        let cat_row = hrow(false).children(c_btns).child(f_in);
        let (mut f_row, mut shown) = (h_flex().gap_1().flex_wrap(), 0usize);
        let core = "Ability|Match readiness|Club & contract|Reputation|Feet";
        for (i, sp) in all.iter().enumerate() {
            let has_q = |s: &&str| s.to_ascii_lowercase().contains(&q);
            let ok = match q.as_str() {
                "" => true,
                "core" => core.split('|').any(|g| g == sp.group),
                _ => [sp.label, sp.key, sp.group].iter().any(has_q),
            };
            if ok {
                shown += 1;
                let key = sp.key;
                let cb = on!(cx, move |t, cx| {
                    t.custom_bulk_field = key;
                    cx.notify();
                });
                let st = Btn::ctoggle(self.custom_bulk_field == key);
                f_row = f_row.child(b(("cbulk-field", i), i18n::tr(lang, sp.label), st, cb));
            }
        }
        let no_f = (shown == 0)
            .then(|| ui::muted_xs(self.tr("No writable fields match this filter."), cx));
        f_row = f_row.children(no_f);
        let sel = all.iter().find(|f| f.key == self.custom_bulk_field);
        let def = || self.custom_bulk_field.to_owned();
        let sel_lbl = sel.map_or_else(def, |f| {
            format!("{} ({})", i18n::tr(lang, f.label), i18n::tr(lang, f.group))
        });
        use fm_core::patch::PresetOp as Op;
        use std::mem::discriminant as disc;
        let ops = [
            ("cbulk-op-set", "Set =", Op::Set(0)),
            ("cbulk-op-atleast", "At least >=", Op::AtLeast(0)),
            ("cbulk-op-add", "Add +/-", Op::Add(1)),
        ];
        let op_btns = ops.into_iter().map(|(id, lbl, op)| {
            let on = disc(&self.custom_bulk_op) == disc(&op);
            let cb = on!(cx, move |t, cx| {
                t.custom_bulk_op = op;
                cx.notify();
            });
            b(id, self.tr(lbl), Btn::toggle(on), cb)
        });
        let val_in = div().w(px(140.)).child(Input::new(&self.custom_bulk_value));
        let st_cb = on!(cx, |t, cx| t.stage_custom_bulk_preset(cx));
        let dis = self.bulk_running || players == 0;
        let stage = b("cbulk-stage", self.tr("Apply single"), P, st_cb).disabled(dis);
        let add_cb = on!(cx, |t, cx| t.add_custom_preset_draft_field(cx));
        let add = b(
            "cbulk-add-draft",
            self.tr("+ Add to multi-field"),
            O,
            add_cb,
        );
        let add_el = tg("cbulk-add-draft", add.disabled(self.bulk_running));
        let op_row = hrow(true).children(op_btns).child(val_in);
        let op_row = op_row.child(stage).child(add_el);
        let cs = match lang {
            Language::English => format!("Showing {shown}/{} · Selected: {sel_lbl}", all.len()),
            Language::Portuguese => {
                format!("A mostrar {shown}/{} · Selecionado: {sel_lbl}", all.len())
            }
        };
        let cnt = ui::muted_xs(cs, cx);
        let top = hrow(true).justify_between().children([cat_row, cnt]);
        let scroll = ui::scroll_box("cbulk-fields-scroll", 116., f_row);
        let mut panel = v_flex().debug_selector(|| "squad-custom-bulk-panel".into());
        panel = panel.gap_2().p_2().rounded_md().bg(cx.theme().group_box);
        panel = panel.child(top).child(scroll).child(op_row);
        if !self.custom_preset_draft.is_empty() {
            let bg = cx.theme().secondary;
            let chips = self.custom_preset_draft.iter().enumerate().map(|(i, it)| {
                use crate::custom_presets::CustomOp as COp;
                let op_s = match it.op {
                    COp::Set(v) => format!("= {v}"),
                    COp::AtLeast(v) => format!(">= {v}"),
                    COp::Add(v) if v >= 0 => format!("+{v}"),
                    COp::Add(v) => format!("{v}"),
                };
                let cb = on!(cx, move |t, cx| {
                    if i < t.custom_preset_draft.len() {
                        t.custom_preset_draft.remove(i);
                        cx.notify();
                    }
                });
                let c = h_flex().items_center().gap_1().px_1p5().py_0p5();
                let c = c.rounded_sm().bg(bg).text_xs();
                let l = format!("{} {op_s}", i18n::tr(lang, &labels::label(&it.field)));
                c.child(l).child(b(("cbulk-draft-rm", i), "×", CG, cb))
            });
            let d_cb = on!(cx, |t, cx| {
                let draft = crate::custom_presets::SavedPreset {
                    name: "Custom multi-field".into(),
                    fields: t.custom_preset_draft.clone(),
                };
                match draft.to_core_preset() {
                    Ok(p) => {
                        let nm = Some(p.name.clone());
                        (t.bulk_pending, t.custom_bulk_preset, t.bulk_outcome) =
                            (nm, Some(p), None);
                    }
                    Err(e) => t.bulk_outcome = Some(Err(e)),
                }
                cx.notify();
            });
            let d_btn = b("cbulk-stage-draft", self.tr("Stage draft"), O, d_cb).disabled(dis);
            let dr = hrow(false).child(ui::muted_xs(self.tr("Multi-field draft:"), cx));
            panel = panel.child(dr.children(chips).child(d_btn));
        }
        let ni = Input::new(&self.custom_preset_name);
        let n_in = div().w(px(220.)).max_w_full().child(ni);
        let sv_cb = on!(cx, |t, cx| t.save_custom_preset(cx));
        let sb = b("cbulk-save-preset", self.tr("Save Preset"), O, sv_cb);
        let sv = tg("cbulk-save-preset", sb);
        let no_p = self.custom_presets.presets.is_empty();
        let emp = no_p.then(|| ui::muted_xs(self.tr("No saved custom presets yet."), cx));
        let pe = self.custom_presets_error.as_deref();
        let err = pe.map(|s| ui::danger_xs(s.to_owned(), cx));
        let sr = hrow(true).children([n_in, sv]).children(emp);
        panel.child(sr).children(err).into_any_element()
    }
    fn bulk_confirm(&self, nm: &str, pl: usize, br: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.custom_bulk_preset.as_ref().filter(|p| p.name == nm);
        let bi = fm_core::patch::builtin_presets();
        let p = p.cloned().or_else(|| bi.into_iter().find(|p| p.name == nm));
        let mut fs = Vec::new();
        if let Some(p) = p {
            fs.extend(p.fields.iter().map(|f| labels::label(&f.field.name())));
        }
        let lang = self.display_preferences.language;
        let who = squad_view::players_text_in(pl, self.bulk_first_team_only, lang);
        let fields = fs.join(", ");
        let msg = match lang {
            Language::English => format!(
                "Apply {nm} to {who}? It changes {fields}. Every change is verified and journaled."
            ),
            Language::Portuguese => format!(
                "Aplicar {nm} a {who}? Altera {fields}. Todas as alterações são verificadas e registadas."
            ),
        };
        let wm = self
            .tr("This build has no registered layout. Confirm you have a backup before writing.");
        let warn = br.then(|| super::shell::warning_notice("squad-bulk-borrowed-warning", wm, cx));
        let ack = (br && !self.bulk_confirm_borrowed).then(|| {
            let cb = on!(cx, |t, cx| {
                t.bulk_confirm_borrowed = true;
                cx.notify();
            });
            let (s, id) = ("squad-bulk-borrowed-confirm", "confirm-bulk-borrowed");
            ui::tbtn(s, id, self.tr("I understand"), O, cb)
        });
        let dis = self.bulk_running || (br && !self.bulk_confirm_borrowed);
        let ap_cb = on!(cx, |t, cx| t.start_bulk_apply(cx));
        let ap = b("apply-squad-preset", self.tr("Apply"), P, ap_cb).disabled(dis);
        let ap = tg("squad-bulk-apply", ap);
        let c_cb = on!(cx, |t, cx| {
            t.bulk_pending = None;
            cx.notify();
        });
        let can = b("cancel-squad-preset", self.tr("Cancel"), G, c_cb).disabled(self.bulk_running);
        let btns = h_flex().gap_2().children(ack).child(ap).child(can);
        let el = v_flex().debug_selector(|| "squad-bulk-confirm".into());
        let el = el.gap_2().p_3().rounded_md().bg(cx.theme().group_box);
        let el = el.child(ui::text_xs(msg)).children(warn).child(btns);
        el.into_any_element()
    }
    fn render_bulk_outcome(&self, out: &Outcome, cx: &mut Context<Self>) -> AnyElement {
        let rep = match out {
            Ok(rep) => rep,
            Err(err) => return ui::danger_xs(err.clone(), cx).into_any_element(),
        };
        let lang = self.display_preferences.language;
        let (path, out_d) = (rep.output.clone(), rep.output.display());
        let (e, pl, ms) = (rep.edits, rep.players, rep.ms);
        let (m1, m2) = match lang {
            Language::English => (
                format!("Wrote {e} field(s) for {pl} player(s) to {out_d} in {ms:.0} ms"),
                format!("Restored {e} field(s) into {out_d}"),
            ),
            Language::Portuguese => (
                format!("Gravado(s) {e} campo(s) de {pl} jogador(es) em {out_d} em {ms:.0} ms"),
                format!("Restaurado(s) {e} campo(s) em {out_d}"),
            ),
        };
        let msg = yn(rep.journal.is_some(), m1, m2);
        let run = self.bulk_running;
        let undo = rep.journal.is_some().then(|| {
            let cb = on!(cx, |t, cx| t.start_bulk_undo(cx));
            let btn = b("undo-squad-preset", self.tr("Undo this bulk edit"), O, cb);
            tg("squad-bulk-undo", btn.disabled(run))
        });
        let l_cb = on_w!(cx, move |t, w, cx| t.open_load_path_in_game(&path, w, cx));
        let lbl = self.tr("Load edited copy in Live Game");
        let l_btn = ib("load-bulk-copy-live", Gl::Sparkles, lbl, O, l_cb);
        let load = tg("squad-bulk-load-live", l_btn.disabled(run));
        let j = rep.journal.as_ref();
        let j_el = j.map(|p| {
            let s = match lang {
                Language::English => format!("Journal: {}", p.display()),
                Language::Portuguese => format!("Registo: {}", p.display()),
            };
            ui::muted_xs(s, cx)
        });
        let btns = h_flex().gap_2().flex_wrap().children(undo).child(load);
        let ok = ui::text_xs(msg).text_color(cx.theme().success);
        let el = v_flex().gap_1().child(ok).children(j_el).child(btns);
        el.into_any_element()
    }
    pub(crate) fn render_squad_rows(
        &mut self,
        w: &mut Window,
        c: &mut Context<Self>,
    ) -> AnyElement {
        let rows: Vec<_> = self.squad.rows().to_vec();
        if rows.is_empty() {
            let m = ui::muted_sm(
                self.tr("The club this save names holds no players in it."),
                c,
            );
            return div().p_3().child(m).into_any_element();
        }
        let opened = self.squad.opened().map(|r| r.uid);
        let wid = px(self.table_room(w, c));
        let n_hi = yn(wid < px(720.), 5, squad_view::HEADERS.len());
        let ncols = yn(wid < px(420.), 2, yn(wid < px(540.), 3, n_hi));
        let ws: [f32; 7] = [230., 52., 90., 52., 52., 120., 96.];
        let sort = self.squad.sort();
        let t = c.theme();
        let (bd, fg, mf, mu) = (t.border, t.foreground, t.muted_foreground, t.muted);
        let (la, lh, pr) = (t.list_active, t.list_hover, t.primary);
        let lang = self.display_preferences.language;
        let h_cells = (0..ncols).map(|col| {
            let cb = on!(c, move |t, cx| {
                t.squad.sort_by(col);
                cx.notify();
            });
            let d = ui::ellipsis(div().w(px(ws[col])).flex_shrink_0()).id(("squad-sort", col));
            let d = d.debug_selector(move || format!("squad-sort-{col}"));
            let d = d.text_xs().cursor_pointer().text_color(mf);
            let d = d.hover(move |s| s.text_color(fg));
            let d = d.when(col == 0, |l| l.pl(px(34.))).on_click(cb);
            d.child(sort.heading(col, i18n::tr(lang, squad_view::HEADERS[col])))
        });
        let hdr = h_flex().gap_2().px_3().py_2().border_b_1();
        let hdr = hdr.border_color(bd).children(h_cells);
        let mut list = v_flex().id("squad-list").flex_1().min_h(px(0.)).gap_1();
        list = list.p_1().overflow_y_scroll();
        list = list.track_scroll(&self.squad.list_scroll);
        list = list.debug_selector(|| "squad-list".into());
        let (order, prefs) = (self.squad.order(), &self.display_preferences);
        let (shown, tb) = (order.len().min(squad_view::CAP), gpui::transparent_black());
        for idx in order.into_iter().take(shown) {
            let row = &rows[idx];
            let sel = opened == Some(row.uid);
            let cells = (0..ncols).map(|col| {
                if col == 0 {
                    // The squad row is read from the save itself. Do not fetch a
                    // person ID from an older catalog snapshot via its internal UID.
                    let pid = serde_json::from_str::<serde_json::Value>(&row.json)
                        .ok()
                        .and_then(|v| v["unique_id"].as_i64());
                    let face = pid.and_then(|u| self.graphics.face(u));
                    let pic = crate::graphics::picture(face, &row.name, 26., mu, mf);
                    let n = ui::ellipsis(div().min_w(px(0.)).flex_1()).text_sm();
                    let n = n.when(sel, |d| d.font_weight(FW::SEMIBOLD));
                    let el = h2().w(px(ws[0])).flex_shrink_0().child(pic);
                    el.child(n.child(row.name.clone())).into_any_element()
                } else {
                    let raw = &row.cells[col];
                    let txt = match col {
                        squad_view::VALUE => raw
                            .parse()
                            .map_or_else(|_| i18n::tr(lang, raw).to_owned(), |x| prefs.money(x)),
                        squad_view::TEAM => squad_view::team_label_in(raw, lang),
                        _ => raw.clone(),
                    };
                    let el = ui::ellipsis(div().w(px(ws[col])).flex_shrink_0());
                    el.text_sm().child(txt).into_any_element()
                }
            });
            let r = div().id(("squad-row", idx)).cursor_pointer().rounded_sm();
            let r = r.debug_selector(move || format!("squad-row-{idx}"));
            let r = r.px_2().py_1p5().border_l_2().border_color(tb);
            let r = r.hover(move |s| s.bg(lh));
            let r = r.when(sel, |d| d.bg(la).border_color(pr));
            let cb = on!(c, move |t, cx| {
                t.squad.open(idx);
                cx.notify();
            });
            list = list.child(r.child(h2().children(cells)).on_click(cb));
        }
        let m = match lang {
            Language::English => {
                format!("the list holds the first {shown} of {} players", rows.len())
            }
            Language::Portuguese => {
                format!(
                    "a lista mostra os primeiros {shown} de {} jogadores",
                    rows.len()
                )
            }
        };
        let more = (rows.len() > shown).then(|| div().p_2().child(ui::muted_xs(m, c)));
        list = list.children(more);
        let profile = self.render_squad_opened_profile(c);
        let top = v_flex().flex_1().min_h(px(160.)).child(hdr).child(list);
        let el = v_flex().flex_1().min_h(px(0.)).gap_2();
        el.child(top).child(profile).into_any_element()
    }
    fn render_squad_opened_profile(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.squad.opened() else {
            let m = ui::muted_sm(
                self.tr("Select a player above to inspect their full profile."),
                cx,
            );
            return div().p_3().child(m).into_any_element();
        };
        let (uid, pname, json) = (row.uid as u32, row.name.clone(), row.json.clone());
        let editing = self.player_edit.as_ref().is_some_and(|e| e.uid == uid);
        let (en, ej) = (pname.clone(), json.clone());
        let e_lbl = self.tr(yn(editing, "Stop editing", "Edit stats"));
        let e_cb = on!(cx, move |t, cx| {
            if t.player_edit.as_ref().is_some_and(|e| e.uid == uid) {
                (t.player_edit, t.edit_error) = (None, None);
                cx.notify();
            } else {
                t.start_squad_player_edit(uid, en.clone(), &ej, cx);
            }
        });
        let e_btn = ib("squad-player-edit-toggle", Gl::FileText, e_lbl, CO, e_cb);
        let e_el = tg("squad-player-edit-toggle", e_btn);
        let mut acts = h_flex().gap_1().flex_wrap().child(e_el);
        let live = "Talk:game_player_talk|Transfer Status:game_transfer_status|Move Squad:game_squad_move_player|Training:game_individual_training_set|Actions:game_player_action";
        for (i, it) in live.split('|').enumerate() {
            let (lbl, act) = it.split_once(':').unwrap();
            let n = pname.clone();
            let cb = on_w!(cx, move |t, w, cx| t
                .open_player_live_action(act, &n, w, cx));
            acts = acts.child(b(("squad-player-live", i), self.tr(lbl), CG, cb));
        }
        let ttl = ui::title_sm(format!(
            "{pname} · {}",
            self.tr("every field the save holds")
        ));
        let hdr = hrow(true).justify_between().children([ttl, acts]);
        let mut blk = v_flex().id("squad-profile").flex_1().min_h(px(0.)).gap_1();
        blk = blk.debug_selector(|| "squad-profile".into()).p_2();
        blk = blk.overflow_y_scroll().child(hdr);
        let e = self.edit_error.as_deref();
        let err = e.map(|s| ui::danger_xs(s.to_owned(), cx));
        let lang = self.display_preferences.language;
        let body = if editing {
            self.render_player_edit(cx)
        } else {
            super::player_profile_sections::all_fields_table(&json, lang, cx)
        };
        blk.children(err).child(body).into_any_element()
    }
}
