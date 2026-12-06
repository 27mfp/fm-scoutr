//! Declarative renderer for interactive domain boards inside the Manage workspace.

use super::super::*;
use super::ui;
use crate::manage_boards::{AnalyticsRadarCard, DomainBoards, PitchNode, StandingTable};
use crate::manage_view::ManageTab;
use serde::Serialize;
use serde_json::{Value, json};

/// Bitflags: 1 = run, 2 = primary, 4 = ghost.
struct B(String, &'static str, Value, u8);
struct Row(String, String, Option<String>, Vec<B>);
type CurCard = (&'static str, String, Vec<B>, Vec<AnyElement>);
struct Boards<'a, 'b>(
    &'a FmScoutr,
    &'a mut Context<'b, FmScoutr>,
    Vec<AnyElement>,
    CurCard,
);

fn yn<T>(c: bool, a: T, b: T) -> T {
    if c { a } else { b }
}
fn kv(k: &str, v: impl Serialize) -> Value {
    json!({ k: v })
}
fn mk(l: impl Into<String>, a: &'static str, v: Value, f: u8) -> B {
    B(l.into(), a, v, f)
}
fn row(t: impl Into<String>, s: impl Into<String>) -> Row {
    Row(t.into(), s.into(), None, Vec::new())
}
fn r_g(t: &str, s: impl Into<String>, l: &str, a: &'static str) -> Row {
    row(t, s).act(l, a, "player", t, 4)
}
impl Row {
    fn act(mut self, l: &str, a: &'static str, k: &str, v: impl Serialize, f: u8) -> Self {
        self.3.push(mk(l, a, kv(k, v), f));
        self
    }
    fn badge(mut self, b: impl Into<String>) -> Self {
        self.2 = Some(b.into());
        self
    }
}
fn jn(parts: &[&Option<String>]) -> String {
    let it = parts.iter().filter_map(|p| p.as_deref());
    it.filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}
fn od(s: &Option<String>) -> &str {
    s.as_deref().unwrap_or("")
}
fn opt_t(prefix: &str, suffix: Option<&str>) -> String {
    suffix.map_or_else(|| prefix.into(), |s| format!("{prefix} · {s}"))
}
fn cap<T>(s: &[T], n: usize) -> &[T] {
    &s[..s.len().min(n)]
}
fn csv<T>(s: &[T], n: usize, f: impl Fn(&T) -> String) -> String {
    cap(s, n).iter().map(f).collect::<Vec<_>>().join(", ")
}

impl<'a, 'b> Boards<'a, 'b> {
    fn rbtns(&mut self, tag: &'static str, base: usize, bs: Vec<B>) -> Vec<AnyElement> {
        bs.into_iter()
            .enumerate()
            .map(|(i, b)| {
                let (id, p, g) = ((tag, base + i), b.3 & 2 != 0, b.3 & 4 != 0);
                if b.3 & 1 != 0 {
                    self.0.manage_run_btn(id, b.0, b.1, b.2, p, self.1)
                } else {
                    self.0.manage_select_btn(id, b.0, b.1, b.2, p, g, self.1)
                }
            })
            .collect()
    }
    fn flush(&mut self) {
        if self.3.0.is_empty() {
            return;
        }
        let (sel, title, hdrs, body) = std::mem::take(&mut self.3);
        let btns = self.rbtns("bd-hdr", self.2.len() * 32, hdrs);
        let right = (!btns.is_empty()).then(|| {
            let r = h_flex().gap_1().flex_wrap().children(btns);
            r.into_any_element()
        });
        let el = ui::card(self.1).debug_selector(move || sel.into());
        let el = el.child(ui::section_header(title, right));
        self.2.push(el.children(body).into_any_element());
    }
    fn card(&mut self, sel: &'static str, title: impl Into<String>, rfr: &'static str) {
        self.flush();
        let h = (!rfr.is_empty()).then(|| mk("Refresh", rfr, json!({}), 1));
        self.3 = (sel, title.into(), h.into_iter().collect(), vec![]);
    }
    fn hdr(&mut self, b: B) {
        self.3.2.push(b);
    }
    fn hdrs(&mut self, pairs: &[(&str, &'static str)]) {
        let it = pairs.iter().map(|&(l, a)| mk(l, a, json!({}), 1));
        self.3.2.extend(it);
    }
    fn push(&mut self, el: impl IntoElement) {
        self.3.3.push(el.into_any_element());
    }
    fn metrics(&mut self, pairs: &[(&'static str, &Option<String>)]) {
        let cx = &*self.1;
        let items: Vec<_> = pairs
            .iter()
            .filter_map(|&(k, v)| v.as_ref().map(|x| ui::metric_chip(k, x.clone(), cx)))
            .collect();
        if !items.is_empty() {
            self.push(h_flex().gap_2().flex_wrap().children(items));
        }
    }
    fn actions(&mut self, label: &'static str, btns: Vec<B>) {
        if !btns.is_empty() {
            let base = (self.2.len() * 64 + self.3.3.len()) * 128;
            let els = self.rbtns("bd-act", base, btns);
            let lbl = (!label.is_empty()).then(|| ui::muted_xs(label, self.1));
            let r = h_flex().gap_1().items_center().flex_wrap();
            self.push(r.children(lbl).children(els));
        }
    }
    fn acts(&mut self, l: &'static str, a: &'static str, k: &str, xs: &[String]) {
        self.actions(l, xs.iter().map(|s| mk(s, a, kv(k, s), 0)).collect());
    }
    fn tabs(&mut self, l: &'static str, a: &'static str, k: &str, xs: &[String], c: Option<&str>) {
        let f = |s: &String| mk(s, a, kv(k, s), 1 | yn(c == Some(s.as_str()), 2, 0));
        self.actions(l, xs.iter().map(f).collect());
    }
    fn mrows<T>(&mut self, id: &'static str, h: f32, list: &[T], f: impl Fn(&T) -> Row) {
        self.rows(id, h, cap(list, 40).iter().map(f));
    }
    fn rows(&mut self, id: &'static str, max_h: f32, rows: impl IntoIterator<Item = Row>) {
        let rows: Vec<_> = rows.into_iter().collect();
        if rows.is_empty() {
            return;
        }
        let base = (self.2.len() * 64 + self.3.3.len()) * 128;
        let mut items = Vec::with_capacity(rows.len());
        for (ri, r) in rows.into_iter().enumerate() {
            let btns = self.rbtns("bd-row", base + ri * 4, r.3);
            let badge = r.2.map(|t| ui::pill(t, self.1));
            let right = h_flex().gap_1().flex_shrink_0();
            let right = right.children(badge).children(btns);
            let sub = (!r.1.is_empty()).then(|| ui::muted_xs(r.1, self.1).truncate());
            let left = v_flex().flex_1().min_w(px(0.));
            let left = left.child(ui::medium_xs(r.0).truncate()).children(sub);
            let row = ui::row_box(self.1).justify_between();
            items.push(row.children([left, right]));
        }
        self.push(ui::scroll_box(id, max_h, v_flex().gap_1().children(items)));
    }
    fn notes<S: AsRef<str>>(&mut self, items: impl IntoIterator<Item = S>) {
        for t in items {
            self.push(ui::muted_xs(t.as_ref().to_string(), self.1));
        }
    }
    fn kv_list(&mut self, pairs: &[(String, String)], n: usize) {
        if !pairs.is_empty() {
            let cx = &*self.1;
            let f = |(k, v): &(String, String)| ui::kv_row(k.clone(), v.clone(), cx);
            self.push(v_flex().gap_0p5().children(cap(pairs, n).iter().map(f)));
        }
    }
    fn radars(&mut self, radars: &[AnalyticsRadarCard]) {
        if !radars.is_empty() {
            let cx = &*self.1;
            let (bg, bd) = (cx.theme().background, cx.theme().border);
            let els = cap(radars, 6).iter().map(|r| {
                let b = v_flex().min_w(px(160.)).flex_1().gap_1().p_2();
                let b = b.rounded_sm().bg(bg).border_1().border_color(bd);
                let vd = r.verdict.as_ref().map(|v| ui::muted_xs(v.clone(), cx));
                let f = |(k, v): &(String, String)| ui::kv_row(k.clone(), v.clone(), cx);
                let b = b.child(ui::bold_xs(r.title.clone())).children(vd);
                b.children(cap(&r.stats, 6).iter().map(f))
            });
            self.push(h_flex().gap_2().flex_wrap().children(els));
        }
    }
    fn standings(&mut self, tables: &[StandingTable]) {
        let cx = &*self.1;
        let mut list = v_flex().gap_0p5();
        for tbl in tables {
            list = list.children(tbl.group.as_ref().map(|g| ui::bold_xs(g.clone())));
            for r in cap(&tbl.rows, 40) {
                let pos = ui::muted_xs(r.position.clone(), cx).w(px(28.));
                let tm = ui::medium_xs(r.team.clone()).flex_1().min_w(px(0.));
                let gd = ui::muted_xs(format!("P{}  GD{}", r.played, r.gd), cx);
                let pts = ui::bold_xs(format!("{} pts", r.points)).w(px(48.));
                let cs = [pos, tm.truncate(), gd, pts.text_right()];
                list = list.child(ui::row_box(cx).py_0p5().children(cs));
            }
        }
        self.push(ui::scroll_box("board-standings-scroll", 260., list));
    }
    /// `mode`: 0 = Tactics, 1 = PreMatch, 2 = Live.
    fn pitch(&mut self, lines: Vec<Vec<PitchNode>>, mode: u8) {
        if lines.iter().all(|l| l.is_empty()) {
            return;
        }
        let t = self.1.theme();
        let c = [[0.32, 0.90, 0.30, 0.60], [0.34, 0.14, 0.28, 0.32]];
        let [ts, tl, ls, ll] = c[t.is_dark() as usize];
        let (bg, bd) = (t.background.opacity(0.92), t.border);
        let (pr, mf) = (t.primary, t.muted_foreground);
        let turf = gpui::hsla(142. / 360., ts, tl, 1.);
        let lc = gpui::hsla(142. / 360., ls, ll, 0.7);
        let mut pitch = v_flex().debug_selector(|| "board-pitch-view".into());
        pitch = pitch.w_full().gap_2().p_3().rounded_md();
        pitch = pitch.bg(turf).border_1().border_color(lc);
        let ls = ["FWD", "MID", "DM", "DEF", "GK"];
        for (li, (label, row)) in ls.into_iter().zip(lines.into_iter().rev()).enumerate() {
            if row.is_empty() {
                continue;
            }
            let cx = &mut *self.1;
            let nodes = row.into_iter().enumerate().map(|(ni, n)| {
                let (act, args) = match mode {
                    0 => ("game_role_set", kv("slot", n.slot_index.unwrap_or(0))),
                    1 => ("game_lineup_set", json!({"slot": n.slot, "player": n.name})),
                    _ => ("game_match_sub", kv("off", &n.name)),
                };
                let meta = jn(&[&n.role, &n.rating, &n.flag]);
                let meta = (!meta.is_empty()).then(|| ui::muted_xs(meta, cx).truncate());
                let slot = ui::bold_xs(n.slot).text_color(pr);
                let shirt = n.shirt.map(|s| ui::muted_xs(format!("#{s}"), cx));
                let hdr = h_flex().gap_1().justify_between();
                let hdr = hdr.child(slot).children(shirt);
                let el = v_flex().id(("pitch-node", li * 16 + ni));
                let el = el.debug_selector(move || format!("pitch-node-{li}-{ni}"));
                let el = el.min_w(px(86.)).max_w(px(132.)).px_2().py_1().rounded_md();
                let el = el.bg(bg).border_1().border_color(bd).cursor_pointer();
                let cb = on_w!(cx, move |this, w, cx| this.select_manage_action(
                    act,
                    Some(&args),
                    false,
                    w,
                    cx
                ));
                let el = el.hover(move |s| s.border_color(pr)).on_click(cb);
                el.children([hdr, ui::medium_xs(n.name).truncate()])
                    .children(meta)
            });
            let r = h_flex().flex_1().gap_2().justify_around();
            let r = r.items_center().flex_wrap().children(nodes);
            let lbl = ui::bold_xs(label).w(px(30.)).text_color(mf);
            pitch = pitch.child(h_flex().w_full().gap_2().items_center().children([lbl, r]));
        }
        self.push(pitch);
    }
}

impl FmScoutr {
    pub(crate) fn render_manage_domain_board(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let db = &self.manage.boards;
        let live = self.manage.live.as_ref().and_then(|s| s.is_live_match) == Some(true);
        let mut b = Boards(self, cx, vec![], Default::default());
        match self.manage.tab {
            ManageTab::Career if !db.club_career.jobs.is_empty() => {
                let jobs = &db.club_career.jobs;
                let t = format!("Job Market ({} clubs)", jobs.len());
                b.card("board-job-market", t, "game_job_market_read");
                b.mrows("board-jobs-scroll", 240., jobs, |j| {
                    let r = row(&j.club, jn(&[&j.competition, &j.nation, &j.security]));
                    if j.available {
                        r.act("Apply", "game_job_apply", "club", &j.club, 2)
                    } else {
                        r
                    }
                });
            }
            ManageTab::Inbox => {
                if let Some(d) = &db.inbox_detail {
                    let t = opt_t(&d.title, d.sender.as_deref());
                    b.card("board-inbox-detail", t, "");
                    let v = kv("index", d.index);
                    b.hdr(mk("Reload", "game_inbox_view", v, 1));
                    if !d.advice_items.is_empty() {
                        let v = json!({"all": true, "apply": false});
                        b.hdr(mk("Preview All Advice", "game_advice_apply", v, 1));
                    }
                    b.notes(d.body.as_deref());
                    b.acts("Actions:", "game_inbox_open_action", "action", &d.actions);
                    b.mrows("board-inbox-advice-scroll", 260., &d.advice_items, |it| {
                        let r = row(format!("{} · {}", it.subject, it.group), od(&it.advice));
                        let l = it.action.as_deref().unwrap_or("Apply");
                        match &it.done {
                            Some(done) => r.badge(done),
                            None => r.act(l, "game_advice_apply", "index", it.index, 4),
                        }
                    });
                }
            }
            ManageTab::Tactics => build_tactics(&mut b, db),
            ManageTab::MatchDay => build_match_day(&mut b, db, live),
            ManageTab::Squad => build_squad(&mut b, db),
            ManageTab::Recruitment => build_recruitment(&mut b, db),
            ManageTab::Club => build_club(&mut b, db),
            ManageTab::Staff if !db.staff_training.responsibilities.is_empty() => {
                let resp = &db.staff_training.responsibilities;
                let t = format!("Staff Responsibilities ({})", resp.len());
                b.card("board-responsibilities", t, "game_responsibilities_read");
                let a = "game_responsibility_set";
                b.mrows("board-resp-scroll", 280., resp, |r| {
                    let s = jn(&[&Some(r.area.clone()), &r.person, &r.job]);
                    let l = r.action.as_deref().unwrap_or("Assign");
                    row(&r.responsibility, s).act(l, a, "responsibility", &r.responsibility, 4)
                });
            }
            ManageTab::Training => {
                let st = &db.staff_training;
                let tr = &st.individual_training;
                if !tr.is_empty() {
                    let t = format!("Individual Training ({})", tr.len());
                    b.card("board-training", t, "game_individual_training_read");
                    let a = "game_individual_training_set";
                    b.mrows("board-tr-scroll", 240., tr, |r| {
                        let (ip, oop, f, i) = (&r.ip_role, &r.oop_role, &r.focus, &r.intensity);
                        r_g(&r.player, format!("{ip} / {oop} · {f} · {i}"), "Adjust", a)
                    });
                }
                let has_i = !st.intensity_bands.is_empty() || st.mentoring_groups_present;
                if has_i || !st.mentoring_lines.is_empty() {
                    let (s, t) = ("board-training-intensity", "Training Intensity & Mentoring");
                    b.card(s, t, "game_training_intensity_read");
                    let a = "game_training_intensity_set";
                    b.mrows("board-tri-scroll", 180., &st.intensity_bands, |x| {
                        row(&x.condition, &x.intensity).act("Set", a, "index", x.index, 4)
                    });
                    b.notes(st.mentoring_lines.iter().take(12));
                }
            }
            _ => {}
        }
        b.flush();
        (!b.2.is_empty()).then(|| v_flex().gap_2().children(b.2).into_any_element())
    }
}

fn build_tactics(b: &mut Boards, db: &DomainBoards) {
    let t = &db.tactics;
    if !t.tactic_slots.is_empty() || !t.slots.is_empty() || t.overall.is_some() {
        b.card("board-tactics", "Live Tactics & Role Fit", "");
        b.hdrs(&[
            ("Effectiveness", "game_tactic_effectiveness_read"),
            ("Roles", "game_roles_read"),
        ]);
        let slots = t.tactic_slots.iter().map(|ts| {
            let l = opt_t(&format!("Slot {}", ts.slot), ts.name.as_deref());
            let (l, f) = (l.replacen(" · ", ": ", 1), yn(ts.active, 2, 0));
            mk(l, "game_tactic_choose", kv("slot", ts.slot), f)
        });
        b.actions("", slots.collect());
        b.metrics(&[
            ("Overall", &t.overall),
            ("Understanding", &t.understanding),
            ("Ability", &t.player_ability),
            ("Buy-in", &t.buy_in),
            ("Next Match", &t.next_match),
        ]);
        b.notes(t.warnings.iter().take(4).map(|w| format!("⚠ {w}")));
        b.pitch(manage_boards::pitch_lines_from_tactics(t), 0);
    }
    let ti = &db.team_instructions;
    if !ti.in_possession.is_empty() || !ti.out_of_possession.is_empty() {
        let rfr = "game_team_instructions_read";
        b.card("board-team-instructions", "Team Instructions", rfr);
        let a = "game_team_instructions_set";
        let (ip, oop) = (&ti.in_possession, &ti.out_of_possession);
        for (lbl, ph, tiles) in [
            ("In Possession:", "in_possession", ip),
            ("Out of Possession:", "out_of_possession", oop),
        ] {
            let mut bs = Vec::with_capacity(tiles.len());
            for x in tiles {
                bs.push(mk(&x.value, a, json!({"phase": ph, "index": x.index}), 0));
            }
            b.actions(lbl, bs);
        }
    }
    if let Some(opp) = &db.opposition_instructions {
        let s = "board-opposition-instructions";
        let r = "game_opposition_instructions_read";
        b.card(s, "Opposition Instructions", r);
        let aa = "game_opposition_instructions_advice";
        b.hdr(mk("Ask Assistant", aa, json!({}), 0));
        let adv = opp.advisor.as_deref().unwrap_or("Advisor");
        b.notes(opp.advice.as_ref().map(|a| format!("{adv}: {a}")));
        let set = "game_opposition_instructions_set";
        b.mrows("board-opp-ins-scroll", 220., &opp.players, |p| {
            let mut r = row(&p.player, jn(&[&p.position, &p.rating]));
            if p.editable {
                r = r.act("Set", set, "player", &p.player, 4);
            }
            r
        });
    }
    let sp = &db.set_pieces;
    let has_sp = sp.routine.is_some() || sp.priorities.is_some() || sp.takers.is_some();
    if has_sp || !sp.penalty_takers.is_empty() {
        b.card("board-set-pieces", "Set Pieces & Penalties", "");
        b.hdrs(&[
            ("Routine", "game_set_piece_routine"),
            ("Priorities", "game_set_piece_priorities"),
            ("Takers", "game_set_piece_takers_manage"),
            ("Penalties", "game_penalties_manage"),
        ]);
        if let Some(rt) = &sp.routine {
            let cur = rt.current_routine.as_ref().map(|r| format!("Routine {r}"));
            let m = jn(&[&rt.set_piece_type, &rt.scenario, &rt.side, &cur]);
            b.notes(Some(m));
            let a = "game_set_piece_routine";
            b.mrows("board-sp-routine", 160., cap(&rt.slots, 20), |sl| {
                let t = format!("{} · {}", sl.slot, sl.instruction);
                let s = jn(&[&sl.area, &sl.category, &sl.secondary]);
                row(t, s).act("Edit", a, "slot", &sl.slot, 4)
            });
        }
        if let Some(pr) = &sp.priorities {
            let (a, cur) = ("game_set_piece_priorities", pr.category.as_deref());
            b.tabs("Category:", a, "category", &pr.categories, cur);
            b.mrows("board-sp-prio", 160., cap(&pr.ranking, 15), |rk| {
                let t = format!("#{} {}", rk.rank, rk.player);
                row(t, jn(&[&rk.number, &rk.status])).act("Move", a, "player", &rk.player, 4)
            });
        }
        if let Some(tk) = &sp.takers {
            let l = csv(&tk.left_foot, 5, |r| r.player.clone());
            let r = csv(&tk.right_foot, 5, |r| r.player.clone());
            b.notes(Some(format!("Left: {l}  ·  Right: {r}")));
        }
        if !sp.penalty_takers.is_empty() {
            let xs = csv(&sp.penalty_takers, 6, |r| {
                format!("{}. {}", r.rank, r.player)
            });
            b.notes(Some(format!("Penalties: {xs}")));
        }
    }
}

fn build_match_day(b: &mut Boards, db: &DomainBoards, is_live: bool) {
    let lv = &db.match_live;
    let has_lv = lv.clock.is_some() || lv.score.is_some() || !lv.team_talk_statements.is_empty();
    if has_lv || !lv.shouts.is_empty() || !lv.press_choices.is_empty() {
        let title = match (&lv.home_team, &lv.score, &lv.away_team) {
            (Some(h), Some(sc), Some(a)) => format!("Live Match · {h} {sc} {a}"),
            _ => "Live Match Control".into(),
        };
        b.card("board-match-live", title, "game_match_stats_read");
        b.metrics(&[
            ("Clock", &lv.clock),
            ("Mentality", &lv.mentality),
            ("xG Home", &lv.xg_home),
            ("xG Away", &lv.xg_away),
        ]);
        b.notes(lv.dugout_advice.as_ref().map(|a| format!("Dugout: {a}")));
        b.acts("Shouts:", "game_match_shout", "shout", &lv.shouts);
        let talks = cap(&lv.team_talk_statements, 12);
        b.mrows("board-team-talk-scroll", 180., talks, |st| {
            let (s, l) = yn(st.recommended, ("Recommended", "Deliver"), ("", "Select"));
            let f = yn(st.recommended, 2, 0);
            row(&st.text, s).act(l, "game_team_talk", "index", st.index, f)
        });
        if !lv.press_choices.is_empty() {
            if let Some(q) = &lv.press_question {
                b.push(ui::text_xs(q.clone()));
            }
            let chs = cap(&lv.press_choices, 10);
            b.mrows("board-press-scroll", 160., chs, |ch| {
                row(&ch.text, "").act("Answer", "game_press_conference", "index", ch.index, 0)
            });
        }
    }
    if let Some(sh) = &db.team_sheet {
        let done = yn(sh.complete, " · Complete", "");
        let (np, nb) = (sh.pitch.len(), sh.bench.len());
        let t = format!("Team Sheet · {np} XI / {nb} Bench{done}");
        b.card("board-team-sheet", t, "game_team_sheet");
        b.hdr(mk("Quick Pick", "game_quick_pick", json!({}), 0));
        b.pitch(manage_boards::pitch_lines(sh), yn(is_live, 2, 1));
        let rows = sh.pitch.iter().chain(&sh.bench).take(40).map(|p| {
            let s = jn(&[&p.slot, &p.positions, &p.flag, &p.rating]);
            r_g(&p.name, s, "Assign", "game_lineup_set")
        });
        b.rows("board-sheet-scroll", 220., rows);
    }
    if let Some(rep) = &db.opposition_report {
        let a = "game_opposition_report_read";
        let t = opt_t("Opposition Report", rep.opponent.as_deref());
        b.card("board-opposition-report", t, a);
        b.tabs("", a, "tab", &rep.tabs, rep.tab.as_deref());
        b.metrics(&[
            ("Standing", &rep.standing),
            ("Competition", &rep.competition),
            ("Venue", &rep.venue),
            ("Date", &rep.date),
            ("Manager", &rep.manager_name),
        ]);
        b.notes(rep.summary.as_deref());
        b.radars(&rep.radars);
        let oi = "game_opposition_instructions_set";
        let np = cap(&rep.notable_players, 12);
        b.mrows("board-opp-notable", 180., np, |p| {
            let s = jn(&[&p.position, &p.stat, &p.value]);
            r_g(&p.player, s, "Opp Ins", oi)
        });
        b.notes(rep.news.iter().chain(&rep.texts).take(6));
    }
}

fn build_squad(b: &mut Boards, db: &DomainBoards) {
    let sq = &db.squad;
    let any = sq.captain.is_some() || sq.vice_captain.is_some() || !sq.planner_positions.is_empty();
    if !any && sq.issues.is_empty() && sq.injuries.is_empty() {
        return;
    }
    b.card("board-squad-live", "Squad Hub (Live)", "");
    b.hdrs(&[
        ("Captains", "game_captains_manage"),
        ("Planner", "game_squad_planner_read"),
        ("Dynamics", "game_squad_dynamics_read"),
        ("Medical", "game_medical_read"),
    ]);
    b.metrics(&[
        ("Captain", &sq.captain),
        ("Vice-Captain", &sq.vice_captain),
        ("Planner", &sq.planner_season),
        ("Morale", &sq.unhappy_summary),
    ]);
    let cur = sq.planner_selected_position.as_deref();
    let pos = cap(&sq.planner_positions, 12).iter().map(|(p, a)| {
        let l = a
            .as_ref()
            .map_or_else(|| p.clone(), |x| format!("{p} ({x})"));
        let f = 1 | yn(cur == Some(p.as_str()), 2, 0);
        mk(l, "game_squad_planner_read", kv("position", p), f)
    });
    b.actions("Positions:", pos.collect());
    b.mrows("board-squad-issues", 160., cap(&sq.issues, 12), |(p, r)| {
        r_g(p, r, "Talk", "game_player_talk")
    });
    let inj = cap(&sq.injuries, 12);
    b.mrows("board-squad-inj", 160., inj, |(p, i, r)| {
        row(p, format!("{i} · {r}")).badge("Injured")
    });
    let r = &sq.planner_ranked;
    b.notes((!r.is_empty()).then(|| format!("Depth: {}", r.join(", "))));
}

fn build_recruitment(b: &mut Boards, db: &DomainBoards) {
    let rec = &db.recruitment;
    if let Some(ct) = &rec.contract {
        let who = ct.person.as_deref().unwrap_or("Player");
        let a = "game_contract_negotiate";
        b.card("board-contract", format!("Contract Negotiation · {who}"), a);
        b.acts("Actions:", a, "action", &ct.actions);
        b.notes(ct.says.iter().take(3));
        b.kv_list(&ct.term_rows, 12);
    }
    if let Some(off) = &rec.incoming_offer {
        let who = off.player.as_deref().unwrap_or("Offer");
        b.card("board-incoming-offer", format!("{} · {who}", off.kind), "");
        b.notes(off.club.as_ref().map(|cl| format!("From {cl}")));
        b.acts("Actions:", "game_trade_offer", "action", &off.actions);
        b.notes(off.advice.iter().take(3));
    }
    if !rec.players.is_empty() {
        let sl = rec.list_kind == "Shortlist";
        let a = yn(sl, "game_shortlist_read", "game_scout_reports_read");
        let t = format!("{} ({} players)", rec.list_kind, rec.players.len());
        b.card("board-recruitment-list", t, a);
        b.mrows("board-rec-scroll", 260., &rec.players, |p| {
            let age = p.age.map(|a| format!("Age {a}"));
            let s1 = Some(jn(&[&p.club, &p.position, &age]));
            let s = jn(&[&s1, &p.value, &p.grade, &p.recommendation]);
            let r = r_g(&p.name, s, "Offer", "game_transfer_offer");
            r.act("Scout", "game_scout_player", "player", &p.name, 4)
        });
    }
    if let Some(act) = &db.transfers.activity {
        let ta = "game_transfer_activity_read";
        b.card("board-transfer-activity", "Transfer Activity", ta);
        b.hdr(mk("Trade Offer", "game_trade_offer", json!({}), 4));
        b.metrics(&[
            ("Transfer Budget", &act.transfer_budget),
            ("Wage Budget", &act.wage_budget),
            ("Current Spending", &act.current_spending),
        ]);
        b.mrows("board-ta-entries", 160., &act.entries, |e| {
            r_g(e, "", "Inspect", ta)
        });
        b.mrows("board-ta-offers", 160., cap(&act.offers, 20), |o| {
            let t = (!o.terms.is_empty()).then(|| o.terms.join(", "));
            let s = jn(&[&o.kind, &o.status, &o.amount, &t]);
            row(o.club.as_deref().unwrap_or("Offer"), s)
        });
    }
    if let Some(cl) = &db.transfers.clauses {
        let t = format!("Transfer Clauses ({})", cl.clauses.len());
        b.card("board-transfer-clauses", t, "game_transfer_clauses_read");
        b.metrics(&[
            ("Balance", &cl.balance),
            ("Available", &cl.available_budget),
            ("Spent", &cl.spent_this_season),
        ]);
        let a = "game_transfer_clause_action";
        b.mrows("board-tc-scroll", 180., &cl.clauses, |r| {
            r_g(&r.player, od(&r.clause), "Manage", a)
        });
    }
    if let Some(hist) = &db.transfers.history {
        let t = opt_t("Transfer History", hist.season.as_deref());
        b.card("board-transfer-history", t, "game_transfer_history_read");
        for (id, h, list) in [
            ("board-th-in", "Incoming", &hist.incoming),
            ("board-th-out", "Outgoing", &hist.outgoing),
        ] {
            if !list.is_empty() {
                b.notes(Some(format!("{h} ({})", list.len())));
                b.mrows(id, 150., cap(list, 20), |r| {
                    let s = jn(&[&r.club, &r.date]);
                    Row(r.player.clone(), s, r.fee.clone(), vec![])
                });
            }
        }
    }
    let sc = &db.scouting;
    let any = sc.last_section.is_some() || !sc.focuses.is_empty() || !sc.scouts.is_empty();
    if any || !sc.range_packages.is_empty() || !sc.priorities.is_empty() {
        b.card("board-scouting", "Scouting Hub", "");
        for sec in ["focuses", "assignments", "range", "priorities"] {
            let f = 1 | yn(sc.last_section.as_deref() == Some(sec), 2, 0);
            b.hdr(mk(sec, "game_scouting_read", kv("section", sec), f));
        }
        let rb = sc.range_budget.as_deref();
        b.notes(rb.map(|x| format!("Scouting budget: {x}")));
        let fm = "game_scouting_focus_manage";
        b.mrows("board-sc-focuses", 140., cap(&sc.focuses, 20), |f| {
            row(&f.name, od(&f.results)).act("Manage", fm, "index", f.index, 4)
        });
        b.mrows("board-sc-scouts", 140., cap(&sc.scouts, 20), |s| {
            row(&s.name, od(&s.role))
        });
        let rs = "game_scouting_range_set";
        b.mrows("board-sc-range", 140., cap(&sc.range_packages, 12), |p| {
            let (l, f) = yn(p.selected, ("Active", 2), ("Select", 0));
            let s = jn(&[&p.cost, &p.description]);
            row(&p.name, s).act(l, rs, "index", p.index, f)
        });
        let ps = "game_scouting_priority_set";
        b.mrows("board-sc-prio", 140., cap(&sc.priorities, 20), |p| {
            r_g(&p.player, jn(&[&p.rank, &p.grade]), "Priority", ps)
        });
    }
}

fn build_club(b: &mut Boards, db: &DomainBoards) {
    let cc = &db.club_career;
    let any = cc.board_grade.is_some() || cc.board_mood.is_some() || !cc.objectives.is_empty();
    if any || !cc.board_requests.is_empty() {
        let rfr = "game_club_vision_read";
        b.card("board-club-vision", "Club Vision & Board", rfr);
        b.metrics(&[
            ("Board Grade", &cc.board_grade),
            ("Board Mood", &cc.board_mood),
            ("Supporters", &cc.supporters_mood),
        ]);
        let reqs = cap(&cc.board_requests, 12).iter().map(|(cat, req)| {
            let v = json!({"category": cat, "request": req});
            mk(req, "game_board_request", v, 0)
        });
        b.actions("Board requests:", reqs.collect());
        b.kv_list(&cc.objectives, 12);
    }
    if !cc.standings.is_empty() {
        let c = cc.competition.as_deref();
        let t = c.map_or_else(|| "League Standings".into(), |c| format!("Standings · {c}"));
        b.card("board-standings", t, "game_standings_read");
        b.standings(&cc.standings);
    }
    if let Some(hub) = &db.data_hub {
        let a = "game_data_hub_read";
        b.card("board-data-hub", opt_t("Data Hub", hub.tab.as_deref()), a);
        b.tabs("", a, "tab", &hub.tabs, hub.tab.as_deref());
        b.notes(hub.summary.as_deref());
        b.radars(&hub.radars);
        b.mrows("board-hub-hi", 160., cap(&hub.highlights, 12), |h| {
            row(&h.title, od(&h.comment)).badge(&h.verdict)
        });
        b.notes(hub.texts.iter().take(6));
    }
}
