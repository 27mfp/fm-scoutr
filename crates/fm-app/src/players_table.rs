//! The virtualized players table.
//!
//! `gpui-component`'s table asks its delegate for a cell only when that cell is on screen, so
//! the 77,205 rows cost a scroll-sized slice of work. The delegate keeps the row set and the
//! filtered indices, which the window replaces whenever a filter changes.
//!
//! A click on a column header orders the rows by that column. The order is kept beside the
//! filtered indices rather than over them, so a filter change reorders what it keeps and a new
//! row set — which rebuilds this delegate — starts from the table's own order.

use std::rc::Rc;

use gpui::{App, ClickEvent, Context, IntoElement, SharedString, Window, div, prelude::*, px};
use gpui_component::table::{Column, TableDelegate, TableState};
use gpui_component::ActiveTheme as _;

use crate::app::Sort;
use crate::filters::PlayerView;

pub struct PlayerTable {
    players: Rc<Vec<PlayerView>>,
    /// The rows the filter keeps, in the table's own order: what a sort is applied to.
    filtered: Rc<Vec<u32>>,
    /// The same rows in the order the table shows them.
    visible: Rc<Vec<u32>>,
    columns: Vec<Column>,
    sort: Sort,
}

impl PlayerTable {
    pub fn new(players: Rc<Vec<PlayerView>>, visible: Rc<Vec<u32>>, available: f32) -> Self {
        // Two columns take the room a narrow window does not have and the numbers keep their
        // width, so a small window scrolls the table rather than squeezing CA into a sliver.
        // The name is pinned at the left, which is what makes that scroll usable: the row a
        // reader is looking at never scrolls out of sight.
        let flexible = (available - 40. - 130. - 64. * 3.).max(300.);
        let name = (flexible * 0.55).clamp(160., 340.);
        let club = (flexible - name).clamp(120., 300.);
        let columns = vec![
            Column::new("name", "Name").width(px(name)).fixed_left(),
            Column::new("club", "Club").width(px(club)),
            Column::new("positions", "Position").width(px(130.)),
            Column::new("age", "Age").width(px(64.)).text_right(),
            Column::new("ca", "CA").width(px(64.)).text_right(),
            Column::new("pa", "PA").width(px(64.)).text_right(),
        ];
        // No column has been picked, so the rows the filter keeps are already the rows the
        // table shows: a fresh table opens in its own order.
        Self {
            players,
            filtered: visible.clone(),
            visible,
            columns,
            sort: Sort::default(),
        }
    }

    /// The rows a filter keeps, in the order the current sort asks for. Every filter change
    /// comes through here, which is why the order outlives it.
    pub fn show(&mut self, visible: Rc<Vec<u32>>) {
        self.filtered = visible;
        self.visible = self.sorted();
    }

    /// Order the rows by one column, as a click on its header asks: the same column again
    /// reverses the order, and a third click gives the table its own order back.
    fn sort_by(&mut self, column: usize) {
        self.sort = self.sort.cycle(column);
        self.visible = self.sorted();
    }

    /// The filtered rows in the order the sort asks for, always computed from the filter's own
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

    /// The value one column holds for one player, `None` where the row has none: what a sort
    /// reads, and what the cell writes when the column has no words of its own for an absence.
    fn value(&self, index: u32, column: usize) -> Option<String> {
        let row = &self.players.get(index as usize)?.row;
        match column {
            0 => Some(row.name.clone()),
            1 => row.club.clone(),
            2 => Some(row.positions.join(", ")),
            3 => row.age.map(|age| age.to_string()),
            4 => Some(row.current_ability.to_string()),
            5 => row.potential_ability.map(|ability| ability.to_string()),
            _ => None,
        }
    }

    fn cell(&self, row: usize, column: usize) -> (SharedString, bool) {
        let Some(index) = self.visible.get(row).copied() else {
            return (SharedString::default(), true);
        };
        match self.value(index, column) {
            Some(text) => (SharedString::from(text), false),
            // A cell the row has no value for is muted, and the club and potential columns say
            // it in words, so an absent club is told apart from a club named "".
            None => match column {
                1 => (SharedString::from("no club"), true),
                5 => (SharedString::from("—"), true),
                _ => (SharedString::default(), true),
            },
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
            .id(("player-sort", col_ix))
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
        let message = if self.players.is_empty() {
            "The snapshot holds no player rows."
        } else {
            "No players match these filters."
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

/// The table state for a fresh row set, in the table's own order.
///
/// `gpui-component`'s own sorting stays off: it reorders nothing itself, it only reports the
/// click, and its arrow would compete with the one the delegate writes. The delegate does the
/// ordering, because only it knows which rows the filter kept.
pub fn state(
    players: Rc<Vec<PlayerView>>,
    visible: Rc<Vec<u32>>,
    window: &mut Window,
    cx: &mut Context<TableState<PlayerTable>>,
) -> TableState<PlayerTable> {
    // The table's own width is the window's: a reader who made the window narrow gets narrow
    // text columns and a pinned name, not a CA column squeezed to nothing.
    let available = f32::from(window.bounds().size.width);
    TableState::new(PlayerTable::new(players, visible, available), window, cx)
        .sortable(false)
        .col_movable(false)
}

/// A row count for the section header.
pub fn count_label(visible: usize, total: usize) -> String {
    if visible == total {
        format!("{total} players")
    } else {
        format!("{visible} of {total} players")
    }
}

/// The table's element type appears in `AnyElement` positions; keeping the alias here means
/// the window code does not name the component's generics.
pub type PlayerTableState = TableState<PlayerTable>;

#[cfg(test)]
mod tests {
    use super::*;
    use fm_store::PlayerRow;

    fn player(name: &str, age: Option<i64>, club: Option<&str>) -> PlayerView {
        PlayerView::new(PlayerRow {
            uid: 1,
            name: String::from(name),
            club: club.map(String::from),
            age,
            current_ability: 100,
            potential_ability: None,
            positions: Vec::new(),
        })
    }

    /// Rows 0, 1 and 2 in the order the catalog emitted them.
    fn roster() -> PlayerTable {
        let players = vec![
            player("Ada", Some(30), Some("Zeta FC")),
            player("Bo", None, None),
            player("Cy", Some(9), Some("alpha United")),
        ];
        PlayerTable::new(Rc::new(players), Rc::new(vec![0, 1, 2]), 1200.)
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
            state(Rc::new(players), Rc::new(vec![0, 1, 2]), window, cx)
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

        // A new row set rebuilds the delegate, and a rebuilt table is in its own order.
        let fresh = roster();
        assert_eq!(fresh.sort.column(), None);
        assert_eq!(names(&fresh), ["Ada", "Bo", "Cy"]);
    }
}
