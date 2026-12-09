//! Read-only, structured player details from the archived snapshot JSON.
use super::super::*;
use super::ui::{self, Btn};
use crate::app::player_profile_data::*;
use crate::preferences::{Preferences, group_thousands};
use gpui::{FontWeight as FW, Hsla};
use serde_json::{Map, Value};

type Obj = Map<String, Value>;
type Rows = Vec<(String, String)>;
type TblRow = (Vec<String>, Option<(usize, Hsla)>);

fn yn<T>(c: bool, a: T, b: T) -> T {
    if c { a } else { b }
}
fn flex_el(d: Div) -> Div {
    d.flex_1().min_w(px(0.))
}
fn row_b(bd: Hsla) -> Div {
    h_flex().gap_1p5().py_1().border_b_1().border_color(bd)
}
fn dash<T: ToString>(v: Option<T>) -> String {
    v.map_or_else(|| "—".into(), |x| x.to_string())
}
fn obj_u64(o: &Obj, k: &str) -> Option<u64> {
    o.get(k).and_then(Value::as_u64)
}
fn obj_map<'a>(o: &'a Obj, k: &str) -> Option<&'a Obj> {
    o.get(k).and_then(Value::as_object)
}
fn obj_arr<'a>(o: &'a Obj, k: &str) -> Option<&'a [Value]> {
    o.get(k).and_then(Value::as_array).map(Vec::as_slice)
}
fn h2() -> Div {
    h_flex().gap_2().items_center()
}
fn kv(vs: &mut Rows, o: &Obj, p: &Preferences, spec: &str) {
    let lang = p.language;
    for (k, l) in spec.split('|').filter_map(|s| s.split_once(':')) {
        let lbl = i18n::tr(lang, l);
        if let Some(d) = k.strip_prefix('@') {
            let ds = o.get(d).and_then(Value::as_str);
            let _ = ds.map(|s| vs.push((lbl.into(), p.game_date_text(s))));
        } else if let Some(w) = k.strip_prefix('#') {
            let _ = obj_u64(o, w).map(|n| vs.push((lbl.into(), p.wage(n as i64))));
        } else {
            push_value_in(vs, o, k, lbl, lang);
        }
    }
}

pub(crate) fn attr_display_label(key: &str, lang: Language) -> String {
    if key == "balance" {
        return match lang {
            Language::English => "Balance",
            Language::Portuguese => "Equilíbrio",
        }
        .into();
    }
    i18n::tr(lang, &attribute_label(key)).to_owned()
}

fn rep_display_label(lbl: &str, lang: Language) -> &str {
    if lbl == "Home" {
        return match lang {
            Language::English => "Home",
            Language::Portuguese => "Nacional",
        };
    }
    i18n::tr(lang, lbl)
}

fn clause_label_in(kind: &str, code: Option<u64>, lang: Language) -> String {
    let en = clause_display_label(kind, code);
    if lang == Language::Portuguese
        && let Some(rest) = en.strip_prefix("Special Clause (#")
    {
        return format!("Cláusula Especial (#{rest}");
    }
    i18n::tr(lang, &en).to_owned()
}

impl FmScoutr {
    pub(crate) fn render_profile_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let (sel, raw) = (self.player_profile_section, self.player_profile_all_fields);
        let tabs = ProfileSection::ALL.into_iter().enumerate().map(|(i, sec)| {
            let cb = on!(cx, move |t, cx| {
                t.player_profile_section = sec;
                t.player_profile_all_fields = false;
                if sec == ProfileSection::History {
                    t.load_player_history(cx);
                    if let Some(uid) = t.player_profile.as_ref().map(|p| p.row.uid) {
                        t.start_player_progression(uid, cx);
                    }
                }
                cx.notify();
            });
            let st = Btn::tab(!raw && sel == sec);
            let b = ui::btn(("player-profile-section", i), self.tr(sec.label()), st, cb);
            let d = div().debug_selector(move || format!("profile-tab-{i}"));
            d.child(b)
        });
        let cb = on!(cx, |t, cx| {
            t.player_profile_all_fields = true;
            cx.notify();
        });
        let all = ui::btn(
            "player-profile-fields",
            self.tr("All fields"),
            Btn::tab(raw),
            cb,
        );
        let all = ui::tagged("player-profile-fields-toggle", all);
        let nav = h_flex().gap_1().items_center().flex_wrap().pb_2();
        let nav = nav.border_b_1().border_color(cx.theme().border);
        nav.children(tabs).child(all).into_any_element()
    }
    pub(crate) fn render_profile_tab_body(
        &self,
        json: &str,
        parsed: Option<&Value>,
        width: f32,
        save_year: Option<i32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.display_preferences.language;
        if self.player_profile_all_fields {
            let sub = self.tr("Every archived field, in the record's order · read-only · — is a field the record holds empty");
            let h = intro(self.tr("Full record"), sub, cx);
            let t = all_fields_table(json, lang, cx);
            return v_flex().gap_0().children([h, t]).into_any_element();
        }
        let Some(v @ Value::Object(obj)) = parsed else {
            let d = div().p_3().text_sm().text_color(cx.theme().danger);
            let m = self.tr("The archived player record could not be decoded.");
            return d.child(m).into_any_element();
        };
        match self.player_profile_section {
            ProfileSection::Attributes => {
                let Some(attrs) = obj_map(obj, "attributes") else {
                    return empty(self.tr("No attributes are available in this snapshot."), cx);
                };
                let cols = yn(width < 400., 1, 2);
                let h = intro(
                    self.tr("Player attributes"),
                    self.tr("Football Manager ratings · 1–20"),
                    cx,
                );
                let cs = ATTRIBUTE_GROUPS.iter().filter_map(|g| {
                    let vs = pick_attrs(g.keys, attrs, lang);
                    (!vs.is_empty())
                        .then(|| attribute_card(self.tr(g.label), vs, cols, true, lang, cx))
                });
                v_flex().gap_3().child(h).children(cs).into_any_element()
            }
            ProfileSection::Info => self.render_profile_info(v, obj, save_year, cx),
            ProfileSection::Traits => self.render_profile_traits(v, cx),
            ProfileSection::Contract => self.render_profile_contract(obj, save_year, cx),
            ProfileSection::History => self.render_profile_history(cx),
        }
    }
    fn render_player_progression(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(uid) = self.player_profile.as_ref().map(|p| p.row.uid) else {
            return div().into_any_element();
        };
        let lang = self.display_preferences.language;
        let career = self.selected_entry().map(|e| e.name.as_str());
        let ok = |p: &&PlayerProgression| p.uid == uid && career == Some(p.career.as_str());
        let load = self.player_progression.as_ref().filter(ok).map(|p| &p.load);
        let can_load = load.is_none() || matches!(load, Some(ProgressionLoad::Failed(_)));
        let load_btn = can_load.then(|| {
            let cb = on!(cx, move |t, cx| t.start_player_progression(uid, cx));
            let (id, l) = ("load-player-progression", self.tr("Load progression"));
            ui::tagged("player-progression-load", ui::btn(id, l, Btn::Outline, cb))
        });
        let ic = ui::small_icon(Glyph::Activity, cx.theme().muted_foreground);
        let ttl = h_flex().gap_1p5().items_center().child(ic);
        let ttl = ttl.child(ui::title_sm(self.tr("Career progression")));
        let hdr = h2().justify_between().child(ttl).children(load_btn);
        let card = ui::border_card(cx).child(hdr);
        let card = card.debug_selector(|| "player-progression-section".into());
        let m = match load {
            Some(ProgressionLoad::Failed(e)) => {
                let s = match lang {
                    Language::English => format!("Could not load progression: {e}"),
                    Language::Portuguese => format!("Não foi possível carregar a progressão: {e}"),
                };
                return card.child(ui::danger_xs(s, cx)).into_any_element();
            }
            Some(ProgressionLoad::Loading) => {
                self.tr("Loading progression across career snapshots…")
            }
            Some(ProgressionLoad::Ready(pts)) if !pts.is_empty() => "",
            Some(ProgressionLoad::Ready(_)) => {
                self.tr("No career snapshots found for this player.")
            }
            None => {
                self.tr("Compare CA, PA, value, and wage across imported snapshots of this career.")
            }
        };
        let Some(ProgressionLoad::Ready(pts)) = load.filter(|_| m.is_empty()) else {
            return card.child(ui::muted_xs(m, cx)).into_any_element();
        };
        let (p, t) = (&self.display_preferences, cx.theme());
        let (ok_c, dg_c) = (readable(t.success, cx), readable(t.danger, cx));
        let first_ca = pts.first().and_then(|pt| pt.current_ability);
        let ws = [74., 28., 62., 30., 84., 86.];
        let hs = [
            self.tr("Date"),
            self.tr("Age"),
            "CA",
            "PA",
            self.tr("Value"),
            self.tr("Wage"),
        ];
        let mut rows = Vec::with_capacity(pts.len());
        for (ri, pt) in pts.iter().enumerate() {
            let date = pt.game_date.as_deref().map(|d| p.game_date_text(d));
            let date = date.unwrap_or_else(|| pt.imported_at.clone());
            let (ca_t, ca_c) = match (pt.current_ability, first_ca) {
                (Some(c), Some(b)) if ri > 0 && c > b => (format!("{c} (+{})", c - b), Some(ok_c)),
                (Some(c), Some(b)) if ri > 0 && c < b => (format!("{c} ({})", c - b), Some(dg_c)),
                (Some(c), _) => (c.to_string(), None),
                (None, _) => ("—".into(), None),
            };
            let tv = pt.transfer_value;
            let val = tv.map_or_else(|| "—".into(), |v| compact_money(v, p));
            let wage = pt.wage.map_or_else(|| "—".into(), |w| p.wage(w));
            let (age, pa) = (dash(pt.age), dash(pt.potential_ability));
            rows.push((vec![date, age, ca_t, pa, val, wage], ca_c.map(|c| (2, c))));
        }
        let sp = ("player-progression-table-scroll", 394., &ws[..], 1);
        let m = self.tr("Import more saves from this career to track progression over time.");
        let h = (pts.len() == 1).then(|| ui::muted_xs(m, cx));
        let wrap = div().w_full().child(tbl(sp, &hs, rows, cx));
        card.child(wrap).children(h).into_any_element()
    }
    fn render_profile_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.display_preferences.language;
        let uid = self.player_profile.as_ref().map(|p| p.row.uid);
        let h_ref = self.player_history.as_ref();
        let load = h_ref.filter(|h| Some(h.uid) == uid).map(|h| &h.load);
        let body = match load {
            None | Some(HistoryLoad::Loading) => empty(self.tr("Reading the season history…"), cx),
            Some(HistoryLoad::NotImported) => {
                let m = self.tr("This snapshot was imported without the player-season-history table, so there is no season history to show. Import the save again with that table to read it.");
                empty(m, cx)
            }
            Some(HistoryLoad::Failed(e)) => {
                let d = div().p_4().rounded_md().bg(cx.theme().group_box);
                let d = d.text_sm().text_color(cx.theme().danger);
                let m = match lang {
                    Language::English => format!("Could not read the season history: {e}"),
                    Language::Portuguese => {
                        format!("Não foi possível ler o histórico de épocas: {e}")
                    }
                };
                d.child(m).into_any_element()
            }
            Some(HistoryLoad::Ready(ls)) if ls.is_empty() => empty(
                self.tr("The snapshot holds no past seasons for this player."),
                cx,
            ),
            Some(HistoryLoad::Ready(ls)) => {
                let ws = [46., 0., 74., 34., 28., 28., 40.];
                let hs = [
                    self.tr("Season"),
                    self.tr("Club"),
                    "Comp",
                    self.tr("Apps"),
                    self.tr("Gls"),
                    "Ast",
                    self.tr("Rating"),
                ];
                let mut rows = Vec::with_capacity(ls.len());
                for l in ls {
                    let rat = l.rating.map_or_else(|| "—".into(), |r| format!("{r:.2}"));
                    let (a, g, s) = (dash(l.appearances), dash(l.goals), dash(l.assists));
                    let c = dash(l.club.as_deref());
                    let vs = [dash(l.season), c, self.tr(l.kind).to_owned(), a, g, s, rat];
                    rows.push((vs.into(), None));
                }
                let sp = ("player-season-table-scroll", 386., &ws[..], 3);
                tbl(sp, &hs, rows, cx).into_any_element()
            }
        };
        let sub = self.tr("Past seasons from the snapshot's player-season-history table");
        let h = intro(self.tr("Season history"), sub, cx);
        let el = v_flex().debug_selector(|| "player-history".into()).gap_3();
        let kids = [self.render_player_progression(cx), h, body];
        el.children(kids).into_any_element()
    }
    fn render_profile_traits(&self, value: &Value, cx: &App) -> AnyElement {
        let lang = self.display_preferences.language;
        let (named, unmapped) = clean_traits(value);
        let sub = match (lang, named.len(), unmapped) {
            (_, 0, 0) => i18n::tr(lang, "Preferred moves the player has learned").into(),
            (Language::English, 0, 1) => "1 unmapped engine trait".into(),
            (Language::Portuguese, 0, 1) => "1 traço de motor não mapeado".into(),
            (Language::English, 0, n) => format!("{n} unmapped engine traits"),
            (Language::Portuguese, 0, n) => format!("{n} traços de motor não mapeados"),
            (Language::English, 1, _) => "1 learned trait".into(),
            (Language::Portuguese, 1, _) => "1 traço aprendido".into(),
            (Language::English, n, _) => format!("{n} learned traits"),
            (Language::Portuguese, n, _) => format!("{n} traços aprendidos"),
        };
        let mut body = v_flex()
            .gap_3()
            .child(intro(i18n::tr(lang, "Player traits"), &sub, cx));
        if named.is_empty() && unmapped == 0 {
            let e = empty(i18n::tr(lang, "This player has learned no traits."), cx);
            return body.child(e).into_any_element();
        }
        let has_n = !named.is_empty();
        if has_n {
            let t = cx.theme();
            let (bd, gb, pr) = (t.border, t.group_box, readable(t.primary, cx));
            let chips = named.into_iter().map(|s| {
                let c = h_flex().gap_1p5().items_center().px_2().py_1();
                let c = c.rounded_md().border_1().border_color(bd).bg(gb);
                let ic = ui::small_icon(Glyph::Sparkles, pr);
                c.child(ic).child(ui::medium_xs(s))
            });
            body = body.child(h_flex().gap_2().flex_wrap().children(chips));
        }
        if unmapped > 0 {
            let m = match lang {
                Language::English => {
                    let ex = yn(has_n, "additional ", "");
                    let nn = yn(unmapped == 1, "trait", "traits");
                    format!("{unmapped} {ex}unmapped engine {nn}")
                }
                Language::Portuguese => match (has_n, unmapped == 1) {
                    (true, true) => "1 traço de motor adicional não mapeado".into(),
                    (true, false) => format!("{unmapped} traços de motor adicionais não mapeados"),
                    (false, true) => "1 traço de motor não mapeado".into(),
                    (false, false) => format!("{unmapped} traços de motor não mapeados"),
                },
            };
            body = body.child(ui::muted_xs(m, cx));
        }
        body.into_any_element()
    }
    fn render_profile_info(&self, v: &Value, o: &Obj, sy: Option<i32>, cx: &App) -> AnyElement {
        let lang = self.display_preferences.language;
        let t = cx.theme();
        let sub = i18n::tr(
            lang,
            "Identity, playing profile, fitness, reputation and hidden ratings",
        );
        let mut body = v_flex()
            .gap_3()
            .child(intro(i18n::tr(lang, "Player information"), sub, cx));
        let fam = position_familiarity(v);
        if !fam.is_empty() {
            let badges = fam.iter().map(|(pos, r)| {
                let (fg, bg) = match *r {
                    18.. => (readable(t.success, cx), t.success.opacity(0.16)),
                    15..=17 => (readable(t.primary, cx), t.primary.opacity(0.14)),
                    _ => (t.muted_foreground, t.secondary),
                };
                let num = ui::text_xs(r.to_string()).text_color(fg.opacity(0.85));
                let p_el = ui::bold_xs(pos.clone()).text_color(fg);
                let b = h_flex().gap_1().items_center().px_2().py_1();
                b.rounded_md().bg(bg).children([p_el, num])
            });
            let tl = ui::title_sm(i18n::tr(lang, "Position familiarity"));
            let lg = ui::muted_xs(i18n::tr(lang, "Natural 18+ · Accomp. 15–17"), cx);
            let hdr = h2().justify_between().children([tl, lg]);
            let row = h_flex().gap_1p5().flex_wrap().children(badges);
            body = body.child(ui::border_card(cx).children([hdr, row]));
        }
        let (c, s) = (condition_percent(v), sharpness_percent(v));
        if c.is_some() || s.is_some() {
            let c = c.map(|p| percent_bar(Glyph::HeartPulse, i18n::tr(lang, "Condition"), p, cx));
            let s =
                s.map(|p| percent_bar(Glyph::Activity, i18n::tr(lang, "Match sharpness"), p, cx));
            let card = ui::border_card(cx)
                .child(ui::title_sm(i18n::tr(lang, "Condition & match sharpness")));
            body = body.child(card.children(c).children(s));
        }
        let p = &self.display_preferences;
        let mut pers = Vec::new();
        let ps = "full_name:Full name|@birth_date:Date of birth";
        kv(&mut pers, o, p, ps);
        let _ = obj_u64(o, "height_cm")
            .map(|h| pers.push((i18n::tr(lang, "Height").into(), format!("{h} cm"))));
        let has_s = |k| obj_arr(o, k).is_some_and(|xs| xs.iter().any(Value::is_string));
        let ns = matches!(o.get("nation_id"), Some(Value::String(_)));
        let (ss, hs) = (has_s("second_nation_ids"), has_s("home_grown_nation_ids"));
        let nl = i18n::tr(lang, yn(ns, "Nationality", "Nation ID"));
        let sl = i18n::tr(lang, yn(ss, "Second nationalities", "Second nation IDs"));
        let hl = i18n::tr(lang, yn(hs, "Home-grown nations", "Home-grown nation IDs"));
        push_value_in(&mut pers, o, "nation_id", nl, lang);
        push_value_in(&mut pers, o, "second_nation_ids", sl, lang);
        push_value_in(&mut pers, o, "home_grown_nation_ids", hl, lang);
        let np =
            "natural_positions:Natural positions|accomplished_positions:Accomplished positions";
        if fam.is_empty() {
            kv(&mut pers, o, p, np);
        }
        for (k, l) in [("left_foot", "Left foot"), ("right_foot", "Right foot")] {
            let f = |r| {
                pers.push((
                    i18n::tr(lang, l).into(),
                    format!("{r}/20 · {}", i18n::tr(lang, foot_strength_label(r))),
                ))
            };
            let _ = obj_u64(o, k).map(f);
        }
        let pc = (!pers.is_empty())
            .then(|| info_card(i18n::tr(lang, "Personal details"), None, pers, lang, cx));
        body = body.children(pc);
        let reps = reputation_summary(v);
        if !reps.is_empty() {
            let ic = ui::small_icon(Glyph::Trophy, readable(t.warning, cx));
            let hdr = h_flex().gap_1p5().items_center().child(ic);
            let rs = reps.into_iter().map(|(lbl, rep)| {
                let frac = (rep.clamp(0, 10_000) as f32) / 10_000.0;
                let lo = yn(rep >= 5_000, t.success, t.primary);
                let col = readable(yn(rep >= 7_500, t.warning, lo), cx);
                let k = ui::muted_xs(rep_display_label(lbl, lang), cx)
                    .w(px(64.))
                    .flex_shrink_0();
                let bar = ui::bar_track(frac, None, 6., col, cx);
                let vl = ui::bold_xs(group_thousands(rep)).w(px(48.));
                h2().children([k, bar, vl.flex_shrink_0().text_right()])
            });
            let c =
                ui::border_card(cx).child(hdr.child(ui::title_sm(i18n::tr(lang, "Reputation"))));
            body = body.child(c.children(rs));
        }
        let mut club = Vec::new();
        let cs = "club_name:Club|@club_join_date:Joined|team_club_name:Registered team|home_grown_club_names:Home-grown clubs";
        kv(&mut club, o, p, cs);
        self.push_valuation_rows(&mut club, o, sy);
        let note = i18n::tr(
            lang,
            "Amounts use your display currency; the save keeps its raw values.",
        );
        body = body.child(info_card(
            i18n::tr(lang, "Club & valuation"),
            Some(note),
            club,
            lang,
            cx,
        ));
        let hs = obj_map(o, "attributes").map(|a| pick_attrs(&HIDDEN_ATTRIBUTES, a, lang));
        if let Some(hs) = hs.filter(|v| !v.is_empty()) {
            let hdr = ui::muted_xs(
                i18n::tr(lang, "HIDDEN RATINGS · NOT NORMALLY SHOWN IN THE GAME"),
                cx,
            );
            let c = attribute_card(i18n::tr(lang, "Hidden attributes"), hs, 1, false, lang, cx);
            body = body.child(hdr).child(c);
        }
        if let Some(pers_o) = obj_map(o, "personality") {
            let f =
                |(k, v): (&String, &Value)| v.as_u64().map(|n| (attr_display_label(k, lang), n));
            let mut rs: Vec<_> = pers_o.iter().filter_map(f).collect();
            rs.sort_by(|a, b| a.0.cmp(&b.0));
            if !rs.is_empty() {
                body = body.child(attribute_card(
                    i18n::tr(lang, "Personality ratings"),
                    rs,
                    1,
                    false,
                    lang,
                    cx,
                ));
            }
        }
        body.into_any_element()
    }
    fn render_profile_contract(&self, obj: &Obj, sy: Option<i32>, cx: &App) -> AnyElement {
        let p = &self.display_preferences;
        let lang = p.language;
        let mut val = Vec::new();
        self.push_valuation_rows(&mut val, obj, sy);
        let sub = i18n::tr(
            lang,
            "Valuation, terms, loans, clauses and registration history",
        );
        let h = intro(i18n::tr(lang, "Contract"), sub, cx);
        let vc = info_card(i18n::tr(lang, "Valuation"), None, val, lang, cx);
        let mut body = v_flex().gap_3().children([h, vc]);
        let keys = ["club_name", "wage", "start", "end", "squad_status"];
        let ct = obj_map(obj, "contract");
        let has = |c: &&Obj| keys.iter().any(|k| c.get(*k).is_some_and(|v| !v.is_null()));
        let Some(ct) = ct.filter(has) else {
            let a = "There is no contract information in this snapshot.";
            let b = "No active contract is recorded for this player.";
            let e = empty(i18n::tr(lang, yn(ct.is_none(), a, b)), cx);
            return body.child(e).into_any_element();
        };
        let mut terms = Vec::new();
        let ts = "club_name:Contracted club|kind:Contract type|squad_status:Squad status|#wage:Wage|@start:Start date|@end:End date";
        kv(&mut terms, ct, p, ts);
        let note = i18n::tr(
            lang,
            "Wage uses your display currency and period; the save keeps its raw values.",
        );
        body = body.child(info_card(
            i18n::tr(lang, "Current deal"),
            Some(note),
            terms,
            lang,
            cx,
        ));
        let on_l = |m: &Obj| m.get("on_loan").and_then(Value::as_bool);
        if on_l(ct).or_else(|| on_l(obj)) == Some(true) {
            let mut loan = vec![(
                i18n::tr(lang, "Status").into(),
                i18n::tr(lang, "On loan").into(),
            )];
            let s = "loan_parent_club_name:Parent club|@loan_start:Loan starts|@loan_end:Loan ends";
            kv(&mut loan, ct, p, s);
            body = body.child(info_card(
                i18n::tr(lang, "Loan agreement"),
                None,
                loan,
                lang,
                cx,
            ));
        }
        if let Some(cs) = obj_arr(ct, "clauses").filter(|c| !c.is_empty()) {
            let bd = cx.theme().border;
            let ttl = ui::title_sm(format!("{} · {}", i18n::tr(lang, "Clauses"), cs.len()));
            let mut card = ui::border_card(cx).child(ttl);
            for fs in cs.iter().filter_map(Value::as_object) {
                let kr = fs.get("kind").and_then(Value::as_str).unwrap_or("");
                let name = clause_label_in(kr, obj_u64(fs, "kind_code"), lang);
                let fv = format_clause_value(kr, fs, p).map(|v| ui::title_sm(v).flex_shrink_0());
                let r = h2().justify_between().py_1p5().border_b_1();
                let r = r.border_color(bd).child(flex_el(ui::text_xs(name)));
                card = card.child(r.children(fv));
            }
            body = body.child(card);
        }
        if let Some(ch) = obj_arr(ct, "chain").filter(|c| !c.is_empty()) {
            let sub = match lang {
                Language::English => format!("{} recorded entries", ch.len()),
                Language::Portuguese => format!("{} registos guardados", ch.len()),
            };
            let hdr = intro(i18n::tr(lang, "Registration history"), &sub, cx);
            let mut hist = v_flex().gap_2().child(hdr);
            for (idx, fs) in ch.iter().take(8).filter_map(Value::as_object).enumerate() {
                let mut vs = Vec::new();
                let s = "club_name:Club|@start:From|@end:Until|#wage:Wage";
                kv(&mut vs, fs, p, s);
                let ttl = format!("{} {}", i18n::tr(lang, "Registration"), idx + 1);
                hist = hist.child(info_card(&ttl, None, vs, lang, cx));
            }
            let extra = ch.len().saturating_sub(8);
            let m = match lang {
                Language::English => format!("{extra} more entries in All fields"),
                Language::Portuguese => format!("mais {extra} entradas em Todos os campos"),
            };
            let more = (ch.len() > 8).then(|| ui::muted_xs(m, cx));
            body = body.child(hist.children(more));
        }
        body.into_any_element()
    }
    fn push_valuation_rows(&self, rows: &mut Rows, obj: &Obj, sy: Option<i32>) {
        let p = &self.display_preferences;
        let lang = p.language;
        let tv = obj_u64(obj, "transfer_value");
        let tv_s = tv.map_or_else(
            || i18n::tr(lang, "Not listed").into(),
            |v| p.money(v as i64),
        );
        rows.push((i18n::tr(lang, "Transfer value").into(), tv_s));
        let r = self.player_profile.as_ref().map(|x| &x.row);
        let or_s = |v: Option<i64>, k, f| v.or_else(|| obj_map(obj, k)?.get(f)?.as_i64());
        let age = r.and_then(|r| r.age).or_else(|| obj.get("age")?.as_i64());
        let ca = or_s(r.map(|r| r.current_ability), "ability", "current");
        let pa = or_s(r.and_then(|r| r.potential_ability), "ability", "potential");
        let wage = or_s(r.and_then(|r| r.wage), "contract", "wage");
        let ce = obj_map(obj, "contract").and_then(|c| c.get("end")?.as_str());
        let end = r.and_then(|r| r.contract_end.as_deref()).or(ce);
        if let Some((lo, hi)) = estimate_market_value(age, ca, pa, wage, end, sy) {
            let est = format!("{} – {}", p.money(lo), p.money(hi));
            rows.push((i18n::tr(lang, "Est. value").into(), est));
        }
    }
}

fn tbl(s: (&'static str, f32, &[f32], usize), h: &[&str], rs: Vec<TblRow>, cx: &App) -> AnyElement {
    let (id, mw, ws, rf) = s;
    let (bd, mf) = (cx.theme().border, cx.theme().muted_foreground);
    let mk = |vs: Vec<String>, hi: Option<(usize, Hsla)>, hdr: bool| {
        let cs = vs.into_iter().zip(ws).enumerate().map(|(i, (t, &w))| {
            let c = ui::ellipsis(ui::text_xs(t));
            let c = c.when(w == 0., |c| c.flex_1().min_w(px(90.)));
            let c = c.when(w > 0., |c| c.w(px(w)).flex_shrink_0());
            let c = c.when(i >= rf, |c| c.text_right());
            let c = c.when(hdr, |c| c.text_color(mf));
            let col = hi.and_then(|(ci, c)| (ci == i).then_some(c));
            c.when_some(col, |c, x| c.font_weight(FW::SEMIBOLD).text_color(x))
        });
        row_b(bd).children(cs)
    };
    let hdr = mk(h.iter().map(|&x| x.into()).collect(), None, true);
    let rows = rs.into_iter().map(|(vals, hi)| mk(vals, hi, false));
    let t = v_flex().min_w(px(mw)).child(hdr).children(rows);
    div()
        .id(id)
        .w_full()
        .overflow_x_scroll()
        .child(t)
        .into_any_element()
}
fn fmt_money(a: i64, b: Option<i64>, p: &Preferences) -> String {
    if let Some(bv) = b {
        if a < 0 || bv < 0 {
            let (x, y) = (compact_money(a, p), compact_money(bv, p));
            return format!("{x}–{y}");
        }
    } else if a < 0 {
        return "unavailable".into();
    }
    let code = p.currency_code.trim();
    let ok = !code.is_empty() && p.money_scale.is_finite() && p.money_scale > 0.0;
    let sc = yn(ok, p.money_scale, 1.0);
    let mag = |v: i64| {
        let s = yn(ok, (v as f64 * sc).round(), v as f64);
        (s.is_finite() && s >= 0.0).then(|| {
            for (thr, u) in [(1e9, "B"), (1e6, "M")] {
                if s >= thr {
                    let t = format!("{:.1}", s / thr);
                    return format!("{}{u}", t.strip_suffix(".0").unwrap_or(&t));
                }
            }
            let k = format!("{}K", (s / 1e3).round() as i64);
            yn(s >= 1e3, k, group_thousands(s as i64))
        })
    };
    let sym = ok && code.chars().count() == 1;
    let tag = |x: &str| yn(sym, format!("{code}{x}"), x.into());
    let suf = yn(ok, format!(" {code}"), " raw".into());
    let body = match (mag(a), b.and_then(&mag)) {
        (Some(ma), None) if b.is_none() => tag(&ma),
        (Some(ma), Some(mb)) => format!("{}–{}", tag(&ma), tag(&mb)),
        _ if b.is_none() => return p.money(a),
        _ => return format!("{}–{}", p.money(a), p.money(b.unwrap())),
    };
    yn(sym, body.clone(), format!("{body}{suf}"))
}
pub(crate) fn compact_money(raw: i64, prefs: &Preferences) -> String {
    fmt_money(raw, None, prefs)
}
pub(crate) fn compact_money_range(low: i64, high: i64, prefs: &Preferences) -> String {
    fmt_money(low, Some(high), prefs)
}
pub(crate) fn percent_bar(icon: Glyph, label: &str, percent: u8, cx: &App) -> AnyElement {
    let (cl, t) = (percent.min(100), cx.theme());
    let lo = yn(cl >= 60, t.warning, t.danger);
    let col = readable(yn(cl >= 80, t.success, lo), cx);
    let ic = ui::small_icon(icon, col);
    let left = h_flex().gap_1().items_center().child(ic);
    let left = left.child(ui::muted_xs(label.to_owned(), cx));
    let pct = ui::bold_xs(format!("{cl}%")).text_color(col);
    let top = h_flex().items_center().justify_between().gap_1();
    let track = ui::bar_track(f32::from(cl) / 100.0, None, 5., col, cx);
    let el = v_flex().flex_1().min_w(px(120.)).gap_1();
    let el = el.children([top.children([left, pct]), h_flex().w_full().child(track)]);
    el.into_any_element()
}
pub(crate) fn foot_strength_label(rating: u64) -> &'static str {
    match rating {
        18..=u64::MAX => "Very Strong",
        15..=17 => "Strong",
        12..=14 => "Fairly Strong",
        9..=11 => "Reasonable",
        5..=8 => "Weak",
        _ => "Very Weak",
    }
}
fn format_clause_value(kind: &str, fs: &Obj, prefs: &Preferences) -> Option<String> {
    let pct = "percentage percent sell_on profit salary_drop wage_drop wage_rise salary_rise";
    let param = fs.get("parameter").and_then(|v| match v {
        Value::Number(n) => n.as_i64().filter(|&n| n != 0).map(|n| n.to_string()),
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        _ => None,
    });
    let norm = kind.trim().to_ascii_lowercase();
    let ext = norm.contains("extension") || norm.contains("years");
    let main = fs.get("value").and_then(Value::as_i64).map(|v| match () {
        _ if clause_is_monetary(kind) => prefs.money(v),
        _ if pct.split(' ').any(|k| norm.contains(k)) => format!("{v}%"),
        _ if ext => match prefs.language {
            Language::English => yn(v == 1, "1 yr".into(), format!("{v} yrs")),
            Language::Portuguese => yn(v == 1, "1 ano".into(), format!("{v} anos")),
        },
        _ => group_thousands(v),
    });
    match (main, param) {
        (Some(m), Some(p)) => Some(format!("{m} ({p})")),
        (a, b) => a.or(b),
    }
}
pub(crate) fn all_fields_table(json: &str, lang: Language, cx: &App) -> AnyElement {
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(json) else {
        return empty(
            i18n::tr(lang, "The archived record could not be decoded."),
            cx,
        );
    };
    let (bd, mf) = (cx.theme().border, cx.theme().muted_foreground);
    let rows = profile_fields(&obj).into_iter().map(|f| {
        let line = row_b(bd).gap_2().pl(px(12. * f.depth as f32)).items_start();
        let flbl = i18n::tr(lang, &f.label).to_owned();
        let (lbl, miss) = match f.value {
            FieldValue::Heading => return line.pt_2().child(ui::bold_xs(flbl)),
            FieldValue::Text(v) => (i18n::tr(lang, &v).to_owned(), false),
            FieldValue::Missing => ("—".into(), true),
        };
        let k = ui::text_xs(flbl).w(px(150.)).flex_shrink_0();
        let k = k.when(!miss, |d| d.text_color(mf));
        let v = flex_el(ui::text_xs(lbl)).text_right();
        let line = line.when(miss, |d| d.text_color(mf.opacity(0.6)));
        line.children([k, v])
    });
    v_flex().gap_0().children(rows).into_any_element()
}
#[cfg(test)]
fn push_value(items: &mut Rows, obj: &Obj, key: &str, label: &str) {
    push_value_in(items, obj, key, label, Language::English);
}
fn push_value_in(items: &mut Rows, obj: &Obj, key: &str, label: &str, lang: Language) {
    if let Some(val) = obj.get(key).and_then(|v| readable_value(v, lang)) {
        let k2 = ["kind", "squad_status"].contains(&key);
        if !(k2 && val.eq_ignore_ascii_case("unknown")) {
            let fmt = k2 || key == "transfer_value_state";
            let shown = if fmt {
                i18n::tr(lang, &crate::labels::label(&val)).to_owned()
            } else {
                val
            };
            items.push((label.into(), shown));
        }
    }
}
fn readable_value(v: &Value, lang: Language) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(i18n::tr(lang, yn(*b, "Yes", "No")).into()),
        Value::Array(vs) => {
            let ps: Vec<_> = vs.iter().filter_map(|x| readable_value(x, lang)).collect();
            (!ps.is_empty()).then(|| ps.join(", "))
        }
        _ => None,
    }
}
fn info_card(title: &str, sub: Option<&str>, vs: Rows, lang: Language, cx: &App) -> AnyElement {
    let (bd, is_e) = (cx.theme().border, vs.is_empty());
    let card = ui::border_card(cx).child(ui::title_sm(title.to_owned()));
    let card = card.children(sub.map(|s| ui::muted_xs(s.to_owned(), cx)));
    let rows = vs.into_iter().map(|(k, v)| {
        let kl = ui::muted_xs(k, cx).w(px(128.)).flex_shrink_0();
        let vr = flex_el(div()).text_right().text_sm().child(v);
        row_b(bd).gap_2().items_start().children([kl, vr])
    });
    let card = card.when(is_e, |c| {
        c.child(ui::muted_xs(i18n::tr(lang, "Not available"), cx))
    });
    card.children(rows).into_any_element()
}
fn pick_attrs(keys: &[&str], attrs: &Obj, lang: Language) -> Vec<(String, u64)> {
    let f = |&k| obj_u64(attrs, k).map(|r| (attr_display_label(k, lang), r));
    keys.iter().filter_map(f).collect()
}
fn intro(t: &str, d: &str, cx: &App) -> AnyElement {
    let (a, b) = (ui::title_sm(t.to_owned()), ui::muted_xs(d.to_owned(), cx));
    v_flex().gap_1().children([a, b]).into_any_element()
}
fn empty(msg: &str, cx: &App) -> AnyElement {
    let t = cx.theme();
    let d = div().p_4().rounded_md().bg(t.group_box).text_sm();
    let d = d.text_color(t.muted_foreground).child(msg.to_owned());
    d.into_any_element()
}
fn attribute_card(
    tl: &str,
    rs: Vec<(String, u64)>,
    cols: usize,
    gr: bool,
    lang: Language,
    cx: &App,
) -> AnyElement {
    let t = cx.theme();
    let (bd, fg_c, mf) = (t.border, t.foreground, t.muted_foreground);
    let cnt = ui::muted_xs(format!("{} {}", rs.len(), i18n::tr(lang, "ratings")), cx);
    let hdr = h2().justify_between();
    let hdr = hdr.children([ui::title_sm(tl.to_owned()), cnt]);
    let mut card = ui::border_card(cx).child(hdr);
    let bw = yn(cols == 1, 64., 38.);
    let tier = |c: Hsla, op| (readable(c, cx), c.opacity(op), readable(c, cx));
    for pair in rs.chunks(cols) {
        let mut row = h_flex().gap_3();
        for (lbl, val) in pair {
            let cl = (*val).min(20);
            let (fg, bg, bar_c) = match (gr, cl) {
                (false, _) => (fg_c, t.secondary, t.primary.opacity(0.6)),
                (true, 18..=20) => tier(t.warning, 0.20),
                (true, 15..=17) => tier(t.success, 0.16),
                (true, 11..=14) => tier(t.primary, 0.14),
                (true, 6..=10) => (fg_c, t.secondary, mf.opacity(0.65)),
                _ => (mf, t.muted, mf.opacity(0.35)),
            };
            let tc = yn(gr && cl >= 15, fg_c, mf);
            let name = ui::ellipsis(flex_el(ui::text_xs(lbl.clone()))).text_color(tc);
            let bar = ui::bar_track(cl as f32 / 20.0, Some(bw), 4., bar_c, cx);
            let bg_el = ui::bold_xs(val.to_string()).w(px(26.)).py_0p5();
            let badge = bg_el.rounded_sm().bg(bg).text_center().text_color(fg);
            let right = h_flex().gap_1p5().items_center().flex_shrink_0();
            let cell = flex_el(row_b(bd)).items_center().justify_between();
            row = row.child(cell.children([name, right.children([bar, badge])]));
        }
        row = row.when(cols == 2 && pair.len() == 1, |r| r.child(flex_el(div())));
        card = card.child(row);
    }
    card.into_any_element()
}
pub(crate) fn readable(mut c: Hsla, cx: &App) -> Hsla {
    c.l = yn(cx.theme().is_dark(), c.l.max(0.68), c.l.min(0.36));
    c.a = 1.;
    c
}

#[cfg(test)]
fn format_integer(number: u64) -> String {
    let text = number.to_string();
    let mut out = String::with_capacity(text.len() + text.len() / 3);
    for (i, d) in text.bytes().enumerate() {
        if i > 0 && (text.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(char::from(d));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

    #[test]
    fn familiar_attributes_have_their_football_manager_categories() {
        let from = |label: &str| {
            ATTRIBUTE_GROUPS
                .iter()
                .find(|group| group.keys.contains(&label))
                .map(|group| group.label)
        };
        assert_eq!(from("long_shots"), Some("Technical"));
        assert_eq!(from("composure"), Some("Mental"));
        assert_eq!(from("natural_fitness"), Some("Physical"));
        assert_eq!(from("one_on_ones"), Some("Goalkeeping"));
        assert_eq!(from("penalty_taking"), Some("Set Pieces"));
        assert_eq!(from("injury_proneness"), None);
    }

    #[test]
    fn info_labels_preserve_proper_names_and_empty_fields_stay_hidden() {
        let values: Map<String, Value> = serde_json::from_str(
            r#"{"club_name":"FC de la Cruz","squad_status":"important_player","nation_id":null,"second_nation_ids":[1,44]}"#,
        ).unwrap();
        let mut rows = Vec::new();
        push_value(&mut rows, &values, "club_name", "Club");
        push_value(&mut rows, &values, "squad_status", "Status");
        push_value(&mut rows, &values, "nation_id", "Nation");
        push_value(&mut rows, &values, "second_nation_ids", "Other nations");
        assert_eq!(
            rows,
            [
                ("Club".into(), "FC de la Cruz".into()),
                ("Status".into(), "Important Player".into()),
                ("Other nations".into(), "1, 44".into())
            ]
        );
        assert_eq!(format_integer(12_000_000), "12 000 000");
        assert_eq!(format_integer(0), "0");
    }

    #[test]
    fn foot_strength_tiers_and_clause_formatting_match_fm_conventions() {
        assert_eq!(foot_strength_label(20), "Very Strong");
        assert_eq!(foot_strength_label(18), "Very Strong");
        assert_eq!(foot_strength_label(15), "Strong");
        assert_eq!(foot_strength_label(12), "Fairly Strong");
        assert_eq!(foot_strength_label(9), "Reasonable");
        assert_eq!(foot_strength_label(5), "Weak");
        assert_eq!(foot_strength_label(2), "Very Weak");

        let prefs = Preferences {
            currency_code: String::from("€"),
            ..Preferences::default()
        };
        assert_eq!(compact_money(15_500_000, &prefs), "€15.5M");
        assert_eq!(compact_money(20_000_000, &prefs), "€20M");
        assert_eq!(compact_money(450_000, &prefs), "€450K");
        assert_eq!(
            compact_money_range(10_000_000, 14_500_000, &prefs),
            "€10M–€14.5M"
        );
        assert_eq!(
            compact_money_range(12_000, 17_000, &Preferences::default()),
            "12K–17K raw"
        );
        let code_prefs = Preferences {
            currency_code: String::from("EUR"),
            ..Preferences::default()
        };
        assert_eq!(
            compact_money_range(12_000, 17_000, &code_prefs),
            "12K–17K EUR"
        );

        let monetary: Map<String, Value> =
            serde_json::from_str(r#"{"kind":"minimum_fee_release","value":50000000}"#).unwrap();
        assert_eq!(
            format_clause_value("minimum_fee_release", &monetary, &prefs).as_deref(),
            Some("€50,000,000")
        );
        let pct: Map<String, Value> =
            serde_json::from_str(r#"{"kind":"top_division_relegation_salary_drop","value":25}"#)
                .unwrap();
        assert_eq!(
            format_clause_value("top_division_relegation_salary_drop", &pct, &prefs).as_deref(),
            Some("25%")
        );
        let ext: Map<String, Value> =
            serde_json::from_str(r#"{"kind":"optional_extension_by_club","value":2}"#).unwrap();
        assert_eq!(
            format_clause_value("optional_extension_by_club", &ext, &prefs).as_deref(),
            Some("2 yrs")
        );
    }

    #[test]
    fn portuguese_profile_section_labels_avoid_ambiguous_collisions() {
        // Physical "balance" must translate to Equilíbrio (not financial Saldo).
        assert_eq!(
            attr_display_label("balance", Language::Portuguese),
            "Equilíbrio"
        );
        assert_eq!(attr_display_label("balance", Language::English), "Balance");
        assert_eq!(
            attr_display_label("finishing", Language::Portuguese),
            "Finalização"
        );
        assert_eq!(
            attr_display_label("one_on_ones", Language::Portuguese),
            "Um Para Um"
        );

        // Reputation "Home" must translate to Nacional (not navigation Início).
        assert_eq!(rep_display_label("Home", Language::Portuguese), "Nacional");
        assert_eq!(rep_display_label("Current", Language::Portuguese), "Atual");
        assert_eq!(rep_display_label("World", Language::Portuguese), "Mundial");

        assert_eq!(
            clause_label_in("minimum_fee_release", None, Language::Portuguese),
            "Cláusula de Rescisão Mínima"
        );
        assert_eq!(
            clause_label_in("unknown", Some(9), Language::Portuguese),
            "Cláusula Especial (#9)"
        );

        let pt_prefs = Preferences {
            language: Language::Portuguese,
            ..Preferences::default()
        };
        let ext: Map<String, Value> =
            serde_json::from_str(r#"{"kind":"optional_extension_by_club","value":2}"#).unwrap();
        assert_eq!(
            format_clause_value("optional_extension_by_club", &ext, &pt_prefs).as_deref(),
            Some("2 anos")
        );
        let values: Map<String, Value> =
            serde_json::from_str(r#"{"squad_status":"important_player","on_loan":true}"#).unwrap();
        let mut rows = Vec::new();
        push_value_in(
            &mut rows,
            &values,
            "squad_status",
            "Estatuto no plantel",
            Language::Portuguese,
        );
        push_value_in(
            &mut rows,
            &values,
            "on_loan",
            "Emprestado",
            Language::Portuguese,
        );
        assert_eq!(
            rows,
            [
                ("Estatuto no plantel".into(), "Jogador Importante".into()),
                ("Emprestado".into(), "Sim".into()),
            ]
        );
    }
}
