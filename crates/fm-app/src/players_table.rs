//! The virtualized players table.
//!
//! `gpui-component`'s table asks its delegate for a cell only when that cell is on screen, so
//! the 77,205 rows cost a scroll-sized slice of work. The delegate keeps the row set and the
//! filtered indices, which the window replaces whenever a filter changes.

use std::rc::Rc;

use gpui::{App, Context, IntoElement, SharedString, Window, div, prelude::*, px};
use gpui_component::table::{Column, TableDelegate, TableState};
use gpui_component::ActiveTheme as _;

use crate::filters::PlayerView;

pub struct PlayerTable {
    players: Rc<Vec<PlayerView>>,
    pub visible: Rc<Vec<u32>>,
    columns: Vec<Column>,
}

impl PlayerTable {
    pub fn new(players: Rc<Vec<PlayerView>>, visible: Rc<Vec<u32>>) -> Self {
        let columns = vec![
            Column::new("name", "Name").width(px(300.)),
            Column::new("club", "Club").width(px(260.)),
            Column::new("positions", "Position").width(px(130.)),
            Column::new("age", "Age").width(px(64.)).text_right(),
            Column::new("ca", "CA").width(px(64.)).text_right(),
            Column::new("pa", "PA").width(px(64.)).text_right(),
        ];
        Self {
            players,
            visible,
            columns,
        }
    }

    fn cell(&self, row: usize, column: usize) -> (SharedString, bool) {
        let Some(player) = self
            .visible
            .get(row)
            .and_then(|index| self.players.get(*index as usize))
        else {
            return (SharedString::default(), true);
        };
        let row = &player.row;
        match column {
            0 => (row.name.clone().into(), false),
            1 => match &row.club {
                Some(club) => (club.clone().into(), false),
                None => ("no club".into(), true),
            },
            2 => (row.positions.join(", ").into(), false),
            3 => (
                row.age
                    .map(|age| age.to_string())
                    .unwrap_or_default()
                    .into(),
                false,
            ),
            4 => (row.current_ability.to_string().into(), false),
            5 => match row.potential_ability {
                Some(ability) => (ability.to_string().into(), false),
                None => ("—".into(), true),
            },
            _ => (SharedString::default(), true),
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

/// The table state for a fresh row set, with sorting off because the catalog order is the
/// reader's order and a sortable header would need its own ordering rules.
pub fn state(
    players: Rc<Vec<PlayerView>>,
    visible: Rc<Vec<u32>>,
    window: &mut Window,
    cx: &mut Context<TableState<PlayerTable>>,
) -> TableState<PlayerTable> {
    TableState::new(PlayerTable::new(players, visible), window, cx)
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
