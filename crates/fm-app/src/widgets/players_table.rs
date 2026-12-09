//! Virtualized players table delegate with zero-allocation column sorting and exact width sizing.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use fm_store::PlayerRow;
use gpui::{App, ClickEvent, Context, IntoElement, SharedString, Window, div, prelude::*, px};
use gpui_component::ActiveTheme as _;
use gpui_component::table::{Column, TableDelegate, TableState};

use crate::app::player_profile_data;
use crate::filters::PlayerView;
use crate::graphics::{self, Graphics};
use crate::i18n::{self, Language};
use crate::panes::Sort;
use crate::panes::sort::{self, SortKey};
use crate::preferences::{self, Preferences};
#[cfg(test)]
use crate::table_width;
use crate::table_width as tw;

const ROW_HEIGHT: gpui::Rems = gpui::Rems(2.5);
const STAR_W: f32 = 20.;
const ART_SZ: f32 = 30.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayerColumn {
    Name,
    Club,
    Position,
    Age,
    Ca,
    Pa,
    Nationality,
    Wage,
    Value,
    EstValue,
    ContractEnd,
    BestRole,
}

type C = PlayerColumn;
const BASE_COLS: [C; 6] = [C::Name, C::Club, C::Position, C::Age, C::Ca, C::Pa];
const OPT_COLS: [C; 6] = [
    C::Nationality,
    C::Wage,
    C::Value,
    C::EstValue,
    C::ContractEnd,
    C::BestRole,
];

impl PlayerColumn {
    fn from_optional_key(key: &str) -> Option<Self> {
        OPT_COLS.into_iter().find(|c| c.spec().0 == key)
    }
    /// `(key, header, right_aligned, optional: Some((slot, min_w, max_w)))`
    fn spec(self) -> (&'static str, &'static str, bool, Option<(usize, f32, f32)>) {
        match self {
            Self::Name => ("name", "Name", false, None),
            Self::Club => ("club", "Club", false, None),
            Self::Position => ("positions", "Position", false, None),
            Self::Age => ("age", "Age", true, None),
            Self::Ca => ("ca", "CA", true, None),
            Self::Pa => ("pa", "PA", true, None),
            Self::Nationality => ("nationality", "Nationality", false, Some((0, 96., 130.))),
            Self::Wage => ("wage", "Wage", true, Some((1, 105., 180.))),
            Self::Value => ("value", "Value", true, Some((2, 110., 180.))),
            Self::EstValue => ("est_value", "Est. Value", true, Some((3, 120., 170.))),
            Self::ContractEnd => ("contract_end", "Contract", true, Some((4, 105., 150.))),
            Self::BestRole => ("best_role", "Best Role", false, Some((5, 96., 110.))),
        }
    }
}

pub fn optional_column_label(key: &str) -> &'static str {
    PlayerColumn::from_optional_key(key).map_or("Column", |c| c.spec().1)
}
fn compact_number(v: f64) -> String {
    for (div, suf) in [(1e9, "B"), (1e6, "M"), (1e3, "K")] {
        if v >= div {
            let r = ((v / div) * 10.0).round() / 10.0;
            let whole = (r - r.round()).abs() < 0.05;
            return if whole {
                format!("{}{suf}", r.round() as i64)
            } else {
                format!("{r:.1}{suf}")
            };
        }
    }
    format!("{}", v.round() as i64)
}
fn compact_money_range(prefs: &Preferences, low: i64, high: i64) -> String {
    let code = prefs.currency_code.trim();
    let has = !code.is_empty() && prefs.money_scale.is_finite() && prefs.money_scale > 0.0;
    let s = if has { prefs.money_scale } else { 1.0 };
    let lo = compact_number(low.max(0) as f64 * s);
    let hi = compact_number(high.max(0) as f64 * s);
    if !has {
        format!("{lo}–{hi} raw")
    } else if code.chars().count() == 1 {
        format!("{code}{lo}–{code}{hi}")
    } else {
        format!("{lo}–{hi} {code}")
    }
}
fn best_role(row: &PlayerRow, lang: Language) -> Option<String> {
    const ROLES: &str = "GK=Goalkeeper|SW=Sweeper|DC=Central Defender|DL=Left Back|DR=Right Back|WBL=Left Wing-Back|WBR=Right Wing-Back|DM=Defensive Midfielder|MC=Central Midfielder|ML=Left Midfielder|MR=Right Midfielder|AMC=Attacking Midfielder|AML=Left Winger|AMR=Right Winger|ST=Striker|STC=Striker";
    let best = row.position_ratings.iter().max_by_key(|(_, r)| *r);
    let top = best
        .map(|(c, _)| c.as_str())
        .or_else(|| row.positions.first().map(String::as_str))?;
    let top = top.trim();
    if top.is_empty() {
        return None;
    }
    let norm: String = top
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let hit = ROLES
        .split('|')
        .filter_map(|p| p.split_once('='))
        .find(|&(k, _)| k == norm);
    Some(hit.map_or(top, |(_, v)| i18n::tr(lang, v)).to_owned())
}

pub struct PlayerTable {
    players: Rc<Vec<PlayerView>>,
    filtered: Rc<Vec<u32>>,
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    highlight_club_uid: Option<u32>,
    nations: Rc<HashMap<i64, String>>,
    preferences: Preferences,
    save_year: Option<i32>,
    column_kinds: Vec<PlayerColumn>,
    columns: Vec<Column>,
    natural: Vec<f32>,
    grow: usize,
    fitted_to: f32,
    resized: bool,
    sort: Sort,
    selected_uid: Option<i64>,
    draws_selection: bool,
    shortlisted: Rc<HashSet<i64>>,
    on_star: Option<StarHandler>,
}

pub type StarHandler = Rc<dyn Fn(i64, &mut Window, &mut App)>;
type Cx<'a> = Context<'a, PlayerTableState>;

impl PlayerTable {
    pub fn new(
        players: Rc<Vec<PlayerView>>,
        visible: Rc<Vec<u32>>,
        graphics: Rc<Graphics>,
        avail: f32,
        highlight_club_uid: Option<u32>,
    ) -> Self {
        let mut t = Self {
            players,
            graphics,
            highlight_club_uid,
            filtered: visible.clone(),
            visible,
            nations: Rc::default(),
            preferences: Preferences::default(),
            save_year: None,
            column_kinds: BASE_COLS.to_vec(),
            columns: Vec::new(),
            natural: Vec::new(),
            grow: 1,
            fitted_to: avail,
            resized: false,
            sort: Sort::default(),
            selected_uid: None,
            draws_selection: false,
            shortlisted: Rc::default(),
            on_star: None,
        };
        t.rebuild_columns(avail);
        t
    }
    pub fn with_columns(
        mut self,
        enabled: &[String],
        nations: Rc<HashMap<i64, String>>,
        prefs: Preferences,
        save_year: Option<i32>,
    ) -> Self {
        (self.nations, self.preferences, self.save_year) = (nations, prefs, save_year);
        self.apply_columns(enabled);
        self
    }
    #[allow(dead_code)]
    pub fn sync_preferences(
        &mut self,
        prefs: Preferences,
        nations: Rc<HashMap<i64, String>>,
        save_year: Option<i32>,
    ) {
        let enabled = prefs.player_columns.clone();
        (self.nations, self.preferences, self.save_year) = (nations, prefs, save_year);
        self.apply_columns(&enabled);
    }
    pub fn set_language(&mut self, lang: Language) {
        if self.preferences.language == lang {
            return;
        }
        self.preferences.language = lang;
        if self.resized {
            for (col, &kind) in self.columns.iter_mut().zip(&self.column_kinds) {
                col.name = i18n::tr(lang, kind.spec().1).into();
            }
        } else {
            self.rebuild_columns(self.fitted_to);
        }
    }
    fn apply_columns(&mut self, enabled: &[String]) {
        let prev = self
            .sort
            .column()
            .and_then(|i| self.column_kinds.get(i).copied());
        let desc = self.sort.is_descending();
        let mut kinds = BASE_COLS.to_vec();
        for &k in preferences::OPTIONAL_PLAYER_COLUMNS {
            if enabled.iter().any(|e| e == k)
                && let Some(c) = PlayerColumn::from_optional_key(k)
            {
                kinds.push(c);
            }
        }
        self.resized &= kinds == self.column_kinds;
        self.column_kinds = kinds;
        let idx = prev.and_then(|k| self.column_kinds.iter().position(|c| *c == k));
        self.sort = idx.map_or(Sort::default(), |i| {
            let a = Sort::default().cycle(i);
            if desc { a.cycle(i) } else { a }
        });
        self.rebuild_columns(self.fitted_to);
        self.visible = self.sorted();
    }
    fn opt_text(&self, kind: PlayerColumn, r: &PlayerRow) -> Option<String> {
        match kind {
            C::Nationality => r.nation_id.map(|id| self.nation_text(id)),
            C::Wage => r.wage.filter(|&w| w >= 0).map(|w| self.preferences.wage(w)),
            C::Value => r
                .transfer_value
                .filter(|&v| v > 0)
                .map(|v| self.preferences.money(v)),
            C::EstValue => {
                let (lo, hi) = self.est_value(r)?;
                Some(compact_money_range(&self.preferences, lo, hi))
            }
            C::ContractEnd => {
                let s = r.contract_end.as_deref()?.trim();
                (!s.is_empty()).then(|| self.preferences.game_date_text(s))
            }
            C::BestRole => best_role(r, self.preferences.language),
            _ => None,
        }
    }
    fn rebuild_columns(&mut self, avail: f32) {
        let lang = self.preferences.language;
        let no_club = i18n::tr(lang, "no club");
        let name_max = if avail.is_finite() {
            (avail - 150.).clamp(160., 220.)
        } else {
            160.
        };
        let (ncap, ccap, pcap) = (name_max - (ART_SZ + 8. + STAR_W + 8.) - 24., 138., 72.);
        let (mut on, mut oc, mut op) = (0_f32, 0_f32, 0_f32);
        for &ix in self.filtered.iter() {
            let Some(p) = self.players.get(ix as usize) else {
                continue;
            };
            let r = &p.row;
            if on < ncap {
                on = on.max(tw::text_width(&r.name));
            }
            if oc < ccap {
                oc = oc.max(tw::text_width(r.club.as_deref().unwrap_or(no_club)));
            }
            if op < pcap {
                let sum: f32 = r.positions.iter().map(|p| tw::text_width(p)).sum();
                op = op.max(sum + r.positions.len().saturating_sub(1) as f32 * 12.);
            }
            if on >= ncap && oc >= ccap && op >= pcap {
                break;
            }
        }
        let mut opt = [0_f32; 6];
        if self.column_kinds.len() > BASE_COLS.len() {
            for &ix in self.filtered.iter().take(2_000) {
                let Some(p) = self.players.get(ix as usize) else {
                    continue;
                };
                for &k in &self.column_kinds[BASE_COLS.len()..] {
                    if let (Some((slot, _, _)), Some(t)) = (k.spec().3, self.opt_text(k, &p.row)) {
                        opt[slot] = opt[slot].max(tw::text_width(&t));
                    }
                }
            }
        }
        let fit_col = |&k: &C| match k {
            C::Name => tw::fit(
                on,
                i18n::tr(lang, "Name"),
                ART_SZ + 8. + STAR_W + 8.,
                160.,
                name_max,
            ),
            C::Club => tw::fit(oc, i18n::tr(lang, "Club"), ART_SZ + 8., 140., 200.),
            C::Position => tw::fit(op, i18n::tr(lang, "Position"), 0., 76., 96.),
            C::Age | C::Ca | C::Pa => 64.,
            _ => {
                let (_, hdr, _, opt_s) = k.spec();
                let (s, mn, mx) = opt_s.unwrap();
                tw::fit(opt[s], i18n::tr(lang, hdr), 0., mn, mx)
            }
        };
        let natural: Vec<f32> = self.column_kinds.iter().map(fit_col).collect();
        let widths = tw::fill(&natural, 1, avail);
        let mk = |(&k, &w): (&C, &f32)| {
            let (key, hdr, right, _) = k.spec();
            let col = Column::new(key, i18n::tr(lang, hdr)).width(px(w));
            let col = if k == C::Name { col.fixed_left() } else { col };
            if right { col.text_right() } else { col }
        };
        self.columns = self.column_kinds.iter().zip(&widths).map(mk).collect();
        (self.natural, self.grow, self.fitted_to) = (natural, 1, avail);
    }
    fn est_value(&self, r: &PlayerRow) -> Option<(i64, i64)> {
        let (ca, ce) = (Some(r.current_ability), r.contract_end.as_deref());
        player_profile_data::estimate_market_value(
            r.age,
            ca,
            r.potential_ability,
            r.wage,
            ce,
            self.save_year,
        )
    }
    pub fn fit_to(&mut self, avail: f32) -> bool {
        if self.resized || (avail - self.fitted_to).abs() < 1. {
            return false;
        }
        self.fitted_to = avail;
        let ws = tw::fill(&self.natural, self.grow, avail);
        self.columns
            .iter_mut()
            .zip(ws)
            .for_each(|(c, w)| c.width = px(w));
        true
    }
    pub fn resized_by_hand(&mut self) {
        self.resized = true;
    }
    #[allow(dead_code)]
    pub fn visible_order(&self) -> &[u32] {
        &self.visible
    }
    pub fn select_uid(&mut self, uid: i64) {
        (self.selected_uid, self.draws_selection) = (Some(uid), false);
    }
    #[cfg(test)]
    pub fn selected_uid(&self) -> Option<i64> {
        self.selected_uid
    }
    #[cfg(test)]
    pub fn selected_row(&self) -> Option<usize> {
        let uid = self.selected_uid?;
        let hit = |&i: &u32| {
            self.players
                .get(i as usize)
                .is_some_and(|p| p.row.uid == uid)
        };
        self.visible.iter().position(hit)
    }
    pub fn show(&mut self, visible: Rc<Vec<u32>>) {
        self.filtered = visible;
        self.visible = self.sorted();
    }
    pub fn set_graphics(&mut self, graphics: Rc<Graphics>) {
        self.graphics = graphics;
    }
    #[cfg(test)]
    pub fn is_starred_row(&self, row: usize) -> bool {
        self.row_at(row)
            .is_some_and(|(_, p)| self.shortlisted.contains(&p.uid))
    }
    pub fn set_shortlisted(&mut self, shortlisted: Rc<HashSet<i64>>) {
        self.shortlisted = shortlisted;
    }
    pub fn set_on_star(&mut self, on_star: StarHandler) {
        self.on_star = Some(on_star);
    }
    pub fn set_highlight_club(&mut self, uid: Option<u32>) {
        self.highlight_club_uid = uid;
    }
    pub fn row_at(&self, row: usize) -> Option<(usize, &PlayerRow)> {
        let ix = *self.visible.get(row)? as usize;
        self.players.get(ix).map(|p| (ix, &p.row))
    }
    fn is_my_club(&self, row: usize) -> bool {
        let cid = self.highlight_club_uid.map(i64::from);
        cid.is_some() && self.row_at(row).is_some_and(|(_, p)| p.club_uid == cid)
    }
    pub fn overflows(&self, avail: f32) -> bool {
        let tot: f32 = self.columns.iter().map(|c| f32::from(c.width)).sum();
        tot > avail - tw::TRAILING_GUTTER + 0.5
    }
    pub(crate) fn sort_by(&mut self, col: usize) {
        self.sort = self.sort.cycle(col);
        self.visible = self.sorted();
    }
    fn sorted(&self) -> Rc<Vec<u32>> {
        let Some(&kind) = self.sort.column().and_then(|c| self.column_kinds.get(c)) else {
            return self.filtered.clone();
        };
        let (f, s, ps) = (self.filtered.as_slice(), self.sort, &self.players);
        let ord = match kind {
            C::Name => {
                sort::order_by_str_ref(f, s, |i| ps.get(i).map_or("", |p| p.name_key.trim()))
            }
            C::Club => {
                sort::order_by_str_ref(f, s, |i| ps.get(i).map_or("", |p| p.club_key.trim()))
            }
            C::Age => sort::order_by_i64(f, s, |i| ps.get(i)?.row.age),
            C::Ca => sort::order_by_i64(f, s, |i| Some(ps.get(i)?.row.current_ability)),
            C::Pa => sort::order_by_i64(f, s, |i| ps.get(i)?.row.potential_ability),
            C::Wage => sort::order_by_i64(f, s, |i| ps.get(i)?.row.wage.filter(|&w| w >= 0)),
            C::Value => {
                sort::order_by_i64(f, s, |i| ps.get(i)?.row.transfer_value.filter(|&v| v > 0))
            }
            C::EstValue => sort::order_by_i64(f, s, |i| {
                self.est_value(&ps.get(i)?.row)
                    .map(|(l, h)| l + (h - l) / 2)
            }),
            _ => sort::order_by_keys(f, Some(s), |i, col| self.sort_key(i as u32, col)),
        };
        Rc::new(ord)
    }
    fn nation_text(&self, id: i64) -> String {
        self.nations
            .get(&id)
            .cloned()
            .unwrap_or_else(|| id.to_string())
    }
    fn sort_key(&self, index: u32, col: usize) -> SortKey {
        let (Some(p), Some(&kind)) = (self.players.get(index as usize), self.column_kinds.get(col))
        else {
            return SortKey::Missing;
        };
        let r = &p.row;
        let t = match kind {
            C::Position => (!r.positions.is_empty()).then(|| r.positions.join(", ")),
            C::Nationality => r.nation_id.map(|id| self.nation_text(id)),
            C::ContractEnd => {
                let s = r.contract_end.as_deref().map(str::trim).unwrap_or("");
                (!s.is_empty()).then(|| s.to_owned())
            }
            C::BestRole => best_role(r, self.preferences.language),
            _ => None,
        };
        t.map_or(SortKey::Missing, SortKey::Text)
    }
    fn cell(&self, row: usize, col: usize) -> (SharedString, bool) {
        let (Some((_, r)), Some(&kind)) = (self.row_at(row), self.column_kinds.get(col)) else {
            return (SharedString::default(), true);
        };
        let opt = |v: Option<String>| v.map_or_else(|| ("—".into(), true), |s| (s.into(), false));
        match kind {
            C::Name => opt((!r.name.trim().is_empty()).then(|| r.name.clone())),
            C::Club => match r.club.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                Some(c) => (c.to_owned().into(), false),
                None => (i18n::tr(self.preferences.language, "no club").into(), true),
            },
            C::Position => opt((!r.positions.is_empty()).then(|| r.positions.join(", "))),
            C::Age => opt(r.age.map(|a| a.to_string())),
            C::Ca => (r.current_ability.to_string().into(), false),
            C::Pa => opt(r.potential_ability.map(|p| p.to_string())),
            _ => opt(self.opt_text(kind, r)),
        }
    }
}

impl TableDelegate for PlayerTable {
    fn columns_count(&self, _: &App) -> usize {
        self.columns.len()
    }
    fn rows_count(&self, _: &App) -> usize {
        self.visible.len()
    }
    fn column(&self, col: usize, _: &App) -> &Column {
        &self.columns[col]
    }
    fn render_tr(
        &mut self,
        r: usize,
        _: &mut Window,
        cx: &mut Cx<'_>,
    ) -> gpui::Stateful<gpui::Div> {
        let uid = self.row_at(r).map(|(_, p)| p.uid);
        let sel = self.draws_selection && self.selected_uid.is_some() && self.selected_uid == uid;
        let th = cx.theme();
        let (ev, ok, act) = (th.table_even, th.success, th.table_active);
        let el = div().id(("row", r)).relative().h(ROW_HEIGHT);
        let el = el
            .cursor_pointer()
            .debug_selector(move || format!("player-row-{r}"));
        let el = el.when(r % 2 == 1, |l| l.bg(ev));
        let el = el.when(self.is_my_club(r), |el| {
            let bar = div().absolute().left_0().top_0().bottom_0();
            let bar = bar.w(px(3.)).bg(ok.opacity(0.7));
            el.bg(ok.opacity(0.08)).child(bar)
        });
        el.when(sel, |el| el.bg(act))
    }
    fn render_header(&mut self, _: &mut Window, _: &mut Cx<'_>) -> gpui::Stateful<gpui::Div> {
        div().id("header").h(ROW_HEIGHT)
    }
    fn render_th(&mut self, col: usize, _: &mut Window, cx: &mut Cx<'_>) -> impl IntoElement {
        let heading = self.sort.heading(col, &self.columns[col].name);
        let key = self.columns[col].key.clone();
        let el = div()
            .id(("player-sort", col))
            .size_full()
            .overflow_hidden()
            .line_clamp(1)
            .text_ellipsis();
        let el = el
            .cursor_pointer()
            .debug_selector(move || format!("sort-{key}"));
        let on_clk = cx.listener(move |st, _: &ClickEvent, _, cx| {
            st.delegate_mut().sort_by(col);
            reordered(st, cx);
            cx.stop_propagation();
            cx.notify();
        });
        el.on_click(on_clk).child(heading)
    }
    fn render_td(
        &mut self,
        r: usize,
        col: usize,
        _: &mut Window,
        cx: &mut Cx<'_>,
    ) -> impl IntoElement {
        let (text, muted) = self.cell(r, col);
        let Some((_, p)) = self.row_at(r) else {
            return div().child(text).into_any_element();
        };
        let kind = self.column_kinds.get(col).copied();
        let th = cx.theme();
        let (bg, fg, warn, ok) = (th.muted, th.muted_foreground, th.warning, th.success);
        let portrait = match kind {
            Some(C::Name) => {
                let face = self.graphics.player_portrait(p);
                Some(graphics::picture(face, &p.name, ART_SZ, bg, fg))
            }
            Some(C::Club) if p.club_uid.is_some() && p.club.is_some() => {
                let icon = p.club_uid.and_then(|u| self.graphics.club_icon(u));
                let cn = p.club.as_deref().unwrap_or("");
                Some(graphics::crest(icon, cn, ART_SZ, bg, fg))
            }
            _ => None,
        };
        let Some(portrait) = portrait else {
            let el = div()
                .overflow_hidden()
                .line_clamp(1)
                .text_ellipsis()
                .when(muted, |c| c.text_color(fg));
            return el.child(text).into_any_element();
        };
        let star = (kind == Some(C::Name)).then(|| {
            let (uid, starred) = (p.uid, self.shortlisted.contains(&p.uid));
            let on_star = self.on_star.clone();
            let col = if starred { warn } else { fg.opacity(0.6) };
            let el = div().id(("player-star", r)).w(px(STAR_W)).flex_shrink_0();
            let el = el.debug_selector(move || format!("player-star-{r}"));
            let el = el.text_center().cursor_pointer().text_color(col);
            let el =
                el.hover(move |s| s.text_color(warn))
                    .child(if starred { "★" } else { "☆" });
            el.on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    if let Some(f) = &on_star {
                        f(uid, w, cx);
                    }
                })
        });
        let lbl = div()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .line_clamp(1)
            .text_ellipsis();
        let lbl = lbl.when(muted, |c| c.text_color(fg)).child(text);
        let dot = div().size(px(6.)).flex_shrink_0().rounded_full().bg(ok);
        let row = div().w_full().min_w(px(0.)).flex().items_center().gap_2();
        let row = row.children(star).child(portrait);
        let my = kind == Some(C::Name) && self.is_my_club(r);
        row.when(my, |c| c.child(dot)).child(lbl).into_any_element()
    }
    fn render_empty(&mut self, _: &mut Window, cx: &mut Cx<'_>) -> impl IntoElement {
        let m = i18n::tr(
            self.preferences.language,
            if self.players.is_empty() {
                "The snapshot holds no player rows."
            } else {
                "No players match these filters."
            },
        );
        let fg = cx.theme().muted_foreground;
        let el = div().size_full().flex().items_center().justify_center();
        el.text_sm().text_color(fg).child(m).into_any_element()
    }
}

fn wrap_state(t: PlayerTable, w: &mut Window, cx: &mut Cx<'_>) -> PlayerTableState {
    TableState::new(t, w, cx).sortable(false).col_movable(false)
}
#[cfg_attr(not(test), allow(dead_code))]
pub fn state(
    players: Rc<Vec<PlayerView>>,
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    av: f32,
    highlight: Option<u32>,
    w: &mut Window,
    cx: &mut Cx<'_>,
) -> PlayerTableState {
    let t = PlayerTable::new(players, visible, graphics, av, highlight);
    wrap_state(t, w, cx)
}
#[allow(clippy::too_many_arguments)]
pub fn state_with_columns(
    players: Rc<Vec<PlayerView>>,
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    av: f32,
    highlight: Option<u32>,
    enabled: &[String],
    nations: Rc<HashMap<i64, String>>,
    prefs: Preferences,
    save_year: Option<i32>,
    w: &mut Window,
    cx: &mut Cx<'_>,
) -> PlayerTableState {
    let t = PlayerTable::new(players, visible, graphics, av, highlight);
    wrap_state(t.with_columns(enabled, nations, prefs, save_year), w, cx)
}
pub fn show_rows(st: &mut PlayerTableState, vis: Rc<Vec<u32>>, cx: &mut Cx<'_>) {
    let same = st.delegate().filtered == vis;
    st.delegate_mut().show(vis);
    if !same {
        reordered(st, cx);
    }
    cx.notify();
}
fn reordered(st: &mut PlayerTableState, cx: &mut Cx<'_>) {
    let _ = st.selected_row().is_some().then(|| st.clear_selection(cx));
    let d = st.delegate_mut();
    d.draws_selection = d.selected_uid.is_some();
    st.scroll_to_row(0, cx);
}
#[allow(dead_code)]
pub fn count_label(vis: usize, tot: usize) -> String {
    count_label_in(vis, tot, Language::English)
}
pub fn count_label_in(vis: usize, tot: usize, lang: Language) -> String {
    match (lang, vis == tot) {
        (Language::English, true) => format!("{tot} players"),
        (Language::English, false) => format!("{vis} of {tot} players"),
        (Language::Portuguese, true) => format!("{tot} jogadores"),
        (Language::Portuguese, false) => format!("{vis} de {tot} jogadores"),
    }
}

pub type PlayerTableState = TableState<PlayerTable>;

#[cfg(test)]
mod tests {
    use super::*;
    use fm_store::PlayerRow;

    fn player(name: &str, age: Option<i64>, club: Option<&str>) -> PlayerView {
        PlayerView::new(PlayerRow {
            uid: 1,
            unique_id: None,
            name: String::from(name),
            club_uid: None,
            club: club.map(String::from),
            club_gender: None,
            nation_id: None,
            age,
            current_ability: 100,
            potential_ability: None,
            wage: None,
            contract_end: None,
            transfer_value: None,
            positions: Vec::new(),
            position_ratings: Vec::new(),
        })
    }

    /// Rows 0, 1 and 2 in the order the catalog emitted them.
    fn roster() -> PlayerTable {
        let players = vec![
            player("Ada", Some(30), Some("Zeta FC")),
            player("Bo", None, None),
            player("Cy", Some(9), Some("alpha United")),
        ];
        PlayerTable::new(
            Rc::new(players),
            Rc::new(vec![0, 1, 2]),
            Rc::new(Graphics::default()),
            1200.,
            None,
        )
    }

    fn names(table: &PlayerTable) -> Vec<String> {
        (0..table.visible.len())
            .map(|row| table.cell(row, 0).0.to_string())
            .collect()
    }

    #[test]
    fn the_age_column_orders_as_numbers_and_an_absent_age_comes_last() {
        let mut table = roster();
        table.sort_by(3);
        assert_eq!(names(&table), ["Cy", "Ada", "Bo"]);
        table.sort_by(3);
        assert_eq!(names(&table), ["Ada", "Cy", "Bo"]);
        table.sort_by(3);
        assert_eq!(names(&table), ["Ada", "Bo", "Cy"], "the table's own order");
    }

    #[test]
    fn the_club_column_orders_by_name_and_the_clubless_rows_come_last() {
        let mut table = roster();
        table.sort_by(1);
        assert_eq!(names(&table), ["Cy", "Ada", "Bo"]);
        assert_eq!(
            table.cell(2, 1).0.to_string(),
            "no club",
            "the clubless row lost the words its cell writes"
        );
    }

    #[test]
    fn my_club_highlight_matches_uid_and_follows_filtered_sorted_rows() {
        let mut home = player("Ada", Some(28), Some("SL Benfica"));
        home.row.club_uid = Some(1487);
        let mut other = player("Bo", Some(23), Some("SL Benfica"));
        // Deliberately the same display name: membership must not come from strings.
        other.row.club_uid = Some(9000);
        let mut youth = player("Cy", Some(18), Some("Benfica B"));
        youth.row.club_uid = Some(1487);
        let mut table = PlayerTable::new(
            Rc::new(vec![home, other, youth]),
            Rc::new(vec![0, 1, 2]),
            Rc::new(Graphics::default()),
            1000.,
            None,
        );
        assert!(!(0..3).any(|row| table.is_my_club(row)));
        table.set_highlight_club(Some(1487));
        assert!(table.is_my_club(0));
        assert!(!table.is_my_club(1));
        assert!(
            table.is_my_club(2),
            "the youth team belongs to the same club"
        );

        // A filter retains rows 2 and 1 in a new order; the highlight follows the
        // underlying player, not the row index or its text.
        table.show(Rc::new(vec![2, 1]));
        assert!(table.is_my_club(0));
        assert!(!table.is_my_club(1));
        table.sort_by(0);
        assert!(!table.is_my_club(0));
        assert!(table.is_my_club(1));
        table.set_highlight_club(None);
        assert!(!(0..2).any(|row| table.is_my_club(row)));
    }

    #[test]
    fn text_columns_auto_fit_names_clubs_and_positions_but_leave_numbers_readable() {
        let mut long = player(
            "Alexandre Maximiliano Constantinou",
            Some(25),
            Some("Atlético Football Club International de Portugal"),
        );
        long.row.positions = vec!["AM (L)".into(), "AM (R)".into(), "ST (C)".into()];
        let table = PlayerTable::new(
            Rc::new(vec![long]),
            Rc::new(vec![0]),
            Rc::new(Graphics::default()),
            620.,
            None,
        );
        let name_width = f32::from(table.columns[0].width);
        let club_width = f32::from(table.columns[1].width);
        let pos_width = f32::from(table.columns[2].width);
        assert!(
            (180.0..=220.0).contains(&name_width),
            "name width {name_width} should be capped so numeric columns stay visible"
        );
        assert!(
            (150.0..=200.0).contains(&club_width),
            "club width {club_width} should be capped so numeric columns stay visible"
        );
        assert!(
            (76.0..=96.0).contains(&pos_width),
            "position width {pos_width} should stay compact"
        );
        assert!(
            table
                .columns
                .iter()
                .map(|column| f32::from(column.width))
                .sum::<f32>()
                > 620.,
            "columns should still overflow horizontally on narrow windows instead of crushing numbers",
        );
        assert_eq!(f32::from(table.columns[3].width), 64.);
        assert!(table.columns.iter().all(|column| column.resizable));
    }

    #[test]
    fn compact_money_range_formats_raw_symbol_and_code_currencies() {
        let raw_prefs = Preferences::default();
        assert_eq!(
            compact_money_range(&raw_prefs, 12_000, 17_000),
            "12K–17K raw"
        );

        let euro_sym = Preferences {
            currency_code: String::from("€"),
            ..Preferences::default()
        };
        assert_eq!(compact_money_range(&euro_sym, 12_000, 17_000), "€12K–€17K");

        let euro_code = Preferences {
            currency_code: String::from("EUR"),
            ..Preferences::default()
        };
        assert_eq!(
            compact_money_range(&euro_code, 12_000, 17_000),
            "12K–17K EUR"
        );
    }

    /// One click on a header, in a headless window: the mounting, the layout and the click are
    /// the ones the real window gives the table, so this covers the path from the arrow a reader
    /// sees back to the order the delegate holds.
    #[gpui::test]
    fn a_click_on_the_age_header_orders_the_rows_by_age(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (table, cx) = cx.add_window_view(|window, cx| {
            let players = vec![
                player("Ada", Some(30), Some("Zeta FC")),
                player("Bo", None, None),
                player("Cy", Some(9), Some("alpha United")),
            ];
            state(
                Rc::new(players),
                Rc::new(vec![0, 1, 2]),
                Rc::new(Graphics::default()),
                crate::app::table_available_width(window, false),
                None,
                window,
                cx,
            )
        });
        cx.run_until_parked();
        let age = cx
            .debug_bounds("sort-age")
            .expect("the age header was not laid out");

        cx.simulate_click(age.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let ordered = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, app| names(table.read(app).delegate()))
        };
        assert_eq!(ordered(cx), ["Cy", "Ada", "Bo"]);

        cx.simulate_click(age.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(ordered(cx), ["Ada", "Cy", "Bo"]);

        cx.simulate_click(age.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(ordered(cx), ["Ada", "Bo", "Cy"]);
    }

    #[test]
    fn a_new_filter_keeps_the_order_and_a_new_row_set_starts_unsorted() {
        let mut table = roster();
        table.sort_by(3);
        // The filter keeps Ada and Cy, in the catalog's own order.
        table.show(Rc::new(vec![0, 2]));
        assert_eq!(
            names(&table),
            ["Cy", "Ada"],
            "the sort was lost with the filter"
        );
        assert_eq!(table.row_at(0).unwrap().0, 2);
        assert_eq!(table.row_at(0).unwrap().1.name, "Cy");
        assert_eq!(table.row_at(1).unwrap().1.name, "Ada");
        assert!(table.row_at(2).is_none());

        // A new row set rebuilds the delegate, and a rebuilt table is in its own order.
        let fresh = roster();
        assert_eq!(fresh.sort.column(), None);
        assert_eq!(names(&fresh), ["Ada", "Bo", "Cy"]);
    }

    #[test]
    fn optional_columns_follow_canonical_order_and_format_values() {
        let mut p1 = player("Diogo", Some(24), Some("SL Benfica"));
        p1.row.nation_id = Some(162);
        p1.row.current_ability = 155;
        p1.row.potential_ability = Some(170);
        p1.row.transfer_value = Some(18_500_000);
        p1.row.wage = Some(45_000);
        p1.row.contract_end = Some(String::from("2029-06-30"));
        p1.row.positions = vec![String::from("ST")];
        p1.row.position_ratings = vec![(String::from("AMC"), 15), (String::from("STC"), 20)];

        let mut p2 = player("Mystery", Some(19), None);
        p2.row.nation_id = Some(999);
        p2.row.current_ability = 0;
        p2.row.transfer_value = Some(0);
        p2.row.wage = None;
        p2.row.contract_end = None;

        let mut nations = HashMap::new();
        nations.insert(162, String::from("Portugal"));
        let prefs = Preferences {
            currency_code: String::from("€"),
            wage_period: preferences::WagePeriod::Weekly,
            date_style: preferences::DateStyle::European,
            ..Preferences::default()
        };

        // Pass keys out of order; table must normalize to OPTIONAL_PLAYER_COLUMNS order.
        let enabled = vec![
            String::from("best_role"),
            String::from("value"),
            String::from("nationality"),
            String::from("contract_end"),
            String::from("est_value"),
            String::from("wage"),
        ];
        let table = PlayerTable::new(
            Rc::new(vec![p1, p2]),
            Rc::new(vec![0, 1]),
            Rc::new(Graphics::default()),
            1400.,
            None,
        )
        .with_columns(&enabled, Rc::new(nations), prefs, Some(2026));

        let headers: Vec<&str> = table.columns.iter().map(|c| c.name.as_ref()).collect();
        assert_eq!(
            headers,
            [
                "Name",
                "Club",
                "Position",
                "Age",
                "CA",
                "PA",
                "Nationality",
                "Wage",
                "Value",
                "Est. Value",
                "Contract",
                "Best Role",
            ]
        );
        assert_eq!(table.cell(0, 6).0.as_ref(), "Portugal");
        assert_eq!(table.cell(1, 6).0.as_ref(), "999");
        assert_eq!(table.cell(0, 7).0.as_ref(), "€45,000/wk");
        assert_eq!(table.cell(1, 7), (SharedString::from("—"), true));
        assert_eq!(table.cell(0, 8).0.as_ref(), "€18,500,000");
        assert_eq!(table.cell(1, 8), (SharedString::from("—"), true));
        assert!(table.cell(0, 9).0.starts_with('€'));
        assert!(table.cell(0, 9).0.contains('–'));
        assert_eq!(table.cell(1, 9), (SharedString::from("—"), true));
        assert_eq!(table.cell(0, 10).0.as_ref(), "30/06/2029");
        assert_eq!(table.cell(1, 10), (SharedString::from("—"), true));
        assert_eq!(table.cell(0, 11).0.as_ref(), "Striker");
        assert_eq!(table.cell(1, 11), (SharedString::from("—"), true));
    }

    #[test]
    fn value_est_value_and_wage_sort_numerically_with_missing_last() {
        let mut high = player("High", Some(25), Some("Club A"));
        high.row.current_ability = 175;
        high.row.potential_ability = Some(180);
        high.row.transfer_value = Some(1_500_000);
        high.row.wage = Some(100_000);

        let mut low = player("Low", Some(25), Some("Club B"));
        low.row.current_ability = 110;
        low.row.potential_ability = Some(115);
        low.row.transfer_value = Some(9_000);
        low.row.wage = Some(9_000);

        let mut mid = player("Mid", Some(25), Some("Club C"));
        mid.row.current_ability = 145;
        mid.row.potential_ability = Some(150);
        mid.row.transfer_value = Some(100_000);
        mid.row.wage = Some(25_000);

        let mut missing = player("Missing", Some(25), Some("Club D"));
        missing.row.current_ability = 0;
        missing.row.transfer_value = None;
        missing.row.wage = None;

        let prefs = Preferences {
            currency_code: String::from("€"),
            ..Preferences::default()
        };
        let enabled = vec![
            String::from("wage"),
            String::from("value"),
            String::from("est_value"),
        ];
        let mut table = PlayerTable::new(
            Rc::new(vec![high, low, mid, missing]),
            Rc::new(vec![0, 1, 2, 3]),
            Rc::new(Graphics::default()),
            1400.,
            None,
        )
        .with_columns(&enabled, Rc::new(HashMap::new()), prefs, Some(2026));

        // Wage is column 6: 9k < 25k < 100k, Missing last in both directions.
        table.sort_by(6);
        assert_eq!(names(&table), ["Low", "Mid", "High", "Missing"]);
        assert_eq!(table.visible_order(), &[1, 2, 0, 3]);
        table.sort_by(6);
        assert_eq!(names(&table), ["High", "Mid", "Low", "Missing"]);

        // Value is column 7: 9k < 100k < 1.5M, Missing last in both directions.
        table.sort_by(7);
        assert_eq!(names(&table), ["Low", "Mid", "High", "Missing"]);
        table.sort_by(7);
        assert_eq!(names(&table), ["High", "Mid", "Low", "Missing"]);

        // Est. Value is column 8: CA 110 < CA 145 < CA 175, CA 0 (Missing) last.
        table.sort_by(8);
        assert_eq!(names(&table), ["Low", "Mid", "High", "Missing"]);
        table.sort_by(8);
        assert_eq!(names(&table), ["High", "Mid", "Low", "Missing"]);
    }

    #[test]
    fn empty_names_and_positions_display_dash_and_sort_last() {
        let mut blank_name = player("   ", Some(22), Some("Club A"));
        blank_name.row.positions = vec![String::from("DC")];
        let mut no_pos = player("Zara", Some(22), Some("Club B"));
        no_pos.row.positions = Vec::new();
        let mut normal = player("Alex", Some(22), Some("Club C"));
        normal.row.positions = vec![String::from("ST")];

        let mut table = PlayerTable::new(
            Rc::new(vec![blank_name, no_pos, normal]),
            Rc::new(vec![0, 1, 2]),
            Rc::new(Graphics::default()),
            1200.,
            None,
        );

        assert_eq!(table.cell(0, 0), (SharedString::from("—"), true));
        assert_eq!(table.cell(1, 2), (SharedString::from("—"), true));

        // Sort Name ascending & descending: blank name stays last both ways.
        table.sort_by(0);
        assert_eq!(names(&table), ["Alex", "Zara", "—"]);
        table.sort_by(0);
        assert_eq!(names(&table), ["Zara", "Alex", "—"]);

        // Sort Position ascending & descending: empty position stays last both ways.
        table.sort_by(2);
        assert_eq!(names(&table), ["—", "Alex", "Zara"]);
        table.sort_by(2);
        assert_eq!(names(&table), ["Alex", "—", "Zara"]);
    }

    #[test]
    fn fit_to_fills_wide_viewports_without_stretching_numeric_columns() {
        let mut table = roster();
        let edge = 1200. - table_width::TRAILING_GUTTER;
        let sum: f32 = table.columns.iter().map(|c| f32::from(c.width)).sum();
        assert!((sum - edge).abs() < 0.01);
        assert!(!table.overflows(1200.));
        assert_eq!(f32::from(table.columns[3].width), 64.);

        assert!(table.fit_to(1600.));
        let expanded: f32 = table.columns.iter().map(|c| f32::from(c.width)).sum();
        assert!((expanded - (1600. - table_width::TRAILING_GUTTER)).abs() < 0.01);
        assert_eq!(f32::from(table.columns[3].width), 64.);
        assert!(!table.fit_to(1600.));

        table.resized_by_hand();
        assert!(!table.fit_to(1300.));
    }

    #[test]
    fn portuguese_language_localizes_headers_cells_and_live_updates() {
        let mut p1 = player("Diogo", Some(24), None);
        p1.row.positions = vec![String::from("ST")];
        p1.row.position_ratings = vec![(String::from("STC"), 20)];
        let enabled = vec![
            String::from("nationality"),
            String::from("wage"),
            String::from("value"),
            String::from("est_value"),
            String::from("contract_end"),
            String::from("best_role"),
        ];
        let mut table = PlayerTable::new(
            Rc::new(vec![p1]),
            Rc::new(vec![0]),
            Rc::new(Graphics::default()),
            1400.,
            None,
        )
        .with_columns(
            &enabled,
            Rc::new(HashMap::new()),
            Preferences::default(),
            Some(2026),
        );

        assert_eq!(table.columns[0].name.as_ref(), "Name");
        assert_eq!(table.cell(0, 1).0.as_ref(), "no club");
        assert_eq!(table.cell(0, 11).0.as_ref(), "Striker");

        table.set_language(Language::Portuguese);
        let headers: Vec<&str> = table.columns.iter().map(|c| c.name.as_ref()).collect();
        assert_eq!(
            headers,
            [
                "Nome",
                "Clube",
                "Posição",
                "Idade",
                "CA",
                "PA",
                "Nacionalidade",
                "Salário",
                "Valor",
                "Valor Est.",
                "Contrato",
                "Melhor Função",
            ]
        );
        assert_eq!(table.cell(0, 1).0.as_ref(), "sem clube");
        assert_eq!(table.cell(0, 11).0.as_ref(), "Ponta de Lança");
        assert_eq!(
            count_label_in(5, 10, Language::Portuguese),
            "5 de 10 jogadores"
        );
        assert_eq!(count_label_in(10, 10, Language::Portuguese), "10 jogadores");

        // Manual column widths survive live language switching.
        table.resized_by_hand();
        let before: Vec<f32> = table.columns.iter().map(|c| f32::from(c.width)).collect();
        table.set_language(Language::English);
        let after: Vec<f32> = table.columns.iter().map(|c| f32::from(c.width)).collect();
        assert_eq!(before, after);
        assert_eq!(table.columns[0].name.as_ref(), "Name");
    }
}
