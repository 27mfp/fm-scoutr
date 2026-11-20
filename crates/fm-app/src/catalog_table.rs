//! The virtualized table the club and staff views share.
//!
//! One delegate serves both because both views list strings: the store hands over a header row
//! and one cell list per row, and nothing here needs a table's own types. `gpui-component`'s
//! table asks for a cell only when it is on screen, so 34,246 clubs cost a scroll-sized slice of
//! work, exactly as the players table does.
//!
//! A cell the row has no value for reads as a muted dash rather than a blank, so an empty
//! reputation is told apart from a zero.

use std::rc::Rc;

use fm_store::CatalogRow;
use gpui::{App, Context, IntoElement, SharedString, Window, div, prelude::*, px};
use gpui_component::table::{Column, TableDelegate, TableState};
use gpui_component::ActiveTheme as _;

/// How wide one column is, and whether its values line up on the right.
fn column_width(header: &str) -> (f32, bool) {
    match header {
        "Name" => (320., false),
        "Short name" => (200., false),
        "Club" => (280., false),
        "Job" => (180., false),
        "Nation" | "Reputation" | "Age" | "CA" | "PA" => (92., true),
        _ => (140., false),
    }
}

pub struct CatalogTableDelegate {
    headers: &'static [&'static str],
    rows: Rc<Vec<CatalogRow>>,
    pub visible: Rc<Vec<u32>>,
    columns: Vec<Column>,
    /// What one row is called in the empty message: "club", "staff member".
    noun: &'static str,
}

impl CatalogTableDelegate {
    pub fn new(
        headers: &'static [&'static str],
        rows: Rc<Vec<CatalogRow>>,
        visible: Rc<Vec<u32>>,
        noun: &'static str,
    ) -> Self {
        let columns = headers
            .iter()
            .map(|&header| {
                let (width, right) = column_width(header);
                let column = Column::new(SharedString::from(header), header).width(px(width));
                if right { column.text_right() } else { column }
            })
            .collect();
        Self {
            headers,
            rows,
            visible,
            columns,
            noun,
        }
    }

    fn cell(&self, row: usize, column: usize) -> (SharedString, bool) {
        let Some(entry) = self
            .visible
            .get(row)
            .and_then(|index| self.rows.get(*index as usize))
        else {
            return (SharedString::default(), true);
        };
        match entry.cells.get(column) {
            Some(Some(value)) => (SharedString::from(value.clone()), false),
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

/// The table state for a fresh row set, with sorting off for the same reason the players table
/// leaves it off: the catalog order is a deliberate one, and a sortable header would need its
/// own ordering rules.
pub fn state(
    headers: &'static [&'static str],
    rows: Rc<Vec<CatalogRow>>,
    visible: Rc<Vec<u32>>,
    noun: &'static str,
    window: &mut Window,
    cx: &mut Context<TableState<CatalogTableDelegate>>,
) -> TableState<CatalogTableDelegate> {
    TableState::new(
        CatalogTableDelegate::new(headers, rows, visible, noun),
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
}
