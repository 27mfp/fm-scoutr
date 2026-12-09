//! Virtualized table shared by the Clubs and Staff catalog views.

use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;

use fm_store::CatalogRow;
use gpui::{
    AnyElement, App, ClickEvent, Context, IntoElement, SharedString, Window, div, prelude::*, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::table::{Column, TableDelegate, TableState};

use crate::graphics::{self, Graphics};
use crate::i18n::{self, Language};
use crate::panes::{Sort, sort};
#[cfg(test)]
use crate::table_width;
use crate::{labels, table_width as tw};

const ROW_HEIGHT: gpui::Rems = gpui::Rems(2.5);
const ROW_ART: f32 = 30.;
const CREST_SZ: f32 = 26.;

/// `(decoration, min, max, numeric)` for one store column header.
fn col_spec(h: &str, avail: f32) -> (f32, f32, f32, bool) {
    let nmax = if avail.is_finite() {
        (avail - 150.).clamp(160., 240.)
    } else {
        160.
    };
    match h {
        "Name" => (ROW_ART + 8., 160., nmax, false),
        "Short name" | "Short Name" => (0., 120., 160., false),
        "Club" => (CREST_SZ + 8., 140., 200., false),
        "Job" => (0., 110., 170., false),
        "Nation" | "Nation id" => (0., 110., 140., false),
        "Reputation" | "Age" | "CA" | "PA" => (0., 72., 165., true),
        _ => (0., 110., 200., false),
    }
}
fn header_label(h: &str, lang: Language) -> String {
    let en = if h == "Nation id" {
        Cow::Borrowed("Nation")
    } else {
        Cow::Owned(labels::label(h))
    };
    i18n::tr(lang, &en).to_owned()
}
#[cfg(test)]
fn display_cell<'a>(h: &str, raw: &'a str) -> Cow<'a, str> {
    display_cell_in(h, raw, Language::English)
}
fn display_cell_in<'a>(h: &str, raw: &'a str, lang: Language) -> Cow<'a, str> {
    if h != "Job" {
        Cow::Borrowed(raw)
    } else if raw.trim().eq_ignore_ascii_case("unknown") {
        Cow::Borrowed(i18n::tr(lang, "Other"))
    } else {
        let en = labels::value("job", raw);
        Cow::Owned(i18n::tr(lang, &en).to_owned())
    }
}

pub struct CatalogTableDelegate {
    headers: &'static [&'static str],
    rows: Rc<Vec<CatalogRow>>,
    filtered: Rc<Vec<u32>>,
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    language: Language,
    columns: Vec<Column>,
    natural: Vec<f32>,
    grow: usize,
    fitted_to: f32,
    resized: bool,
    noun: &'static str,
    sort: Sort,
    selected_uid: Option<i64>,
    draws_selection: bool,
}

impl CatalogTableDelegate {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(
        headers: &'static [&'static str],
        rows: Rc<Vec<CatalogRow>>,
        visible: Rc<Vec<u32>>,
        graphics: Rc<Graphics>,
        noun: &'static str,
        available: f32,
    ) -> Self {
        Self::new_in(
            headers,
            rows,
            visible,
            graphics,
            noun,
            available,
            Language::English,
        )
    }
    pub fn new_in(
        headers: &'static [&'static str],
        rows: Rc<Vec<CatalogRow>>,
        visible: Rc<Vec<u32>>,
        graphics: Rc<Graphics>,
        noun: &'static str,
        available: f32,
        language: Language,
    ) -> Self {
        let filtered = visible.clone();
        let mut delegate = Self {
            headers,
            rows,
            filtered,
            visible,
            graphics,
            language,
            columns: Vec::new(),
            natural: Vec::new(),
            grow: 0,
            fitted_to: available,
            resized: false,
            noun,
            sort: Sort::default(),
            selected_uid: None,
            draws_selection: false,
        };
        delegate.rebuild_columns(available);
        delegate
    }
    pub fn set_language(&mut self, language: Language) {
        if self.language == language {
            return;
        }
        self.language = language;
        if self.resized {
            for (col, &h) in self.columns.iter_mut().zip(self.headers) {
                col.name = header_label(h, language).into();
            }
        } else {
            self.rebuild_columns(self.fitted_to);
        }
    }
    fn rebuild_columns(&mut self, available: f32) {
        let headers = self.headers;
        let lang = self.language;
        let specs: Vec<_> = headers.iter().map(|&h| col_spec(h, available)).collect();
        let lbls: Vec<String> = headers.iter().map(|&h| header_label(h, lang)).collect();
        let n = headers.len();
        let (mut obs, mut rem) = (Vec::with_capacity(n), 0usize);
        for (lbl, &s) in lbls.iter().zip(&specs) {
            let o = ((tw::text_width(lbl) + 38.).max(s.1) - s.0 - 24.).max(0.);
            rem += usize::from(o < s.2 - s.0 - 24.);
            obs.push(o);
        }
        for &rix in self.visible.iter() {
            if rem == 0 {
                break;
            }
            let Some(row) = self.rows.get(rix as usize) else {
                continue;
            };
            for (ix, &h) in headers.iter().enumerate() {
                let cap = specs[ix].2 - specs[ix].0 - 24.;
                if obs[ix] < cap
                    && let Some(Some(v)) = row.cells.get(ix)
                    && (h == "Job" || (v.len() as f32) * 12. > obs[ix])
                {
                    let w = tw::text_width(&display_cell_in(h, v, lang));
                    if w > obs[ix] {
                        obs[ix] = w;
                        rem -= usize::from(w >= cap);
                    }
                }
            }
        }
        let fit = |i: usize| tw::fit(obs[i], &lbls[i], specs[i].0, specs[i].1, specs[i].2);
        let natural: Vec<f32> = (0..n).map(fit).collect();
        let grow = (0..n)
            .filter(|&i| headers[i] != "Name" && !specs[i].3)
            .max_by(|&a, &b| natural[a].total_cmp(&natural[b]))
            .unwrap_or(n.saturating_sub(1));
        let ws = tw::fill(&natural, grow, available);
        let mk = |(i, &h): (usize, &&'static str)| {
            let c = Column::new(SharedString::from(h), lbls[i].clone()).width(px(ws[i]));
            let c = if h == "Name" { c.fixed_left() } else { c };
            if specs[i].3 { c.text_right() } else { c }
        };
        self.columns = headers.iter().enumerate().map(mk).collect();
        (self.natural, self.grow, self.fitted_to) = (natural, grow, available);
    }
    #[allow(dead_code)]
    pub fn visible_order(&self) -> &[u32] {
        &self.visible
    }
    pub fn select_uid(&mut self, uid: i64) {
        (self.selected_uid, self.draws_selection) = (Some(uid), false);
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
    #[cfg(test)]
    pub fn widths(&self) -> Vec<f32> {
        self.columns.iter().map(|c| f32::from(c.width)).collect()
    }
    pub fn show(&mut self, visible: Rc<Vec<u32>>) {
        let chg = self.filtered != visible;
        self.filtered = visible;
        self.visible = self.sorted();
        if chg {
            self.draws_selection = self.selected_uid.is_some();
        }
    }
    pub fn row_at(&self, line: usize) -> Option<&CatalogRow> {
        self.rows.get(*self.visible.get(line)? as usize)
    }
    pub fn set_graphics(&mut self, graphics: Rc<Graphics>) {
        self.graphics = graphics;
    }
    pub fn overflows(&self, avail: f32) -> bool {
        let tot: f32 = self.columns.iter().map(|c| f32::from(c.width)).sum();
        tot > avail - tw::TRAILING_GUTTER + 0.5
    }
    fn sort_by(&mut self, col: usize) {
        self.sort = self.sort.cycle(col);
        self.visible = self.sorted();
    }
    fn sorted(&self) -> Rc<Vec<u32>> {
        let Some(col) = self.sort.column() else {
            return self.filtered.clone();
        };
        let (f, s) = (self.filtered.as_slice(), self.sort);
        if self.headers.get(col).is_some_and(|&h| col_spec(h, 0.).3) {
            let fb = Cell::new(false);
            let ord = sort::order_by_i64(f, s, |ix| {
                let t = self.rows.get(ix)?.cells.get(col)?.as_deref()?.trim();
                if t.is_empty() || t == "—" {
                    return None;
                }
                t.parse().ok().or_else(|| (fb.set(true), None).1)
            });
            if !fb.get() {
                return Rc::new(ord);
            }
        }
        let ord = sort::order_by_cells(f, s, |i, c| self.value_cow(i as u32, c));
        Rc::new(ord)
    }
    fn value_cow(&self, ix: u32, col: usize) -> Option<Cow<'_, str>> {
        let raw = self.rows.get(ix as usize)?.cells.get(col)?;
        let s = raw.as_deref()?.trim();
        let h = *self.headers.get(col)?;
        (!s.is_empty()).then(|| display_cell_in(h, s, self.language))
    }
    fn cell(&self, row: usize, col: usize) -> (SharedString, bool) {
        let v = self.visible.get(row).and_then(|&i| self.value_cow(i, col));
        v.map_or_else(|| ("—".into(), true), |s| (s.into_owned().into(), false))
    }
}

type Cx<'a> = Context<'a, CatalogTableState>;

fn artwork_cell(tok: AnyElement, text: SharedString, muted: bool, cx: &Cx<'_>) -> AnyElement {
    let fg = cx.theme().muted_foreground;
    let lbl = div()
        .flex_1()
        .min_w(px(0.))
        .overflow_hidden()
        .line_clamp(1)
        .text_ellipsis();
    let lbl = lbl.when(muted, |c| c.text_color(fg)).child(text);
    let row = div().w_full().min_w(px(0.)).flex().items_center();
    row.gap_2().child(tok).child(lbl).into_any_element()
}

impl TableDelegate for CatalogTableDelegate {
    fn columns_count(&self, _: &App) -> usize {
        self.headers.len()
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
        let uid = self.row_at(r).map(|x| x.uid);
        let sel = self.draws_selection && self.selected_uid.is_some() && self.selected_uid == uid;
        let (ev, act) = (cx.theme().table_even, cx.theme().table_active);
        let el = div().id(("row", r)).relative().h(ROW_HEIGHT);
        let el = el.cursor_pointer().when(r % 2 == 1, |l| l.bg(ev));
        el.when(sel, |l| l.bg(act))
    }
    fn render_header(&mut self, _: &mut Window, _: &mut Cx<'_>) -> gpui::Stateful<gpui::Div> {
        div().id("header").h(ROW_HEIGHT)
    }
    fn render_th(&mut self, col: usize, _: &mut Window, cx: &mut Cx<'_>) -> impl IntoElement {
        let heading = self.sort.heading(col, &self.columns[col].name);
        let key = self.columns[col].key.clone();
        let note = crate::nations::column_note(&key).map(|n| i18n::tr(self.language, n));
        let el = div()
            .id(("catalog-sort", col))
            .size_full()
            .overflow_hidden()
            .line_clamp(1)
            .text_ellipsis();
        let el = el.cursor_pointer();
        let el = el.debug_selector(move || format!("sort-{key}"));
        let el = el.when_some(note, |c, n| {
            c.tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(n).build(w, cx))
        });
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
        let (bg, fg) = (cx.theme().muted, cx.theme().muted_foreground);
        let staff = matches!(self.noun, "staff" | "staff member");
        if let Some(rec) = self.row_at(r) {
            if col == 0 {
                let lbl = rec.cells.first().and_then(|s| s.as_deref()).unwrap_or("?");
                let tok = if self.noun == "club" {
                    graphics::crest(self.graphics.club_icon(rec.uid), lbl, ROW_ART, bg, fg)
                } else {
                    let uid = rec.unique_id.filter(|_| staff);
                    let face = uid.and_then(|id| self.graphics.face(id));
                    graphics::picture(face, lbl, ROW_ART, bg, fg)
                };
                return artwork_cell(tok, text, muted, cx);
            }
            if col == 1 && staff && !muted {
                let club = rec.cells.get(1).and_then(|s| s.as_deref()).unwrap_or("");
                let icon = rec.club_uid.and_then(|id| self.graphics.club_icon(id));
                let tok = graphics::crest(icon, club, CREST_SZ, bg, fg);
                return artwork_cell(tok, text, false, cx);
            }
        }
        let el = div()
            .overflow_hidden()
            .line_clamp(1)
            .text_ellipsis()
            .when(muted, |c| c.text_color(fg));
        el.child(text).into_any_element()
    }
    fn render_empty(&mut self, _: &mut Window, cx: &mut Cx<'_>) -> impl IntoElement {
        let m = match (self.language, self.rows.is_empty(), self.noun) {
            (Language::English, true, noun) => format!("The snapshot holds no {noun} rows."),
            (Language::English, false, noun) => format!("No {noun} rows match the search."),
            (Language::Portuguese, true, "club") => {
                "O snapshot não contém registos de clubes.".into()
            }
            (Language::Portuguese, false, "club") => "Nenhum clube corresponde à pesquisa.".into(),
            (Language::Portuguese, true, "staff" | "staff member") => {
                "O snapshot não contém registos de equipa técnica.".into()
            }
            (Language::Portuguese, false, "staff" | "staff member") => {
                "Nenhum membro da equipa técnica corresponde à pesquisa.".into()
            }
            (Language::Portuguese, true, _) => "O snapshot não contém registos.".into(),
            (Language::Portuguese, false, _) => "Nenhum registo corresponde à pesquisa.".into(),
        };
        let fg = cx.theme().muted_foreground;
        let el = div().size_full().flex().items_center().justify_center();
        el.text_sm().text_color(fg).child(m).into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn state(
    headers: &'static [&'static str],
    rows: Rc<Vec<CatalogRow>>,
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    noun: &'static str,
    av: f32,
    language: Language,
    w: &mut Window,
    cx: &mut Cx<'_>,
) -> CatalogTableState {
    let d = CatalogTableDelegate::new_in(headers, rows, visible, graphics, noun, av, language);
    TableState::new(d, w, cx).sortable(false).col_movable(false)
}
#[allow(dead_code)]
pub fn show_rows(st: &mut CatalogTableState, vis: Rc<Vec<u32>>, cx: &mut Cx<'_>) {
    let same = st.delegate().filtered == vis;
    st.delegate_mut().show(vis);
    let _ = (!same).then(|| reordered(st, cx));
    cx.notify();
}
fn reordered(st: &mut CatalogTableState, cx: &mut Cx<'_>) {
    let _ = st.selected_row().is_some().then(|| st.clear_selection(cx));
    let d = st.delegate_mut();
    d.draws_selection = d.selected_uid.is_some();
    st.scroll_to_row(0, cx);
}
fn csv_join<'a>(first: String, rest: impl Iterator<Item = &'a str>) -> String {
    rest.fold(first, |mut out, s| {
        out.push(',');
        out.push_str(&crate::filters::csv_field(s));
        out
    })
}
pub fn csv_line(_headers: &[&str], row: &CatalogRow) -> String {
    let f = crate::filters::csv_field(&row.uid.to_string());
    csv_join(f, row.cells.iter().map(|c| c.as_deref().unwrap_or("")))
}
pub fn csv_header(headers: &[&str]) -> String {
    csv_join(String::from("uid"), headers.iter().copied())
}
#[allow(dead_code)]
pub fn count_label(vis: usize, tot: usize, noun: &str) -> String {
    count_label_in(vis, tot, noun, Language::English)
}
pub fn count_label_in(vis: usize, tot: usize, noun: &str, lang: Language) -> String {
    let (pre, localized_noun) = match lang {
        Language::English => (
            if vis != tot {
                format!("{vis} of ")
            } else {
                String::new()
            },
            noun,
        ),
        Language::Portuguese => (
            if vis != tot {
                format!("{vis} de ")
            } else {
                String::new()
            },
            match noun {
                "clubs" => "clubes",
                "staff" => "membros da equipa técnica",
                other => other,
            },
        ),
    };
    format!("{pre}{tot} {localized_noun}")
}

pub type CatalogTableState = TableState<CatalogTableDelegate>;

#[cfg(test)]
mod tests {
    use super::*;

    /// The staff view's headers, as `fm_store::views::STAFF_HEADERS` writes them. The store
    /// keeps that list private, so the test names the strings the delegate has to recognise.
    const STAFF_HEADERS: &[&str] = &["Name", "Club", "Job", "Age", "CA", "PA"];

    fn staff(uid: i64, cells: [Option<&str>; 6]) -> CatalogRow {
        CatalogRow {
            uid,
            unique_id: None,
            club_uid: None,
            cells: cells.map(|cell| cell.map(String::from)).to_vec(),
        }
    }

    fn staff_table() -> CatalogTableDelegate {
        let rows = vec![
            staff(
                11,
                [
                    Some("Ana Silva"),
                    Some("Zeta FC"),
                    Some("head_physio"),
                    Some("44"),
                    Some("120"),
                    None,
                ],
            ),
            staff(
                12,
                [
                    Some("Bo Nunes"),
                    Some("alpha United"),
                    Some("assistant_manager"),
                    Some("9"),
                    Some("100"),
                    Some("140"),
                ],
            ),
        ];
        CatalogTableDelegate::new(
            STAFF_HEADERS,
            Rc::new(rows),
            Rc::new(vec![0, 1]),
            Rc::new(Graphics::default()),
            "staff member",
            1200.,
        )
    }

    fn names(table: &CatalogTableDelegate) -> Vec<String> {
        (0..table.visible.len())
            .map(|row| table.cell(row, 0).0.to_string())
            .collect()
    }

    #[test]
    fn a_csv_line_carries_the_uid_the_table_hides_and_quotes_names() {
        let headers = ["Name", "Club"];
        let row = CatalogRow {
            uid: 7,
            unique_id: None,
            club_uid: None,
            cells: vec![Some(String::from("Silva, João")), None],
        };
        assert_eq!(csv_header(&headers), "uid,Name,Club");
        assert_eq!(csv_line(&headers, &row), "7,\"Silva, João\",");
    }

    #[test]
    fn a_machine_name_header_is_written_as_words() {
        assert_eq!(labels::label(STAFF_HEADERS[2]), "Job");
        assert_eq!(labels::label("Short name"), "Short Name");
        assert_eq!(labels::label("Nation id"), "Nation ID");
    }

    #[test]
    fn the_columns_end_at_the_table_edge_until_one_is_sized_by_hand() {
        let mut table = staff_table();
        let edge = 1200. - table_width::TRAILING_GUTTER;
        assert!((table.widths().iter().sum::<f32>() - edge).abs() < 0.01);
        assert!(!table.overflows(1200.));
        // The numbers keep their compact widths: a text column takes the room.
        let widths = table.widths();
        assert!(widths[3] <= 165. && widths[4] <= 165. && widths[5] <= 165.);

        assert!(table.fit_to(1600.));
        assert!(
            (table.widths().iter().sum::<f32>() - (1600. - table_width::TRAILING_GUTTER)).abs()
                < 0.01
        );
        assert!(!table.fit_to(1600.), "the same width refits nothing");

        table.resized_by_hand();
        assert!(
            !table.fit_to(1300.),
            "a width chosen by hand was taken back"
        );
    }

    #[test]
    fn a_job_code_reads_as_words_in_its_cell() {
        let table = staff_table();
        assert_eq!(table.cell(0, 2).0.to_string(), "Head Physio");
        assert_eq!(table.cell(1, 2).0.to_string(), "Assistant Manager");
        assert_eq!(display_cell("Job", "unknown"), "Other");
        assert_eq!(display_cell("Job", "Unknown"), "Other");
        assert_eq!(display_cell("Job", "  UNKNOWN "), "Other");
        assert_eq!(display_cell("Club", "Unknown"), "Unknown");
    }

    #[test]
    fn catalog_columns_size_to_long_club_and_job_values() {
        let row = staff(
            11,
            [
                Some("Alexandre Maximiliano Constantinou"),
                Some("Atlético Football Club International de Portugal"),
                Some("assistant_manager"),
                Some("45"),
                Some("105"),
                Some("160"),
            ],
        );
        let table = CatalogTableDelegate::new(
            STAFF_HEADERS,
            Rc::new(vec![row]),
            Rc::new(vec![0]),
            Rc::new(Graphics::default()),
            "staff member",
            620.,
        );
        let name_width = f32::from(table.columns[0].width);
        let club_width = f32::from(table.columns[1].width);
        let job_width = f32::from(table.columns[2].width);
        assert!(
            (200.0..=240.0).contains(&name_width),
            "name width {name_width} should be capped at 240"
        );
        assert!(
            (160.0..=200.0).contains(&club_width),
            "club width {club_width} should be capped at 200"
        );
        assert!(
            (140.0..=170.0).contains(&job_width),
            "job width {job_width} should fit Assistant Manager and cap at 170"
        );
        assert!(
            table
                .columns
                .iter()
                .map(|col| f32::from(col.width))
                .sum::<f32>()
                > 620.
        );
    }

    #[test]
    fn the_age_column_orders_as_numbers_and_a_row_with_no_value_comes_last() {
        let mut table = staff_table();
        table.sort_by(3);
        assert_eq!(names(&table), ["Bo Nunes", "Ana Silva"]);
        table.sort_by(3);
        assert_eq!(names(&table), ["Ana Silva", "Bo Nunes"]);

        table.sort_by(5);
        assert_eq!(
            names(&table),
            ["Bo Nunes", "Ana Silva"],
            "ascending PA put the row with no PA first"
        );
        assert_eq!(table.cell(1, 5).0.to_string(), "—");
    }

    #[test]
    fn a_new_search_keeps_the_order_and_the_store_order_comes_back_on_the_third_click() {
        let mut table = staff_table();
        table.sort_by(3);
        table.show(Rc::new(vec![1]));
        assert_eq!(names(&table), ["Bo Nunes"], "the search lost the sort");
        table.sort_by(3);
        table.show(Rc::new(vec![0, 1]));
        assert_eq!(names(&table), ["Ana Silva", "Bo Nunes"]);
        assert_eq!(table.visible_order(), &[0, 1]);
    }

    #[test]
    fn nation_id_header_displays_as_nation_and_stays_medium_width() {
        const CLUB_HEADERS: &[&str] = &["Name", "Short name", "Nation id", "Reputation"];
        let row = CatalogRow {
            uid: 1487,
            unique_id: None,
            club_uid: Some(1487),
            cells: vec![
                Some(String::from("SL Benfica")),
                Some(String::from("Benfica")),
                Some(String::from("Portugal")),
                Some(String::from("8500")),
            ],
        };
        let table = CatalogTableDelegate::new(
            CLUB_HEADERS,
            Rc::new(vec![row]),
            Rc::new(vec![0]),
            Rc::new(Graphics::default()),
            "club",
            1200.,
        );
        assert_eq!(table.columns[2].name.as_ref(), "Nation");
        assert_eq!(table.columns[2].key.as_ref(), "Nation id");
        let nation_width = f32::from(table.columns[2].width);
        assert!(
            (110.0..=220.0).contains(&nation_width),
            "nation width {nation_width} should stay medium"
        );
    }

    #[test]
    fn portuguese_language_localizes_catalog_headers_jobs_and_counts() {
        const CLUB_HEADERS: &[&str] = &["Name", "Short name", "Nation id", "Reputation"];
        let club_row = CatalogRow {
            uid: 1487,
            unique_id: None,
            club_uid: Some(1487),
            cells: vec![
                Some(String::from("SL Benfica")),
                Some(String::from("Benfica")),
                Some(String::from("Portugal")),
                Some(String::from("8500")),
            ],
        };
        let clubs = CatalogTableDelegate::new_in(
            CLUB_HEADERS,
            Rc::new(vec![club_row]),
            Rc::new(vec![0]),
            Rc::new(Graphics::default()),
            "club",
            1200.,
            Language::Portuguese,
        );
        let club_headers: Vec<&str> = clubs.columns.iter().map(|c| c.name.as_ref()).collect();
        assert_eq!(club_headers, ["Nome", "Nome Curto", "Nação", "Reputação"]);
        assert_eq!(
            count_label_in(3, 10, "clubs", Language::Portuguese),
            "3 de 10 clubes"
        );
        assert_eq!(
            count_label_in(2, 2, "staff", Language::Portuguese),
            "2 membros da equipa técnica"
        );

        let mut staff = staff_table();
        assert_eq!(staff.columns[2].name.as_ref(), "Job");
        assert_eq!(staff.cell(1, 2).0.as_ref(), "Assistant Manager");

        staff.set_language(Language::Portuguese);
        let staff_headers: Vec<&str> = staff.columns.iter().map(|c| c.name.as_ref()).collect();
        assert_eq!(
            staff_headers,
            ["Nome", "Clube", "Cargo", "Idade", "CA", "PA"]
        );
        assert_eq!(staff.cell(0, 2).0.as_ref(), "Fisioterapeuta Chefe");
        assert_eq!(staff.cell(1, 2).0.as_ref(), "Treinador Adjunto");
        assert_eq!(
            display_cell_in("Job", "unknown", Language::Portuguese),
            "Outro"
        );
    }
}
