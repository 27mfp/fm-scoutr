//! The virtualized table the club and staff views share.
//!
//! One delegate serves both because both views list strings: the store hands over a header row
//! and one cell list per row, and nothing here needs a table's own types. `gpui-component`'s
//! table asks for a cell only when it is on screen, so 34,246 clubs cost a scroll-sized slice of
//! work, exactly as the players table does.
//!
//! A cell the row has no value for reads as a muted dash rather than a blank, so an empty
//! reputation is told apart from a zero.
//!
//! A click on a column header orders the rows by that column, the way the players table does:
//! the store's own name order is what the view starts in, and a click on the header of the
//! column already sorted gives it back.

use std::rc::Rc;

use fm_store::CatalogRow;
use gpui::{App, ClickEvent, Context, IntoElement, SharedString, Window, div, prelude::*, px};
use gpui_component::ActiveTheme as _;
use gpui_component::table::{Column, TableDelegate, TableState};

use crate::graphics::{self, Graphics};
use crate::labels;
use crate::panes::Sort;
use crate::table_width;

/// A row's height in rems: 40 px at the default scale, matching `Table::large()`.
const ROW_HEIGHT: gpui::Rems = gpui::Rems(2.5);

/// Crisp portrait and club crest size inside a 40 px table row.
const ROW_ARTWORK_SIZE: f32 = 30.;

/// Compact club crest size beside a staff member's club name.
const STAFF_CLUB_CREST_SIZE: f32 = 26.;

/// Display heading for a catalog column: `"Nation id"` reads cleanly as `"Nation"`.
fn column_heading(header: &str) -> String {
    match header {
        "Nation id" => String::from("Nation"),
        _ => labels::label(header),
    }
}

/// How wide one column is, and whether its values line up on the right. The match is on the
/// store's own header rather than the one the table writes, so a header that gains its capital
/// from [`labels::label`] keeps its width.
/// A column's width and whether its values are numbers.
///
/// Initial widths come from the text already loaded for the visible rows. The pinned Name is
/// bounded by the viewport so it cannot crowd out every scrollable column; other text columns
/// can expand and scroll, and number columns keep a stable compact width.
fn column_width(header: &str, observed: f32, available: f32) -> (f32, bool) {
    match header {
        "Name" => (
            table_width::fit(
                observed,
                "Name",
                ROW_ARTWORK_SIZE + 8.,
                160.,
                (available - 150.).clamp(160., 240.),
            ),
            false,
        ),
        "Short name" | "Short Name" => (table_width::fit(observed, header, 0., 120., 160.), false),
        "Club" => (
            table_width::fit(observed, header, STAFF_CLUB_CREST_SIZE + 8., 140., 200.),
            false,
        ),
        "Job" => (table_width::fit(observed, header, 0., 110., 170.), false),
        "Nation" | "Nation id" => (table_width::fit(observed, "Nation", 0., 110., 140.), false),
        "Reputation" | "Age" | "CA" | "PA" => {
            (table_width::fit(observed, header, 0., 72., 165.), true)
        }
        _ => (table_width::fit(observed, header, 0., 110., 200.), false),
    }
}

/// The label rules a column's values need, for the columns the store writes as machine codes.
/// A job arrives as the save's own label — `assistant_manager` — and reads as words.
fn coded_field(header: &str) -> Option<&'static str> {
    match header {
        "Job" => Some("job"),
        _ => None,
    }
}

/// Format a raw cell string for display and sorting. Unresolved staff jobs (`"unknown"`) read as
/// `"Other"` rather than exposing raw fallback jargon.
fn display_cell(header: &str, raw: &str) -> String {
    if header == "Job" && raw.trim().eq_ignore_ascii_case("unknown") {
        return String::from("Other");
    }
    match coded_field(header) {
        Some(field) => labels::value(field, raw),
        None => raw.to_owned(),
    }
}

pub struct CatalogTableDelegate {
    headers: &'static [&'static str],
    rows: Rc<Vec<CatalogRow>>,
    /// The rows the search keeps, in the store's own order: what a sort is applied to.
    filtered: Rc<Vec<u32>>,
    /// The same rows in the order the table shows them.
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    columns: Vec<Column>,
    /// The widths the content asks for, before the leftover room is handed out.
    natural: Vec<f32>,
    /// The column that takes the leftover room: the widest text column that is not pinned, so
    /// numbers stay beside each other and the table still ends at its right edge.
    grow: usize,
    /// The width the columns were last fitted to, and whether the reader has dragged one since:
    /// a width chosen by hand is not taken back on the next resize.
    fitted_to: f32,
    resized: bool,
    /// What one row is called in the empty message: "club", "staff", "staff member".
    noun: &'static str,
    sort: Sort,
    /// The clicked record's uid, followed across reorders instead of a stale visual row index.
    selected_uid: Option<i64>,
    /// Whether the table's own highlight was cleared by a reorder, so the delegate paints it.
    draws_selection: bool,
}

impl CatalogTableDelegate {
    pub fn new(
        headers: &'static [&'static str],
        rows: Rc<Vec<CatalogRow>>,
        visible: Rc<Vec<u32>>,
        graphics: Rc<Graphics>,
        noun: &'static str,
        available: f32,
    ) -> Self {
        // Scanning the already-decoded visible strings once is cheaper than measuring thousands
        // of GPUI elements and avoids clipping clubs with long names or staff job titles.
        let mut observed = vec![0_f32; headers.len()];
        for &row_ix in visible.iter() {
            let Some(row) = rows.get(row_ix as usize) else {
                continue;
            };
            for (ix, &header) in headers.iter().enumerate() {
                let Some(Some(value)) = row.cells.get(ix) else {
                    continue;
                };
                let width = table_width::text_width(&display_cell(header, value));
                observed[ix] = observed[ix].max(width);
            }
        }
        let sized: Vec<(f32, bool)> = headers
            .iter()
            .enumerate()
            .map(|(ix, &header)| column_width(header, observed[ix], available))
            .collect();
        let natural: Vec<f32> = sized.iter().map(|(width, _)| *width).collect();
        let grow = headers
            .iter()
            .enumerate()
            .filter(|(ix, header)| **header != "Name" && !sized[*ix].1)
            .max_by(|(a, _), (b, _)| natural[*a].total_cmp(&natural[*b]))
            .map_or(headers.len().saturating_sub(1), |(ix, _)| ix);
        let widths = table_width::fill(&natural, grow, available);
        let columns = headers
            .iter()
            .enumerate()
            .map(|(ix, &header)| {
                // The name is pinned: in a window too narrow for every column, the table
                // scrolls sideways and the name stays where a reader reads from.
                let pinned = header == "Name";
                let column = Column::new(SharedString::from(header), column_heading(header))
                    .width(px(widths[ix]));
                let column = if pinned { column.fixed_left() } else { column };
                if sized[ix].1 {
                    column.text_right()
                } else {
                    column
                }
            })
            .collect();
        // No column has been picked, so the rows the search keeps are already the rows the
        // table shows: a fresh table opens in the store's own order.
        Self {
            headers,
            rows,
            filtered: visible.clone(),
            visible,
            graphics,
            columns,
            natural,
            grow,
            fitted_to: available,
            resized: false,
            noun,
            sort: Sort::default(),
            selected_uid: None,
            draws_selection: false,
        }
    }

    fn is_club(&self) -> bool {
        self.noun == "club"
    }

    fn is_staff(&self) -> bool {
        matches!(self.noun, "staff" | "staff member")
    }

    /// Current visible row indices in the active sorted order (used by CSV export).
    #[allow(dead_code)]
    pub fn visible_order(&self) -> &[u32] {
        &self.visible
    }

    /// Remember the clicked record; the table's own highlight stays on its row until a reorder.
    pub fn select_uid(&mut self, uid: i64) {
        self.selected_uid = Some(uid);
        self.draws_selection = false;
    }

    fn is_selected(&self, row: usize) -> bool {
        self.draws_selection
            && self.selected_uid.is_some_and(|uid| {
                self.visible
                    .get(row)
                    .and_then(|&index| self.rows.get(index as usize))
                    .is_some_and(|record| record.uid == uid)
            })
    }

    /// Fit the columns to a new table width, unless the reader has sized one by hand. Returns
    /// whether the widths changed, in which case the table state needs a refresh.
    pub fn fit_to(&mut self, available: f32) -> bool {
        if self.resized || (available - self.fitted_to).abs() < 1. {
            return false;
        }
        self.fitted_to = available;
        let widths = table_width::fill(&self.natural, self.grow, available);
        for (column, width) in self.columns.iter_mut().zip(widths) {
            column.width = px(width);
        }
        true
    }

    /// A column was dragged: its widths are the reader's from now on.
    pub fn resized_by_hand(&mut self) {
        self.resized = true;
    }

    #[cfg(test)]
    pub fn widths(&self) -> Vec<f32> {
        self.columns
            .iter()
            .map(|column| f32::from(column.width))
            .collect()
    }

    /// The rows a search keeps, in the order the current sort asks for. Every filter change
    /// comes through here, which is why the order outlives it.
    pub fn show(&mut self, visible: Rc<Vec<u32>>) {
        let changed = self.filtered != visible;
        self.filtered = visible;
        self.visible = self.sorted();
        if changed {
            self.draws_selection = self.selected_uid.is_some();
        }
    }

    /// The row a table line shows, by the line's place in the current order: what a click on
    /// that line is about.
    pub fn row_at(&self, line: usize) -> Option<&CatalogRow> {
        self.rows.get(*self.visible.get(line)? as usize)
    }

    pub fn set_graphics(&mut self, graphics: Rc<Graphics>) {
        self.graphics = graphics;
    }

    pub fn overflows(&self, available: f32) -> bool {
        self.columns
            .iter()
            .map(|column| f32::from(column.width))
            .sum::<f32>()
            > available - table_width::TRAILING_GUTTER + 0.5
    }

    /// Order the rows by one column, as a click on its header asks: the same column again
    /// reverses the order, and a third click gives the store's own order back.
    fn sort_by(&mut self, column: usize) {
        self.sort = self.sort.cycle(column);
        self.visible = self.sorted();
    }

    /// The filtered rows in the order the sort asks for, always computed from the search's own
    /// list so that a sort is never applied to its own result.
    fn sorted(&self) -> Rc<Vec<u32>> {
        let keys: Vec<Option<String>> = match self.sort.column() {
            Some(column) => self
                .filtered
                .iter()
                .map(|index| self.value(*index, column))
                .collect(),
            None => Vec::new(),
        };
        Rc::new(self.sort.order(self.filtered.as_slice(), &keys))
    }

    /// The value one column holds for one row, `None` where the row has none: what a sort
    /// reads, written the way the cell writes it, so the order follows what a reader sees.
    fn value(&self, index: u32, column: usize) -> Option<String> {
        let cell = self
            .rows
            .get(index as usize)?
            .cells
            .get(column)?
            .as_deref()?
            .trim();
        if cell.is_empty() {
            return None;
        }
        Some(display_cell(self.headers.get(column)?, cell))
    }

    fn cell(&self, row: usize, column: usize) -> (SharedString, bool) {
        match self
            .visible
            .get(row)
            .and_then(|index| self.value(*index, column))
        {
            Some(value) => (SharedString::from(value), false),
            _ => (SharedString::from("—"), true),
        }
    }
}

impl TableDelegate for CatalogTableDelegate {
    fn columns_count(&self, _: &App) -> usize {
        self.headers.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.visible.len()
    }

    fn column(&self, column: usize, _: &App) -> &Column {
        &self.columns[column]
    }

    /// Every other row tinted, the rows the table holds and no more.
    fn render_tr(
        &mut self,
        row: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(("row", row))
            .relative()
            .h(ROW_HEIGHT)
            .cursor_pointer()
            .when(row % 2 == 1, |line| line.bg(cx.theme().table_even))
            .when(self.is_selected(row), |line| {
                line.bg(cx.theme().table_active)
            })
    }

    fn render_header(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> gpui::Stateful<gpui::Div> {
        div().id("header").h(ROW_HEIGHT)
    }

    /// The column's name and the arrow saying where it stands, as one click target: the header
    /// is the only place the sort can be asked for, so the whole cell takes the click.
    fn render_th(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let heading = self.sort.heading(col_ix, &self.columns[col_ix].name);
        let key = self.columns[col_ix].key.clone();
        let note = crate::nations::column_note(&self.columns[col_ix].key);
        div()
            .id(("catalog-sort", col_ix))
            .when_some(note, |cell, note| {
                cell.tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(note).build(window, cx)
                })
            })
            .debug_selector(move || format!("sort-{key}"))
            .size_full()
            .truncate()
            .cursor_pointer()
            .on_click(cx.listener(move |state, _: &ClickEvent, _window, cx| {
                state.delegate_mut().sort_by(col_ix);
                reordered(state, cx);
                // The header cell would otherwise take the click as a column selection.
                cx.stop_propagation();
                cx.notify();
            }))
            .child(heading)
    }

    fn render_td(
        &mut self,
        row: usize,
        column: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let (text, muted) = self.cell(row, column);
        let record = self
            .visible
            .get(row)
            .and_then(|&index| self.rows.get(index as usize));
        if column == 0
            && let Some(record) = record
        {
            let label = record
                .cells
                .first()
                .and_then(|s| s.as_deref())
                .unwrap_or("?");
            let token = if self.is_club() {
                graphics::crest(
                    self.graphics.club_icon(record.uid),
                    label,
                    ROW_ARTWORK_SIZE,
                    cx.theme().muted,
                    cx.theme().muted_foreground,
                )
            } else if self.is_staff() {
                graphics::picture(
                    record.unique_id.and_then(|id| self.graphics.face(id)),
                    label,
                    ROW_ARTWORK_SIZE,
                    cx.theme().muted,
                    cx.theme().muted_foreground,
                )
            } else {
                graphics::picture(
                    None,
                    label,
                    ROW_ARTWORK_SIZE,
                    cx.theme().muted,
                    cx.theme().muted_foreground,
                )
            };
            return div()
                .w_full()
                .min_w(px(0.))
                .flex()
                .items_center()
                .gap_2()
                .child(token)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .when(muted, |cell| cell.text_color(cx.theme().muted_foreground))
                        .child(text),
                )
                .into_any_element();
        }
        if column == 1
            && self.is_staff()
            && !muted
            && let Some(record) = record
        {
            let club_name = record
                .cells
                .get(column)
                .and_then(|s| s.as_deref())
                .unwrap_or_default();
            let crest = graphics::crest(
                record.club_uid.and_then(|id| self.graphics.club_icon(id)),
                club_name,
                STAFF_CLUB_CREST_SIZE,
                cx.theme().muted,
                cx.theme().muted_foreground,
            );
            return div()
                .w_full()
                .min_w(px(0.))
                .flex()
                .items_center()
                .gap_2()
                .child(crest)
                .child(div().flex_1().min_w(px(0.)).truncate().child(text))
                .into_any_element();
        }
        div()
            .truncate()
            .when(muted, |cell| cell.text_color(cx.theme().muted_foreground))
            .child(text)
            .into_any_element()
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let message = if self.rows.is_empty() {
            format!("The snapshot holds no {0} rows.", self.noun)
        } else {
            format!("No {0} rows match the search.", self.noun)
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(message)
            .into_any_element()
    }
}

/// The table state for a fresh row set, in the store's own order.
///
/// `gpui-component`'s own sorting stays off for the same reason the players table leaves it
/// off: it reports the click but orders nothing itself, and only the delegate knows which rows
/// the search kept. Its arrow would also compete with the one the delegate writes.
pub fn state(
    headers: &'static [&'static str],
    rows: Rc<Vec<CatalogRow>>,
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    noun: &'static str,
    sidebar_collapsed: bool,
    window: &mut Window,
    cx: &mut Context<TableState<CatalogTableDelegate>>,
) -> TableState<CatalogTableDelegate> {
    let available = crate::app::table_available_width(window, sidebar_collapsed);
    TableState::new(
        CatalogTableDelegate::new(headers, rows, visible, graphics, noun, available),
        window,
        cx,
    )
    .sortable(false)
    .col_movable(false)
}

/// Show the rows a search keeps; when the list changes, jump back to row 0 and keep any
/// selection attached to its record uid instead of a stale visual position.
#[allow(dead_code)]
pub fn show_rows(
    state: &mut CatalogTableState,
    visible: Rc<Vec<u32>>,
    cx: &mut Context<CatalogTableState>,
) {
    let unchanged = state.delegate().filtered == visible;
    state.delegate_mut().show(visible);
    if !unchanged {
        reordered(state, cx);
    }
    cx.notify();
}

/// After a sort or new search: drop the component's position-based selection so the delegate
/// highlights the selected record's new row, and return the viewport to row 0.
fn reordered(state: &mut CatalogTableState, cx: &mut Context<CatalogTableState>) {
    if state.selected_row().is_some() {
        state.clear_selection(cx);
    }
    let delegate = state.delegate_mut();
    delegate.draws_selection = delegate.selected_uid.is_some();
    state.scroll_to_row(0, cx);
}

/// One CSV record for a row set, quoted only where a field needs it.
pub fn csv_line(headers: &[&str], row: &CatalogRow) -> String {
    let mut fields = Vec::with_capacity(headers.len() + 1);
    fields.push(crate::filters::csv_field(&row.uid.to_string()));
    for cell in &row.cells {
        fields.push(crate::filters::csv_field(cell.as_deref().unwrap_or("")));
    }
    fields.join(",")
}

/// The header line that matches [`csv_line`], with the uid the table does not show.
pub fn csv_header(headers: &[&str]) -> String {
    let mut fields = Vec::with_capacity(headers.len() + 1);
    fields.push(String::from("uid"));
    fields.extend(
        headers
            .iter()
            .map(|header| crate::filters::csv_field(header)),
    );
    fields.join(",")
}

/// A row count for a section header, in the view's own noun.
pub fn count_label(visible: usize, total: usize, noun: &str) -> String {
    if visible == total {
        format!("{total} {noun}")
    } else {
        format!("{visible} of {total} {noun}")
    }
}

/// The table's element type appears in `AnyElement` positions; the alias keeps the window code
/// from naming the component's generics.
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
}
