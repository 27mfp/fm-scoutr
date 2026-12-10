//! Drawing `fm tui`: one function from the state to a frame, so a test can draw into a
//! `TestBackend` and read the buffer back.
//!
//! Colour is a choice made once, in [`Theme`]. With it off, nothing is given a foreground or a
//! background: the cursor row is reversed and everything else is told apart by bold, dim and
//! underline, which is what `NO_COLOR` asks for.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Cell, Clear, Paragraph, Row, Table, TableState};

use super::app::{App, Comparison, FORM_LABELS, Form, Overlay, Profile, Status, View};
use crate::catalog_players::{COLUMNS, Request, SortKey, cells};
use crate::player_compare::{self, Mark};
use crate::table::grouped;

/// Whether the screen is coloured, and so how each kind of text is told apart.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub colour: bool,
}

impl Theme {
    fn tinted(self, colour: Color, plain: Modifier) -> Style {
        if self.colour {
            Style::new().fg(colour)
        } else {
            Style::new().add_modifier(plain)
        }
    }

    fn title(self) -> Style {
        self.tinted(Color::Cyan, Modifier::BOLD)
            .add_modifier(Modifier::BOLD)
    }

    fn header(self) -> Style {
        Style::new().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    }

    /// The row under the cursor.
    fn cursor(self) -> Style {
        Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD)
    }

    fn group(self) -> Style {
        self.tinted(Color::Cyan, Modifier::BOLD)
            .add_modifier(Modifier::BOLD)
    }

    fn lead(self) -> Style {
        self.tinted(Color::Green, Modifier::BOLD)
    }

    fn deficit(self) -> Style {
        self.tinted(Color::Red, Modifier::DIM)
    }

    fn star(self) -> Style {
        self.tinted(Color::Yellow, Modifier::BOLD)
    }

    fn marked(self) -> Style {
        self.tinted(Color::Magenta, Modifier::UNDERLINED)
    }

    fn error(self) -> Style {
        self.tinted(Color::Red, Modifier::BOLD)
            .add_modifier(Modifier::BOLD)
    }

    fn dim(self) -> Style {
        Style::new().add_modifier(Modifier::DIM)
    }

    fn key(self) -> Style {
        self.tinted(Color::Cyan, Modifier::BOLD)
    }
}

pub fn draw(frame: &mut Frame, app: &App, theme: Theme) {
    let [title, filters, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    frame.render_widget(
        Paragraph::new(Span::styled(title_text(app), theme.title())),
        title,
    );
    frame.render_widget(
        Paragraph::new(Span::styled(second_line(app), theme.dim())),
        filters,
    );
    match app.view {
        View::Snapshots => snapshots(frame, body, app, theme),
        View::Players => players(frame, body, app, theme),
        View::Profile => {
            if let Some(profile) = &app.profile {
                self::profile(frame, body, profile, app, theme);
            }
        }
        View::Compare => {
            if let Some(comparison) = &app.comparison {
                compare(frame, body, comparison, theme);
            }
        }
    }
    frame.render_widget(Paragraph::new(footer_line(app, theme)), footer);
    match &app.overlay {
        Overlay::None => {}
        Overlay::Help => help(frame, frame.area(), app.view, theme),
        Overlay::Search { .. } => search(frame, body, &app.request.name, theme),
        Overlay::Form(form) => self::form(frame, frame.area(), form, theme),
    }
}

// ---- header and footer ---------------------------------------------------------------------

fn count(number: usize) -> String {
    grouped(i64::try_from(number).unwrap_or(i64::MAX))
}

fn arrow(key: SortKey, reverse: bool) -> &'static str {
    if key.descending(reverse) {
        "▼"
    } else {
        "▲"
    }
}

fn title_text(app: &App) -> String {
    let Some(snapshot) = app
        .snapshot
        .as_ref()
        .filter(|_| app.view != View::Snapshots)
    else {
        return " Scoutr · snapshots".to_owned();
    };
    let mut text = format!(
        " Scoutr · {} · snapshot {} · {}",
        snapshot.save_name,
        snapshot.id,
        snapshot.game_date.as_deref().unwrap_or("no in-game date"),
    );
    match app.view {
        View::Players => {
            text += &format!(
                " · {} of {} players",
                count(app.rows.len()),
                count(app.players.len())
            );
            if let Some(key) = app.request.sort {
                text += &format!(" · {} {}", key.label(), arrow(key, app.request.reverse));
            }
            if app.only_starred {
                text += " · shortlist only";
            }
        }
        View::Profile => {
            if let Some(profile) = &app.profile {
                text += &format!(" · {}", profile.name);
            }
        }
        View::Compare => text += " · comparison",
        View::Snapshots => {}
    }
    text
}

/// What the filter holds, as the second line says it.
pub fn filter_summary(request: &Request) -> Vec<String> {
    let bound = |label: &str, min: &str, max: &str| match (min.is_empty(), max.is_empty()) {
        (true, true) => None,
        (false, true) => Some(format!("{label} ≥ {min}")),
        (true, false) => Some(format!("{label} ≤ {max}")),
        (false, false) => Some(format!("{label} {min}–{max}")),
    };
    let named = |label: &str, value: &str| (!value.is_empty()).then(|| format!("{label} {value}"));
    [
        named("name", &request.name),
        named("club", &request.club),
        named("position", &request.position),
        bound("CA", &request.min_ca, &request.max_ca),
        bound("PA", &request.min_pa, &request.max_pa),
        bound("age", &request.min_age, &request.max_age),
        bound("wage", "", &request.max_wage),
        bound("value", "", &request.max_value),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn second_line(app: &App) -> String {
    match app.view {
        View::Snapshots => " Choose a snapshot to browse; the newest is first.".to_owned(),
        View::Players => {
            let active = filter_summary(&app.request);
            if active.is_empty() {
                " No filter: / searches names, f filters, ? lists every key.".to_owned()
            } else {
                format!(" Filter: {}  (x clears)", active.join(" · "))
            }
        }
        View::Profile => " Archived profile; c compares it with another player.".to_owned(),
        View::Compare => {
            " The right side's lead over the left; green leads, red trails.".to_owned()
        }
    }
}

fn hints(app: &App) -> &'static [(&'static str, &'static str)] {
    if matches!(app.overlay, Overlay::Search { .. }) {
        return &[("Enter", "keep"), ("Esc", "cancel"), ("↑↓", "move")];
    }
    if matches!(app.overlay, Overlay::Form(_)) {
        return &[
            ("Tab", "next"),
            ("Enter", "apply"),
            ("^R", "clear all"),
            ("Esc", "cancel"),
        ];
    }
    match app.view {
        View::Snapshots => &[
            ("↑↓", "move"),
            ("Enter", "open"),
            ("L", "live"),
            ("?", "help"),
            ("q", "quit"),
        ],
        View::Players => &[
            ("↑↓", "move"),
            ("Enter", "profile"),
            ("L", "live"),
            ("/", "search"),
            ("f", "filter"),
            ("s", "sort"),
            ("r", "reverse"),
            ("c", "compare"),
            ("*", "star"),
            ("S", "shortlist"),
            ("?", "help"),
            ("q", "back"),
        ],
        View::Profile => &[
            ("↑↓", "scroll"),
            ("*", "star"),
            ("c", "compare"),
            ("?", "help"),
            ("Esc", "back"),
        ],
        View::Compare => &[("↑↓", "scroll"), ("?", "help"), ("Esc", "back")],
    }
}

fn footer_line(app: &App, theme: Theme) -> Line<'static> {
    if let Some(Status { text, error }) = &app.status {
        let style = if *error { theme.error() } else { Style::new() };
        return Line::from(Span::styled(format!(" {text}"), style));
    }
    let mut spans = vec![Span::raw(" ")];
    for (key, what) in hints(app) {
        spans.push(Span::styled((*key).to_owned(), theme.key()));
        spans.push(Span::raw(format!(" {what}  ")));
    }
    Line::from(spans)
}

// ---- the lists -----------------------------------------------------------------------------

fn snapshots(frame: &mut Frame, area: Rect, app: &App, theme: Theme) {
    let header = Row::new(["Id", "Career", "In-game date", "Imported", "Size", "Source"])
        .style(theme.header());
    let rows = app.snapshots.iter().map(|snapshot| {
        Row::new([
            Cell::from(Text::from(snapshot.id.to_string()).right_aligned()),
            Cell::from(snapshot.save_name.clone()),
            Cell::from(snapshot.game_date.clone().unwrap_or_else(|| "-".into())),
            Cell::from(snapshot.imported_at.clone()),
            Cell::from(
                Text::from(format!("{} MB", snapshot.size_bytes / 1_000_000)).right_aligned(),
            ),
            Cell::from(crate::table::home_relative(&snapshot.source)),
        ])
    });
    let table = Table::new(
        rows,
        [
            Constraint::Length(5),
            Constraint::Length(32),
            Constraint::Length(12),
            Constraint::Length(19),
            Constraint::Length(9),
            Constraint::Fill(1),
        ],
    )
    .header(header)
    .column_spacing(2)
    .row_highlight_style(theme.cursor());
    let mut state = TableState::default().with_selected(Some(app.picker));
    frame.render_stateful_widget(table, area, &mut state);
}

/// Column widths of the players table: the flags, then [`COLUMNS`] in order.
fn player_widths() -> [Constraint; 11] {
    [
        Constraint::Length(2),
        Constraint::Length(10),
        Constraint::Fill(3),
        Constraint::Fill(2),
        Constraint::Length(4),
        Constraint::Length(4),
        Constraint::Length(4),
        Constraint::Length(14),
        Constraint::Length(10),
        Constraint::Length(12),
        Constraint::Length(10),
    ]
}

/// The column of [`COLUMNS`] a sort key orders.
fn sorted_column(key: SortKey) -> usize {
    match key {
        SortKey::Name => 1,
        SortKey::Age => 3,
        SortKey::CurrentAbility => 4,
        SortKey::PotentialAbility => 5,
        SortKey::Wage => 7,
        SortKey::Value => 8,
        SortKey::ContractEnd => 9,
    }
}

fn is_number(column: usize) -> bool {
    COLUMNS[column].numeric
}

fn aligned(text: String, right: bool) -> Cell<'static> {
    let text = Text::from(text);
    Cell::from(if right { text.right_aligned() } else { text })
}

fn players(frame: &mut Frame, area: Rect, app: &App, theme: Theme) {
    let sorted = app.request.sort.map(|key| (sorted_column(key), key));
    let mut header = vec![Cell::from("")];
    for (at, column) in COLUMNS.iter().enumerate() {
        let mut title = column.header.to_string();
        if let Some((_, key)) = sorted.filter(|(sorted, _)| *sorted == at) {
            title += arrow(key, app.request.reverse);
        }
        header.push(aligned(title, is_number(at)));
    }
    let [head, rest] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    let height = usize::from(rest.height);
    app.table.follow(app.selected, app.rows.len(), height);
    let first = app.table.offset();
    let rows: Vec<Row> = app
        .rows
        .iter()
        .skip(first)
        .take(height)
        .map(|&index| {
            let player = &app.players[index as usize].row;
            let starred = app.starred.contains(&player.uid);
            let marked = app.marked == Some(player.uid);
            let flags = match (starred, marked) {
                (true, true) => "★◆",
                (true, false) => "★",
                (false, true) => "◆",
                (false, false) => "",
            };
            let flag_style = if starred {
                theme.star()
            } else {
                theme.marked()
            };
            let mut row = vec![Cell::from(Span::styled(flags, flag_style))];
            for (at, cell) in cells(player).into_iter().enumerate() {
                row.push(aligned(cell.unwrap_or_else(|| "-".into()), is_number(at)));
            }
            Row::new(row)
        })
        .collect();
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled("No player matches.", theme.dim())),
            rest,
        );
    }
    let widths = player_widths();
    frame.render_widget(
        Table::new(Vec::<Row>::new(), widths)
            .header(Row::new(header).style(theme.header()))
            .column_spacing(1),
        head,
    );
    let table = Table::new(rows, widths)
        .column_spacing(1)
        .row_highlight_style(theme.cursor());
    let mut state = TableState::default()
        .with_selected((!app.rows.is_empty()).then(|| app.selected.saturating_sub(first)));
    frame.render_stateful_widget(table, rest, &mut state);
}

// ---- a profile -----------------------------------------------------------------------------

/// One block of a profile: a group's heading and its label-and-value rows.
struct Section {
    title: &'static str,
    rows: Vec<(String, String)>,
}

fn sections(profile: &Profile) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for line in &profile.lines {
        let value =
            player_compare::shown(line, line.left.as_ref()).unwrap_or_else(|| "-".to_owned());
        match sections.last_mut() {
            Some(last) if last.title == line.group => last.rows.push((line.label.clone(), value)),
            _ => sections.push(Section {
                title: line.group,
                rows: vec![(line.label.clone(), value)],
            }),
        }
    }
    sections
}

fn section_lines(section: &Section, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        format!("[{}]", section.title),
        theme.group(),
    ))];
    for (label, value) in &section.rows {
        let used = label.chars().count() + value.chars().count();
        let gap = width.saturating_sub(used).max(1);
        lines.push(Line::from(vec![
            Span::raw(label.clone()),
            Span::raw(" ".repeat(gap)),
            Span::styled(value.clone(), Style::new().add_modifier(Modifier::BOLD)),
        ]));
    }
    lines.push(Line::default());
    lines
}

/// Deal the sections into `columns` columns, each to the shortest so far, so a screen wide
/// enough shows the identity and every attribute group at once.
fn deal(
    sections: &[Section],
    columns: usize,
    width: usize,
    theme: Theme,
) -> Vec<Vec<Line<'static>>> {
    let mut dealt: Vec<Vec<Line<'static>>> = vec![Vec::new(); columns];
    for section in sections {
        let shortest = (0..columns).min_by_key(|&at| dealt[at].len()).unwrap_or(0);
        dealt[shortest].extend(section_lines(section, width, theme));
    }
    dealt
}

fn profile(frame: &mut Frame, area: Rect, profile: &Profile, _app: &App, theme: Theme) {
    const GAP: u16 = 3;
    const WIDE: u16 = 34;
    let columns = usize::from(((area.width + GAP) / (WIDE + GAP)).clamp(1, 4));
    let gaps = u16::try_from(columns - 1).unwrap_or(0) * GAP;
    let width = usize::from(area.width.saturating_sub(gaps)) / columns;
    let dealt = deal(&sections(profile), columns, width, theme);
    let content = dealt.iter().map(Vec::len).max().unwrap_or(0);
    profile.scroll.fit(content, usize::from(area.height));
    let places = Layout::horizontal(vec![Constraint::Fill(1); columns])
        .spacing(GAP)
        .split(area);
    for (lines, place) in dealt.into_iter().zip(places.iter()) {
        let offset = u16::try_from(profile.scroll.offset()).unwrap_or(u16::MAX);
        frame.render_widget(Paragraph::new(lines).scroll((offset, 0)), *place);
    }
}

// ---- a comparison --------------------------------------------------------------------------

fn compare(frame: &mut Frame, area: Rect, comparison: &Comparison, theme: Theme) {
    let name = |value: Option<&serde_json::Value>, fallback: &str| {
        player_compare::cell(value).unwrap_or_else(|| fallback.to_owned())
    };
    let (left, right) = comparison.lines.first().map_or_else(
        || ("Left".to_owned(), "Right".to_owned()),
        |line| {
            (
                name(line.left.as_ref(), "Left"),
                name(line.right.as_ref(), "Right"),
            )
        },
    );
    let mut rows: Vec<Row> = Vec::new();
    let mut group = "";
    for line in comparison.lines.iter().skip(1) {
        if line.group != group {
            group = line.group;
            rows.push(Row::new([Cell::from(Span::styled(
                format!("[{group}]"),
                theme.group(),
            ))]));
        }
        let style = match line.mark() {
            Mark::Lead => theme.lead(),
            Mark::Deficit => theme.deficit(),
            Mark::Plain | Mark::Group => Style::new(),
        };
        let value = |value| player_compare::shown(line, value).unwrap_or_else(|| "-".to_owned());
        rows.push(Row::new([
            Cell::from(line.label.clone()),
            Cell::from(value(line.left.as_ref())),
            Cell::from(value(line.right.as_ref())),
            Cell::from(Text::from(line.difference_text()).right_aligned()).style(style),
        ]));
    }
    let [head, rest] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    comparison.scroll.fit(rows.len(), usize::from(rest.height));
    let widths = [
        Constraint::Length(22),
        Constraint::Length(28),
        Constraint::Length(28),
        Constraint::Length(13),
    ];
    frame.render_widget(
        Table::new(Vec::<Row>::new(), widths)
            .header(
                Row::new([
                    Cell::from("Field"),
                    Cell::from(left),
                    Cell::from(right),
                    Cell::from(Text::from("Diff").right_aligned()),
                ])
                .style(theme.header()),
            )
            .column_spacing(2),
        head,
    );
    let visible: Vec<Row> = rows
        .into_iter()
        .skip(comparison.scroll.offset())
        .take(usize::from(rest.height))
        .collect();
    frame.render_widget(Table::new(visible, widths).column_spacing(2), rest);
}

// ---- overlays ------------------------------------------------------------------------------

fn centred(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

/// An empty bordered box over whatever is behind it, and the room inside.
fn popup(frame: &mut Frame, place: Rect, title: &str, theme: Theme) -> Rect {
    frame.render_widget(Clear, place);
    let block = Block::bordered()
        .title(Span::styled(format!(" {title} "), theme.title()))
        .border_style(theme.dim());
    let inside = block.inner(place);
    frame.render_widget(block, place);
    inside
}

fn search(frame: &mut Frame, body: Rect, text: &str, theme: Theme) {
    let width = body.width.min(60);
    let place = Rect::new(
        body.x + (body.width - width) / 2,
        (body.y + body.height).saturating_sub(3),
        width,
        3.min(body.height),
    );
    let inside = popup(frame, place, "Search names", theme);
    frame.render_widget(Paragraph::new(text.to_owned()), inside);
    let column = u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
    frame.set_cursor_position((
        (inside.x + column).min(inside.x + inside.width.saturating_sub(1)),
        inside.y,
    ));
}

fn form(frame: &mut Frame, area: Rect, form: &Form, theme: Theme) {
    let place = centred(area, 46, FORM_LABELS.len() as u16 + 4);
    let inside = popup(frame, place, "Filter players", theme);
    let mut lines: Vec<Line> = FORM_LABELS
        .iter()
        .zip(&form.values)
        .enumerate()
        .map(|(at, (label, value))| {
            let label_style = if at == form.focus {
                theme.key()
            } else {
                Style::new()
            };
            Line::from(vec![
                Span::styled(format!("{label:<10}"), label_style),
                Span::raw(value.clone()),
            ])
        })
        .collect();
    lines.push(Line::default());
    lines.push(match &form.error {
        Some(wrong) => Line::from(Span::styled(wrong.clone(), theme.error())),
        None => Line::from(Span::styled(
            "Wage and value are in the catalog's raw units.",
            theme.dim(),
        )),
    });
    frame.render_widget(Paragraph::new(lines), inside);
    let column = u16::try_from(form.values[form.focus].chars().count()).unwrap_or(u16::MAX);
    frame.set_cursor_position((
        (inside.x + 10 + column).min(inside.x + inside.width.saturating_sub(1)),
        inside.y + form.focus as u16,
    ));
}

/// Every key, by screen.
fn help_lines(view: View) -> Vec<(&'static str, &'static str)> {
    let mut lines = match view {
        View::Snapshots => vec![
            ("↑ ↓  j k  PgUp PgDn", "move through the snapshots"),
            ("Enter", "browse the snapshot's players"),
            ("q  Esc", "quit"),
        ],
        View::Players => vec![
            ("↑ ↓  j k", "move one row"),
            (
                "PgUp PgDn  Home End",
                "move a page, or to either end (g G too)",
            ),
            ("Enter", "open the player's archived profile"),
            ("/", "search names as you type (Enter keeps, Esc cancels)"),
            ("f", "filter form: club, position, CA, PA, age, wage, value"),
            ("x", "clear the search and the filter"),
            ("s  r", "cycle the sort key; reverse it"),
            ("c", "mark a player, then another to compare them"),
            ("*", "star or unstar in the career's shortlist"),
            ("S", "show only the shortlist"),
            ("q  Esc", "back to the snapshots, or quit"),
        ],
        View::Profile => vec![
            ("↑ ↓  PgUp PgDn", "scroll"),
            ("*  c", "star the player; mark or compare"),
            ("q  Esc", "back to the players"),
        ],
        View::Compare => vec![
            ("↑ ↓  PgUp PgDn", "scroll"),
            ("q  Esc", "back to the players"),
        ],
    };
    lines.push(("L", "open the Live game panel"));
    lines.push(("Ctrl-C", "leave at once"));
    lines
}

fn help(frame: &mut Frame, area: Rect, view: View, theme: Theme) {
    let lines = help_lines(view);
    let place = centred(area, 78, lines.len() as u16 + 4);
    let inside = popup(frame, place, "Keys", theme);
    let mut text: Vec<Line> = lines
        .into_iter()
        .map(|(keys, what)| {
            Line::from(vec![
                Span::styled(format!("{keys:<22}"), theme.key()),
                Span::raw(what),
            ])
        })
        .collect();
    text.push(Line::default());
    text.push(Line::from(Span::styled(
        "Any key closes this.",
        theme.dim(),
    )));
    frame.render_widget(Paragraph::new(text).alignment(Alignment::Left), inside);
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::KeyCode;
    use serde_json::{Value, json};

    use super::super::app::tests::{browser, ch, ctrl, players, press, snapshot};
    use super::*;
    use crate::player_compare::lines;

    fn render(app: &App, width: u16, height: u16, colour: bool) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| draw(frame, app, Theme { colour }))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn rows(buffer: &Buffer) -> Vec<String> {
        let area = buffer.area;
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    fn screen(app: &App, width: u16, height: u16) -> Vec<String> {
        rows(&render(app, width, height, true))
    }

    fn row_with<'a>(screen: &'a [String], needle: &str) -> (usize, &'a String) {
        screen
            .iter()
            .enumerate()
            .find(|(_, row)| row.contains(needle))
            .unwrap_or_else(|| panic!("no row holds {needle:?} in\n{}", screen.join("\n")))
    }

    /// The style of the last visible character of the row holding `needle`.
    fn last_cell_style(buffer: &Buffer, needle: &str) -> Style {
        let screen = rows(buffer);
        let (y, row) = row_with(&screen, needle);
        let end = row.trim_end().chars().count() - 1;
        buffer[(end as u16, y as u16)].style()
    }

    fn profile_json(name: &str, current: i64, pace: i64, wage: i64) -> Value {
        json!({
            "name": name,
            "club_name": "SL Benfica",
            "age": 21,
            "ability": {"current": current, "potential": 170},
            "natural_positions": ["DC", "DM"],
            "contract": {"wage": wage, "end": "2030-06-30"},
            "attributes": {"pace": pace, "passing": 12},
        })
    }

    #[test]
    fn the_players_table_shows_the_columns_the_text_listing_does() {
        let mut app = browser();
        app.set_starred(HashSet::from([3]));
        let screen = screen(&app, 120, 12);
        let text = screen.join("\n");
        for needle in [
            "snapshot 7",
            "Career 7",
            "4 of 4 players",
            "CA ▼",
            "UID",
            "Positions",
            "Contract",
            "Bruno Brito",
            "Porto",
            "30,000",
            "3,000,000",
            "2030-06-30",
        ] {
            assert!(text.contains(needle), "{needle:?} missing from\n{text}");
        }
        // Strongest first, and the star sits on its player's row.
        assert!(row_with(&screen, "Bruno").0 < row_with(&screen, "Ana").0);
        assert!(row_with(&screen, "Carla").1.contains('★'));
        assert!(!row_with(&screen, "Bruno").1.contains('★'));
        assert!(row_with(&screen, "CA▼").1.contains("UID"));
    }

    #[test]
    fn the_cursor_row_is_reversed_with_or_without_colour() {
        let mut app = browser();
        app.key(ch('j'));
        for colour in [true, false] {
            let buffer = render(&app, 120, 12, colour);
            let (y, _) = row_with(&rows(&buffer), "Carla");
            assert!(buffer[(10, y as u16)].modifier.contains(Modifier::REVERSED));
            let (other, _) = row_with(&rows(&buffer), "Bruno");
            assert!(
                !buffer[(10, other as u16)]
                    .modifier
                    .contains(Modifier::REVERSED)
            );
        }
    }

    #[test]
    fn without_colour_no_cell_has_a_foreground_or_a_background() {
        let mut app = browser();
        app.set_starred(HashSet::from([3]));
        app.marked = Some(2);
        app.request.club = "Ben".into();
        for overlay in [None, Some('?'), Some('f'), Some('/')] {
            if let Some(key) = overlay {
                app.key(ch(key));
            }
            let buffer = render(&app, 120, 24, false);
            assert!(
                buffer
                    .content()
                    .iter()
                    .all(|cell| cell.fg == Color::Reset && cell.bg == Color::Reset),
                "colour leaked with overlay {overlay:?}"
            );
            app.key(press(KeyCode::Esc));
        }
        let coloured = render(&app, 120, 24, true);
        assert!(
            coloured
                .content()
                .iter()
                .any(|cell| cell.fg != Color::Reset)
        );
    }

    #[test]
    fn a_star_is_yellow_and_a_mark_is_told_apart_from_it() {
        let mut app = browser();
        app.set_starred(HashSet::from([3]));
        app.marked = Some(1);
        let buffer = render(&app, 120, 12, true);
        let screen = rows(&buffer);
        let (y, _) = row_with(&screen, "Carla");
        assert_eq!(buffer[(0, y as u16)].fg, Color::Yellow);
        let (y, row) = row_with(&screen, "Ana");
        assert!(row.starts_with('◆'));
        assert_eq!(buffer[(0, y as u16)].fg, Color::Magenta);
    }

    #[test]
    fn the_table_scrolls_to_keep_the_cursor_in_view() {
        let mut app = App::new(vec![snapshot(7)]);
        let many: Vec<_> = (1..=60)
            .map(|uid| {
                super::super::app::tests::row(uid, &format!("Player {uid:02}"), "Club", 200 - uid)
            })
            .map(fm_store::filters::PlayerView::new)
            .collect();
        app.open(snapshot(7), many, HashSet::new());
        let first = screen(&app, 100, 10);
        assert!(first.join("\n").contains("Player 01"));
        app.key(ch('G'));
        let last = screen(&app, 100, 10);
        let text = last.join("\n");
        assert!(
            text.contains("Player 60") && !text.contains("Player 01"),
            "{text}"
        );
        let (y, _) = row_with(&last, "Player 60");
        let buffer = render(&app, 100, 10, true);
        assert!(buffer[(10, y as u16)].modifier.contains(Modifier::REVERSED));
        app.key(press(KeyCode::Home));
        assert!(screen(&app, 100, 10).join("\n").contains("Player 01"));
    }

    #[test]
    fn the_filter_line_says_what_is_active_and_an_empty_result_says_so() {
        let mut app = browser();
        assert!(screen(&app, 120, 10)[1].contains("No filter"));
        app.request.club = "Ben".into();
        app.request.min_ca = "100".into();
        app.request.max_wage = "50000".into();
        app.set_matched(Vec::new());
        let screen = screen(&app, 120, 10);
        assert!(
            screen[1].contains("club Ben · CA ≥ 100 · wage ≤ 50000"),
            "{}",
            screen[1]
        );
        assert!(screen.join("\n").contains("No player matches."));
        assert!(screen[0].contains("0 of 4 players"));
    }

    #[test]
    fn the_picker_lists_the_snapshots_with_the_cursor_on_one() {
        let mut app = App::new(vec![snapshot(9), snapshot(7)]);
        app.key(ch('j'));
        let buffer = render(&app, 120, 10, true);
        let screen = rows(&buffer);
        assert!(screen[0].contains("snapshots"));
        let (y, row) = row_with(&screen, "Career 7");
        assert!(row.contains("2026-08-01") && row.contains("400 MB"));
        assert!(buffer[(10, y as u16)].modifier.contains(Modifier::REVERSED));
        assert!(
            !buffer[(10, row_with(&screen, "Career 9").0 as u16)]
                .modifier
                .contains(Modifier::REVERSED)
        );
    }

    #[test]
    fn a_profile_groups_the_player_ability_contract_and_attributes() {
        let mut app = browser();
        let json = profile_json("Bruno Brito", 130, 15, 1_900);
        app.show_profile(2, "Bruno Brito".into(), lines(&json, &json));
        let screen = screen(&app, 130, 30);
        let text = screen.join("\n");
        for needle in [
            "Bruno Brito",
            "[Player]",
            "[Ability]",
            "[Contract]",
            "[Physical]",
            "[Technical]",
        ] {
            assert!(text.contains(needle), "{needle:?} missing from\n{text}");
        }
        assert!(row_with(&screen, "Current ability").1.contains("130"));
        assert!(row_with(&screen, "Wage").1.contains("1,900"));
        assert!(row_with(&screen, "Pace").1.contains("15"));
        assert!(screen[0].contains("Bruno Brito"));
    }

    #[test]
    fn a_narrow_screen_stacks_the_profile_in_one_column_and_scrolls() {
        let mut app = browser();
        let json = profile_json("Bruno Brito", 130, 15, 1_900);
        app.show_profile(2, "Bruno Brito".into(), lines(&json, &json));
        let top = screen(&app, 40, 12).join("\n");
        assert!(
            top.contains("[Player]") && !top.contains("[Hidden]"),
            "{top}"
        );
        app.key(press(KeyCode::End));
        let bottom = screen(&app, 40, 12).join("\n");
        assert!(
            bottom.contains("[Hidden]") && !bottom.contains("[Player]"),
            "{bottom}"
        );
    }

    fn compared() -> App {
        let mut app = browser();
        let left = profile_json("Ana Alves", 140, 15, 1_000);
        let right = profile_json("Bia Brito", 150, 12, 1_900);
        app.show_comparison(lines(&left, &right));
        app
    }

    #[test]
    fn a_comparison_colours_only_the_differences_where_more_is_better() {
        let app = compared();
        let buffer = render(&app, 110, 120, true);
        let screen = rows(&buffer);
        let header = &screen[2];
        assert!(
            header.contains("Ana Alves") && header.contains("Bia Brito"),
            "{header}"
        );
        let (_, current) = row_with(&screen, "Current ability");
        assert!(current.trim_end().ends_with("+10"));
        assert_eq!(
            last_cell_style(&buffer, "Current ability").fg,
            Some(Color::Green)
        );
        assert!(row_with(&screen, "Pace").1.trim_end().ends_with("-3"));
        assert_eq!(last_cell_style(&buffer, "Pace").fg, Some(Color::Red));
        // Wage differs by 900 but more is not better, so it only differs.
        let (_, wage) = row_with(&screen, "Wage");
        assert!(wage.trim_end().ends_with("+900"));
        assert_eq!(last_cell_style(&buffer, "Wage").fg, Some(Color::Reset));
        assert!(row_with(&screen, "Passing").1.trim_end().ends_with("12"));
        assert_eq!(last_cell_style(&buffer, "Passing").fg, Some(Color::Reset));
    }

    #[test]
    fn a_difference_of_tens_of_millions_is_not_cut() {
        let mut app = browser();
        let left = profile_json("Ana Alves", 140, 15, 1_000);
        let mut right = profile_json("Bia Brito", 150, 12, 1_900);
        left_value(&mut right, 209_644_832);
        let mut left = left;
        left_value(&mut left, 131_808_008);
        app.show_comparison(lines(&left, &right));
        let text = screen(&app, 110, 120).join("\n");
        assert!(text.contains("+77,836,824"), "{text}");
    }

    fn left_value(profile: &mut Value, value: i64) {
        profile["transfer_value"] = json!(value);
    }

    #[test]
    fn without_colour_a_lead_is_bold_and_a_deficit_dim() {
        let buffer = render(&compared(), 110, 120, false);
        assert!(
            last_cell_style(&buffer, "Current ability")
                .add_modifier
                .contains(Modifier::BOLD)
        );
        assert!(
            last_cell_style(&buffer, "Pace")
                .add_modifier
                .contains(Modifier::DIM)
        );
        assert!(
            !last_cell_style(&buffer, "Wage")
                .add_modifier
                .contains(Modifier::BOLD)
        );
    }

    #[test]
    fn the_overlays_name_themselves_and_the_search_shows_its_text() {
        let mut app = browser();
        app.key(ch('?'));
        let help = screen(&app, 120, 30).join("\n");
        assert!(
            help.contains("Keys") && help.contains("star or unstar") && help.contains("Ctrl-C")
        );
        app.key(ch('q'));
        app.key(ch('f'));
        let form = screen(&app, 120, 30).join("\n");
        for needle in ["Filter players", "Club", "Max value", "Position"] {
            assert!(form.contains(needle), "{needle:?} missing from\n{form}");
        }
        app.key(press(KeyCode::Esc));
        app.key(ch('/'));
        app.key(ch('b'));
        app.key(ch('r'));
        let search = screen(&app, 120, 30);
        assert!(search.join("\n").contains("Search names"));
        assert!(row_with(&search, "│br").1.contains("│br"));
        app.key(ctrl('u'));
    }

    #[test]
    fn a_form_error_and_a_status_message_are_shown_in_red() {
        let mut app = browser();
        app.key(ch('f'));
        app.key(press(KeyCode::Tab));
        app.key(press(KeyCode::Tab));
        app.key(ch('x'));
        app.key(press(KeyCode::Enter));
        let buffer = render(&app, 120, 30, true);
        let screen = rows(&buffer);
        let (y, row) = row_with(&screen, "Min CA");
        assert!(row.contains('x'));
        let error_row = screen
            .iter()
            .enumerate()
            .skip(y)
            .find(|(_, row)| {
                row.contains("CA") && !row.contains("Min CA") && !row.contains("Max CA")
            })
            .map(|(y, _)| y);
        assert!(
            error_row.is_some(),
            "the refusal is named\n{}",
            screen.join("\n")
        );
        app.key(press(KeyCode::Esc));
        app.fail("could not write the shortlist");
        let buffer = render(&app, 120, 10, true);
        let screen = rows(&buffer);
        let last = screen.len() - 1;
        assert!(screen[last].contains("could not write"));
        assert_eq!(buffer[(2, last as u16)].fg, Color::Red);
    }

    #[test]
    fn a_tiny_screen_draws_every_view_without_panicking() {
        let mut app = browser();
        app.key(ch('?'));
        let _ = render(&app, 10, 3, true);
        app.key(ch('q'));
        app.key(ch('f'));
        let _ = render(&app, 20, 6, false);
        app.key(press(KeyCode::Esc));
        app.key(ch('/'));
        let _ = render(&app, 1, 1, true);
        app.key(press(KeyCode::Esc));
        let _ = render(&App::new(Vec::new()), 30, 5, true);
        let _ = render(&compared(), 12, 4, true);
        let json = profile_json("A", 1, 1, 1);
        let mut app = browser();
        app.show_profile(1, "A".into(), lines(&json, &json));
        let _ = render(&app, 5, 2, true);
        let _ = players();
    }
}
