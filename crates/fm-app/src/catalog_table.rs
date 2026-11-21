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
use gpui_component::table::{Column, TableDelegate, TableState};
use gpui_component::ActiveTheme as _;

use crate::app::Sort;
use crate::labels;

/// How wide one column is, and whether its values line up on the right. The match is on the
/// store's own header rather than the one the table writes, so a header that gains its capital
/// from [`labels::label`] keeps its width.
/// A column's width and whether its values are numbers.
///
/// The two text columns a reader reads by — the name and the club or job beside it — take a
/// share of the window's width instead of a fixed one, so a narrow window makes them narrow and
/// a wide one makes them wide. The numbers keep their width: a CA squeezed to 40 px is a column
/// nobody can read.
fn column_width(header: &str, flexible: f32) -> (f32, bool) {
    match header {
        "Name" => ((flexible * 0.55).clamp(150., 340.), false),
        "Club" => ((flexible * 0.45).clamp(110., 300.), false),
        "Job" | "Short name" => ((flexible * 0.45).clamp(110., 260.), false),
        "Nation" | "Reputation" | "Age" | "CA" | "PA" => (92., true),
        _ => (140., false),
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

pub struct CatalogTableDelegate {
    headers: &'static [&'static str],
    rows: Rc<Vec<CatalogRow>>,
    /// The rows the search keeps, in the store's own order: what a sort is applied to.
    filtered: Rc<Vec<u32>>,
    /// The same rows in the order the table shows them.
    visible: Rc<Vec<u32>>,
    columns: Vec<Column>,
    /// What one row is called in the empty message: "club", "staff member".
    noun: &'static str,
    sort: Sort,
}

impl CatalogTableDelegate {
    pub fn new(
        headers: &'static [&'static str],
        rows: Rc<Vec<CatalogRow>>,
        visible: Rc<Vec<u32>>,
        noun: &'static str,
        available: f32,
    ) -> Self {
        let numbers = headers
            .iter()
            .filter(|header| column_width(header, 0.).1)
            .count() as f32;
        let flexible = (available - 40. - 92. * numbers).max(260.);
        let columns = headers
            .iter()
            .map(|&header| {
                let (width, right) = column_width(header, flexible);
                // The name is pinned: in a window too narrow for every column, the table
                // scrolls sideways and the name stays where a reader reads from.
                let pinned = header == "Name";
                let column = Column::new(SharedString::from(header), labels::label(header))
                    .width(px(width));
                let column = if pinned { column.fixed_left() } else { column };
                if right { column.text_right() } else { column }
            })
            .collect();
        // No column has been picked, so the rows the search keeps are already the rows the
        // table shows: a fresh table opens in the store's own order.
        Self {
            headers,
            rows,
            filtered: visible.clone(),
            visible,
            columns,
            noun,
            sort: Sort::default(),
        }
    }

    /// The rows a search keeps, in the order the current sort asks for. Every filter change
    /// comes through here, which is why the order outlives it.
    pub fn show(&mut self, visible: Rc<Vec<u32>>) {
        self.filtered = visible;
        self.visible = self.sorted();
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
            .as_deref()?;
        Some(match coded_field(self.headers.get(column)?) {
            Some(field) => labels::value(field, cell),
            None => cell.to_owned(),
        })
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
        div()
            .id(("catalog-sort", col_ix))
            .debug_selector(move || format!("sort-{key}"))
            .size_full()
            .truncate()
            .cursor_pointer()
            .on_click(cx.listener(move |state, _: &ClickEvent, _window, cx| {
                state.delegate_mut().sort_by(col_ix);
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
    noun: &'static str,
    window: &mut Window,
    cx: &mut Context<TableState<CatalogTableDelegate>>,
) -> TableState<CatalogTableDelegate> {
    let available = f32::from(window.bounds().size.width);
    TableState::new(
        CatalogTableDelegate::new(headers, rows, visible, noun, available),
        window,
        cx,
    )
    .sortable(false)
    .col_movable(false)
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
    fields.extend(headers.iter().map(|header| crate::filters::csv_field(header)));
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
    fn a_job_code_reads_as_words_in_its_cell() {
        let table = staff_table();
        assert_eq!(table.cell(0, 2).0.to_string(), "Head Physio");
        assert_eq!(table.cell(1, 2).0.to_string(), "Assistant Manager");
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
    }
}
