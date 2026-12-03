//! The virtualized players table.
//!
//! `gpui-component`'s table asks its delegate for a cell only when that cell is on screen, so
//! the 77,205 rows cost a scroll-sized slice of work. The delegate keeps the row set and the
//! filtered indices, which the window replaces whenever a filter changes.
//!
//! A click on a column header orders the rows by that column. The order is kept beside the
//! filtered indices rather than over them, so a filter change reorders what it keeps and a new
//! row set — which rebuilds this delegate — starts from the table's own order.

use std::collections::HashSet;
use std::rc::Rc;

use gpui::{App, ClickEvent, Context, IntoElement, SharedString, Window, div, prelude::*, px};
use gpui_component::ActiveTheme as _;
use gpui_component::table::{Column, TableDelegate, TableState};

use crate::filters::PlayerView;
use crate::graphics::{self, Graphics};
use crate::panes::Sort;
use crate::table_width;

/// A row's height in rems: 32 px at the default scale, as the component's own medium rows.
const ROW_HEIGHT: gpui::Rems = gpui::Rems(2.);

/// The star's click target in the name cell; the name column grows by it and its gap.
const STAR_WIDTH: f32 = 20.;

/// The managed club's row tint: faint, and a hue the selection does not use.
fn my_club_tint(cx: &App) -> gpui::Hsla {
    cx.theme().success.opacity(0.08)
}

pub struct PlayerTable {
    players: Rc<Vec<PlayerView>>,
    /// The rows the filter keeps, in the table's own order: what a sort is applied to.
    filtered: Rc<Vec<u32>>,
    /// The same rows in the order the table shows them.
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    /// Only the selected save's human-managed club, matched by its numeric FM UID.
    highlight_club_uid: Option<u32>,
    columns: Vec<Column>,
    sort: Sort,
    /// The player the reader last clicked, by row uid. A row position names a different player
    /// after every filter or sort, so the selection is kept by uid and found again.
    selected_uid: Option<i64>,
    /// Whether the table's own row highlight was cleared by a reorder, so the delegate draws
    /// the selection itself on whichever row now holds that player.
    draws_selection: bool,
    /// The uids the reader starred in this career, drawn as a filled star in the name cell.
    shortlisted: Rc<HashSet<i64>>,
    /// What a click on a row's star does; the window owns the shortlist and its file.
    on_star: Option<StarHandler>,
}

/// Called with the uid of the player whose star was clicked.
pub type StarHandler = Rc<dyn Fn(i64, &mut Window, &mut App)>;

impl PlayerTable {
    pub fn new(
        players: Rc<Vec<PlayerView>>,
        visible: Rc<Vec<u32>>,
        graphics: Rc<Graphics>,
        available: f32,
        highlight_club_uid: Option<u32>,
    ) -> Self {
        // Measure actual values rather than splitting the viewport by percentage. The name is
        // pinned, so cap it according to the viewport to leave room to scroll other columns.
        // Club and position can be wider: they scroll sideways when the window is narrow.
        let mut observed = [0_f32; 3];
        for index in visible.iter().copied() {
            let Some(player) = players.get(index as usize) else {
                continue;
            };
            let row = &player.row;
            observed[0] = observed[0].max(table_width::text_width(&row.name));
            observed[1] = observed[1].max(table_width::text_width(
                row.club.as_deref().unwrap_or("no club"),
            ));
            // Avoid allocating joined position strings for every player in a large save.
            let positions = row
                .positions
                .iter()
                .map(|position| table_width::text_width(position))
                .sum::<f32>()
                + row.positions.len().saturating_sub(1) as f32 * 12.;
            observed[2] = observed[2].max(positions);
        }
        let name = table_width::fit(
            observed[0],
            "Name",
            34.,
            180.,
            (available - 150.).clamp(180., 640.),
        );
        let club = table_width::fit(observed[1], "Club", 34., 170., 620.);
        let positions = table_width::fit(observed[2], "Position", 0., 120., 330.);
        let columns = vec![
            // The star sits in the name cell, so the name column is wider by its width.
            Column::new("name", "Name")
                .width(px(name + STAR_WIDTH + 8.))
                .fixed_left(),
            Column::new("club", "Club").width(px(club)),
            Column::new("positions", "Position").width(px(positions)),
            Column::new("age", "Age").width(px(64.)).text_right(),
            Column::new("ca", "CA").width(px(64.)).text_right(),
            Column::new("pa", "PA").width(px(64.)).text_right(),
        ];
        // No column has been picked, so the rows the filter keeps are already the rows the
        // table shows: a fresh table opens in its own order.
        Self {
            players,
            graphics,
            highlight_club_uid,
            filtered: visible.clone(),
            visible,
            columns,
            sort: Sort::default(),
            selected_uid: None,
            draws_selection: false,
            shortlisted: Rc::new(HashSet::new()),
            on_star: None,
        }
    }

    /// Remember the clicked player; the table's own highlight is on his row until a reorder.
    pub fn select_uid(&mut self, uid: i64) {
        self.selected_uid = Some(uid);
        self.draws_selection = false;
    }

    /// The selected player's uid, wherever the current filter and sort put him.
    #[cfg(test)]
    pub fn selected_uid(&self) -> Option<i64> {
        self.selected_uid
    }

    /// The row the selected player is shown on now, if the filter still keeps him.
    #[cfg(test)]
    pub fn selected_row(&self) -> Option<usize> {
        let uid = self.selected_uid?;
        self.visible.iter().position(|&index| {
            self.players
                .get(index as usize)
                .is_some_and(|player| player.row.uid == uid)
        })
    }

    fn is_selected(&self, row: usize) -> bool {
        self.draws_selection
            && self.selected_uid.is_some_and(|uid| {
                self.visible
                    .get(row)
                    .and_then(|&index| self.players.get(index as usize))
                    .is_some_and(|player| player.row.uid == uid)
            })
    }

    /// The rows a filter keeps, in the order the current sort asks for. Every filter change
    /// comes through here, which is why the order outlives it.
    pub fn show(&mut self, visible: Rc<Vec<u32>>) {
        self.filtered = visible;
        self.visible = self.sorted();
    }

    pub fn set_graphics(&mut self, graphics: Rc<Graphics>) {
        self.graphics = graphics;
    }

    /// Whether the row's player is drawn starred.
    #[cfg(test)]
    pub fn is_starred_row(&self, row: usize) -> bool {
        self.row_at(row)
            .is_some_and(|(_, player)| self.shortlisted.contains(&player.uid))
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

    /// Resolve an event's visible row through the current filter and sort before launching
    /// a profile read. The on-disk key is UID, never the row's changing visual index.
    pub fn row_at(&self, row: usize) -> Option<(usize, &fm_store::PlayerRow)> {
        let index = *self.visible.get(row)? as usize;
        self.players.get(index).map(|player| (index, &player.row))
    }

    fn is_my_club(&self, row: usize) -> bool {
        self.highlight_club_uid.is_some_and(|club_uid| {
            self.visible
                .get(row)
                .and_then(|&index| self.players.get(index as usize))
                .is_some_and(|player| player.row.club_uid == Some(i64::from(club_uid)))
        })
    }

    pub fn overflows(&self, available: f32) -> bool {
        self.columns
            .iter()
            .map(|column| f32::from(column.width))
            .sum::<f32>()
            > available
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

    fn render_tr(
        &mut self,
        row: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(("row", row))
            .debug_selector(move || format!("player-row-{row}"))
            .relative()
            // The component sizes rows in pixels; a rem height grows with the interface scale,
            // so text at 125% does not spill over the row below or the header.
            .h(ROW_HEIGHT)
            .cursor_pointer()
            // Only rows that hold a player are striped: no blank filler rows below a short list.
            .when(row % 2 == 1, |line| line.bg(cx.theme().table_even))
            .when(self.is_my_club(row), |row| {
                // A tint of its own and a drawn rule rather than a left border: a border colour
                // would also paint the row's bottom border, and the selection's colour would
                // make a club row look selected.
                row.bg(my_club_tint(cx)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(3.))
                        .bg(cx.theme().success.opacity(0.7)),
                )
            })
            .when(self.is_selected(row), |row| row.bg(cx.theme().table_active))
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
        div()
            .id(("player-sort", col_ix))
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
        let Some(player) = self
            .visible
            .get(row)
            .and_then(|&index| self.players.get(index as usize))
        else {
            return div().child(text).into_any_element();
        };
        let portrait = match column {
            0 => Some(graphics::picture(
                player.row.unique_id.and_then(|uid| self.graphics.face(uid)),
                &player.row.name,
                26.,
                cx.theme().muted,
                cx.theme().muted_foreground,
            )),
            1 if player.row.club_uid.is_some() && player.row.club.is_some() => {
                Some(graphics::crest(
                    player.row.club_uid.and_then(|uid| self.graphics.club(uid)),
                    player.row.club.as_deref().unwrap_or_default(),
                    26.,
                    cx.theme().muted,
                    cx.theme().muted_foreground,
                ))
            }
            _ => None,
        };
        let star = (column == 0).then(|| {
            let uid = player.row.uid;
            let starred = self.shortlisted.contains(&uid);
            let on_star = self.on_star.clone();
            div()
                .id(("player-star", row))
                .debug_selector(move || format!("player-star-{row}"))
                .w(px(STAR_WIDTH))
                .flex_shrink_0()
                .text_center()
                .cursor_pointer()
                .text_color(if starred {
                    cx.theme().warning
                } else {
                    cx.theme().muted_foreground.opacity(0.6)
                })
                .hover(|star| star.text_color(cx.theme().warning))
                .child(if starred { "★" } else { "☆" })
                // The star is not a row click: it must not open the profile.
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if let Some(on_star) = &on_star {
                        on_star(uid, window, cx);
                    }
                })
        });
        match portrait {
            Some(portrait) => div()
                .w_full()
                .min_w(px(0.))
                .flex()
                .items_center()
                .gap_2()
                .children(star)
                .child(portrait)
                .when(column == 0 && self.is_my_club(row), |cell| {
                    cell.child(
                        div()
                            .size(px(6.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(cx.theme().success),
                    )
                })
                .child(div().flex_1().min_w(px(0.)).truncate().child(text))
                .into_any_element(),
            None => div()
                .truncate()
                .when(muted, |cell| cell.text_color(cx.theme().muted_foreground))
                .child(text)
                .into_any_element(),
        }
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
    graphics: Rc<Graphics>,
    sidebar_collapsed: bool,
    highlight_club_uid: Option<u32>,
    window: &mut Window,
    cx: &mut Context<TableState<PlayerTable>>,
) -> TableState<PlayerTable> {
    let available = crate::app::table_available_width(window, sidebar_collapsed);
    TableState::new(
        PlayerTable::new(players, visible, graphics, available, highlight_club_uid),
        window,
        cx,
    )
    .sortable(false)
    .col_movable(false)
}

/// Show the rows a filter keeps. When they differ from the rows shown, the table goes back to
/// its first row — the best matches of a sort are at the top — and the selection follows the
/// player rather than the row position.
pub fn show_rows(
    state: &mut PlayerTableState,
    visible: Rc<Vec<u32>>,
    cx: &mut Context<PlayerTableState>,
) {
    let unchanged = state.delegate().filtered == visible;
    state.delegate_mut().show(visible);
    if !unchanged {
        reordered(state, cx);
    }
    cx.notify();
}

/// After a sort or a new filter: the table's own selection names a row position, which now
/// holds someone else, so it is dropped and the delegate highlights the selected player's new
/// row; the view returns to the top so the first results are not hidden above the fold.
fn reordered(state: &mut PlayerTableState, cx: &mut Context<PlayerTableState>) {
    if state.selected_row().is_some() {
        state.clear_selection(cx);
    }
    let delegate = state.delegate_mut();
    delegate.draws_selection = delegate.selected_uid.is_some();
    state.scroll_to_row(0, cx);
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
        assert!(f32::from(table.columns[0].width) > 270.);
        assert!(f32::from(table.columns[1].width) > 350.);
        assert!(f32::from(table.columns[2].width) > 170.);
        assert!(
            table
                .columns
                .iter()
                .map(|column| f32::from(column.width))
                .sum::<f32>()
                > 620.,
            "columns should overflow horizontally instead of truncating to fit",
        );
        assert_eq!(f32::from(table.columns[3].width), 64.);
        assert!(table.columns.iter().all(|column| column.resizable));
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
                false,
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
}
