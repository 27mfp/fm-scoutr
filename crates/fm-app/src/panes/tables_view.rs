//! The Tables tab: one table of the selected save, read out of the save file itself.
//!
//! Nothing here opens a save, decodes a table or reads the catalog: the window starts each read
//! on a worker thread and hands the rows back through this module. What lives here is the
//! pane's state — the picked table, the read in flight, the row whose detail is open, the order
//! a header click put the list in, the season the history table is narrowed to — and every pure
//! rule that turns one row's JSON into the lines the pane shows: the leading fields of a list
//! line, the full field list of the detail pane with its nesting, the shortening of a value, and
//! the order the rows stand in. That keeps the shape of every line testable without a window.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::{Map, Value};

use crate::labels;
use crate::panes::Sort;

/// How many rows one read keeps. The pane is for reading a table, not for paging through one: a
/// couple of hundred rows scroll, while the summary still counts every row the table holds.
pub const ROW_CAP: usize = 200;

/// The table a fresh pane picks, and the one most readers open the tab for.
pub const DEFAULT_TABLE: &str = "players";

/// The only table whose rows carry a season, and so the only one the pane offers a season for.
/// The current season's statistics are that season by construction, and the other thirty tables
/// hold no season at all.
pub const SEASON_TABLE: &str = "player-season-history";

/// The button that reads every season of the history table rather than one.
pub const ALL_SEASONS: &str = "All seasons";

/// How many of a row's fields its line in the list leads with, in the JSON's own order.
pub const ROW_FIELDS: usize = 6;

/// How many characters of one value a row's line keeps: enough to recognise it, not enough to
/// push the rest of the row off the line.
pub const VALUE_CHARS: usize = 48;

/// How many characters of one value a list cell keeps.
pub const CELL_CHARS: usize = 28;

/// A list column's width for a cell of `chars` characters at the list's small text size.
pub fn column_width(chars: usize) -> f32 {
    (chars.clamp(3, CELL_CHARS) as f32) * 7.0 + 12.0
}

/// What one level of a nested object indents in the detail pane.
pub const INDENT: f32 = 14.0;

/// One line of the detail pane: the field's text, and how deep the object it belongs to sits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldLine {
    pub depth: usize,
    pub text: String,
}

/// One row of a table as the pane shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The row's position in the table, from zero. The list and the detail number it from one.
    pub index: usize,
    /// The line the list shows: the leading fields, `key=value`, shortened.
    pub line: String,
    /// Every field of the row, in the JSON's own order, nested objects split out by depth.
    pub fields: Vec<FieldLine>,
    /// The row's own fields by name, as a sort reads them: the value as text, `None` where the
    /// row holds null or has no such field.
    pub values: Vec<(String, Option<String>)>,
    /// Why the row is not shown field by field, when it could not be read as an object.
    pub note: Option<String>,
    /// The row exactly as the reader wrote it, for a row with no fields to show.
    pub raw: Option<String>,
}

/// The chooser's label, the same whether the table list is open or folded.
pub const PICKER_LABEL: &str = "Choose table";

/// What one read produced: the summary `read_limited` wrote, and the rows it kept.
#[derive(Debug, Clone, PartialEq)]
pub struct TableData {
    pub summary: String,
    pub rows: Vec<Row>,
    /// Each row's values under [`TableData::headers`], shortened, so a list line is a row of
    /// cells under its header rather than one `key=value` string beside it.
    pub cells: Vec<Vec<String>>,
    /// Each header column's width in pixels, from its longest label or cell.
    pub widths: Vec<f32>,
}

/// What the pane holds for the picked table of the selected save.
#[derive(Debug, Clone, PartialEq)]
pub enum TableState {
    /// Nothing has been read for this save and table yet.
    Idle,
    /// A worker thread is reading the table.
    Reading { table: &'static str },
    /// The rows, and the summary the reader wrote for them.
    Ready { data: Rc<TableData> },
    /// The read stopped; the picker stays usable and the message stays in the pane.
    Failed { table: &'static str, error: String },
}

/// The Tables pane's state. It outlives a visit to the tab, so leaving and coming back shows the
/// rows that were read rather than decoding the table again.
pub struct TablesView {
    /// The save the pane was pointed at: another save forgets what was read.
    save: Option<PathBuf>,
    /// The table the picker marks.
    table: &'static str,
    picker_open: bool,
    state: TableState,
    /// The row whose detail is open, by position in the read.
    selected: Option<usize>,
    /// The order the list stands in: the leading field a header click picked, if any. Part of
    /// the pane, so it survives opening one row's detail and is lost only when the rows are
    /// replaced, which is when the fields a sort can pick by change too.
    sort: Sort,
    /// The save's own in-game year, which is the season the history table opens on. `None` where
    /// the save's date could not be read, which opens the table on every season.
    save_year: Option<u16>,
    /// The season the pane asked the history table for: `None` reads all of them. The other
    /// thirty tables hold no season, so it is `Some` only for [`SEASON_TABLE`].
    season: Option<u16>,
    /// The seasons the save's history table holds, newest first, once the save has been walked
    /// for them. Walked once per save rather than once per picker click.
    seasons: Option<Vec<u16>>,
    /// The row list's scroll position, so opening a row's detail does not scroll it away.
    pub rows_scroll: gpui::ScrollHandle,
}

impl Default for TablesView {
    fn default() -> Self {
        Self::new()
    }
}

impl TablesView {
    pub fn new() -> Self {
        Self {
            save: None,
            table: DEFAULT_TABLE,
            picker_open: false,
            state: TableState::Idle,
            selected: None,
            sort: Sort::default(),
            save_year: None,
            season: None,
            seasons: None,
            rows_scroll: gpui::ScrollHandle::new(),
        }
    }

    /// The table the picker marks.
    pub fn table(&self) -> &'static str {
        self.table
    }

    /// Whether the full table list is visible.
    pub fn picker_open(&self) -> bool {
        self.picker_open
    }

    pub fn toggle_picker(&mut self) {
        self.picker_open = !self.picker_open;
    }

    /// What the pane holds for it.
    pub fn state(&self) -> &TableState {
        &self.state
    }

    /// The row whose detail is open.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Where the list's order stands, for the header row to write.
    pub fn sort(&self) -> Sort {
        self.sort
    }

    /// The save's own in-game year, which the season picker offers first.
    pub fn save_year(&self) -> Option<u16> {
        self.save_year
    }

    /// The season the picked table is read with: `None` reads every season, which is what a
    /// table that holds no season is read with and what picking all seasons asks for.
    pub fn season(&self) -> Option<u16> {
        self.season
    }

    /// The seasons the picked table holds, newest first, once the save has been walked for them.
    pub fn seasons(&self) -> Option<&[u16]> {
        self.seasons.as_deref()
    }

    /// Whether the pane is showing the one table a season narrows and does not yet know which
    /// seasons it holds, which is when a read also walks the save for them.
    pub fn needs_seasons(&self) -> bool {
        self.table == SEASON_TABLE && self.seasons.is_none()
    }

    /// Take the seasons a worker walked out of the save, unless the pane has moved to another
    /// save. An empty list is taken too: a save whose archive could not be walked is not walked
    /// again for every click of the picker.
    pub fn take_seasons(&mut self, save: &Path, seasons: Vec<u16>) -> bool {
        if self.save.as_deref() != Some(save) {
            return false;
        }
        self.seasons = Some(seasons);
        true
    }

    /// Order the list by one of its leading fields, as a click on that header asks: the same
    /// field again reverses the order, and a third click gives the read's own order back.
    pub fn sort_by(&mut self, column: usize) {
        self.sort = self.sort.cycle(column);
    }

    /// The rows in the order the list shows them: the read's own order, or the one a header
    /// click asked for. A row is compared by the value that field holds, so the order follows
    /// what the detail pane would write for it, and a row without the field comes last.
    pub fn order(&self, data: &TableData) -> Vec<usize> {
        let rows: Vec<usize> = (0..data.rows.len()).collect();
        let Some(field) = self
            .sort
            .column()
            .and_then(|column| data.headers().get(column).copied())
        else {
            return rows;
        };
        let keys: Vec<Option<String>> = data
            .rows
            .iter()
            .map(|row| row.value(field).map(str::to_owned))
            .collect();
        self.sort.order(&rows, &keys)
    }

    /// Whether a read is running, which is what disables the picker.
    pub fn is_reading(&self) -> bool {
        matches!(self.state, TableState::Reading { .. })
    }

    /// Point the pane at a save and its in-game year, forgetting what was read of another one.
    /// Returns whether the save moved, which is when the caller has to read again.
    pub fn begin(&mut self, save: &Path, save_year: Option<u16>) -> bool {
        if self.save.as_deref() == Some(save) {
            return false;
        }
        self.save = Some(save.to_path_buf());
        self.picker_open = false;
        self.state = TableState::Idle;
        self.selected = None;
        self.save_year = save_year;
        self.season = self.opening_season(self.table);
        // Another save's seasons are not this save's.
        self.seasons = None;
        true
    }

    /// The season a table opens on: the save's own year for the one table whose rows carry a
    /// season, and nothing at all for every other table.
    fn opening_season(&self, table: &str) -> Option<u16> {
        if table == SEASON_TABLE {
            self.save_year
        } else {
            None
        }
    }

    /// The table to read: the picked one, unless the pane already shows it or is reading it. A
    /// pane whose last read failed offers the table again, so a failed read is one click away
    /// from another try rather than a dead pane.
    pub fn pending(&self) -> Option<&'static str> {
        match self.state {
            TableState::Reading { .. } | TableState::Ready { .. } => None,
            TableState::Idle | TableState::Failed { .. } => Some(self.table),
        }
    }

    /// Pick a table. Returns the table to read, or `None` when the click changed nothing.
    pub fn pick(&mut self, table: &'static str) -> Option<&'static str> {
        self.picker_open = false;
        if self.table == table && self.pending().is_none() {
            return None;
        }
        // Another table forgets the season the last one was read with, so a table that holds no
        // season cannot be read as if it did, and neither does retrying a failed read of the
        // same table: that keeps the season the reader chose.
        let moved = self.table != table;
        self.table = table;
        self.selected = None;
        self.state = TableState::Idle;
        if moved {
            self.season = self.opening_season(table);
        }
        Some(table)
    }

    /// Narrow the picked table to one season, or to all of them. Returns whether the click
    /// changed anything, which is when the caller has to read again.
    pub fn pick_season(&mut self, season: Option<u16>) -> bool {
        if self.table != SEASON_TABLE || self.season == season {
            return false;
        }
        self.season = season;
        self.selected = None;
        self.state = TableState::Idle;
        true
    }

    /// Record that the picked table is being read, and drop the detail of the last one.
    pub fn reading(&mut self, table: &'static str) {
        self.table = table;
        self.state = TableState::Reading { table };
        self.selected = None;
    }

    /// Take what a worker read, unless the pane has moved on to another save, table or season.
    /// Returns whether it was taken.
    pub fn finish(
        &mut self,
        save: &Path,
        table: &'static str,
        season: Option<u16>,
        rows: Vec<String>,
        summary: String,
    ) -> bool {
        if !self.holds(save, table) || self.season != season {
            return false;
        }
        self.state = TableState::Ready {
            data: Rc::new(TableData::new(summary, &rows)),
        };
        self.selected = None;
        self.rows_scroll.set_offset(gpui::Point::default());
        // The fields a sort can pick by belong to the rows that were just replaced.
        self.sort = Sort::default();
        true
    }

    /// Take a failed read. The picker keeps working: the message stays in the pane, beside a
    /// table list that is still clickable.
    pub fn failed(&mut self, save: &Path, table: &'static str, error: String) -> bool {
        if !self.holds(save, table) {
            return false;
        }
        self.state = TableState::Failed { table, error };
        self.selected = None;
        true
    }

    /// Open a row's detail, or close it when it is the one already open.
    pub fn select_row(&mut self, index: usize) {
        self.selected = match self.selected {
            Some(open) if open == index => None,
            _ => Some(index),
        };
    }

    /// Whether a read that just arrived is still the one the pane is waiting for.
    fn holds(&self, save: &Path, table: &'static str) -> bool {
        self.save.as_deref() == Some(save) && self.table == table
    }
}

impl TableData {
    /// The rows of one read, each parsed once: the list line and the detail of a row are built
    /// here rather than on every redraw.
    pub fn new(summary: String, lines: &[String]) -> Self {
        let rows: Vec<Row> = lines
            .iter()
            .enumerate()
            .map(|(index, line)| Row::new(index, line))
            .collect();
        let mut data = Self {
            summary,
            rows,
            cells: Vec::new(),
            widths: Vec::new(),
        };
        let headers: Vec<String> = data.headers().into_iter().map(String::from).collect();
        data.cells = data
            .rows
            .iter()
            .map(|row| {
                headers
                    .iter()
                    .map(|field| match row.value(field) {
                        Some(value) => shorten(value, CELL_CHARS),
                        None if row.values.iter().any(|(name, _)| name == field) => {
                            String::from("null")
                        }
                        None => String::new(),
                    })
                    .collect()
            })
            .collect();
        data.widths = headers
            .iter()
            .enumerate()
            .map(|(column, field)| {
                let widest = data
                    .cells
                    .iter()
                    .filter_map(|cells| cells.get(column))
                    .map(|cell| cell.chars().count())
                    .chain(std::iter::once(labels::label(field).chars().count() + 2))
                    .max()
                    .unwrap_or(4);
                column_width(widest)
            })
            .collect();
        data
    }

    /// The summary as the pane shows it: the reader's own words, with its leading row count
    /// grouped like every other count in the window (`77,205 rows decoded in …`).
    pub fn summary_text(&self) -> String {
        match self.counted() {
            Some(count) => {
                let digits = self.summary.trim_start();
                let rest = digits.trim_start_matches(|c: char| c.is_ascii_digit());
                format!(
                    "{}{rest}",
                    crate::preferences::group_thousands(count as i64)
                )
            }
            None => self.summary.clone(),
        }
    }

    /// How many rows the read counted, where its summary says so: `77205 rows decoded in …`.
    /// A reader that stops once it holds the rows the pane keeps counts only those.
    pub fn counted(&self) -> Option<usize> {
        let mut words = self.summary.split_whitespace();
        let count = words.next()?.parse().ok()?;
        (words.next()? == "rows").then_some(count)
    }

    /// The row whose detail is open.
    pub fn row(&self, index: usize) -> Option<&Row> {
        self.rows.get(index)
    }

    /// The fields the list leads with: the first readable row's own field names, as many as one
    /// line carries. This is what the header row is built from, so a header names a field the
    /// rows actually hold rather than one a table is expected to.
    pub fn headers(&self) -> Vec<&str> {
        self.rows
            .iter()
            .find(|row| !row.values.is_empty())
            .map(|row| {
                row.values
                    .iter()
                    .take(ROW_FIELDS)
                    .map(|(field, _)| field.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Row {
    /// One row of the reader's JSON lines. A row that does not parse as an object is kept with
    /// its raw text and a note, never dropped: the pane is where a reader finds out that a row
    /// is not what the table promised.
    pub fn new(index: usize, line: &str) -> Self {
        match serde_json::from_str::<Value>(line) {
            Ok(Value::Object(object)) => {
                let fields = field_lines(&object);
                let leading = leading_fields(&object);
                Self {
                    index,
                    line: if leading.is_empty() {
                        String::from("{}")
                    } else {
                        leading
                    },
                    fields,
                    values: row_values(&object),
                    note: None,
                    raw: None,
                }
            }
            Ok(other) => Self {
                index,
                line: shorten(&compact(&other), VALUE_CHARS),
                fields: Vec::new(),
                values: Vec::new(),
                note: Some(format!(
                    "the row is a JSON {}, not an object, so it has no fields",
                    kind(&other)
                )),
                raw: Some(String::from(line)),
            },
            Err(error) => Self {
                index,
                line: shorten(line, VALUE_CHARS),
                fields: Vec::new(),
                values: Vec::new(),
                note: Some(format!("the row did not parse as JSON: {error}")),
                raw: Some(String::from(line)),
            },
        }
    }

    /// The value one field holds as a sort compares it, `None` where the row has no such field
    /// or holds null there.
    fn value(&self, field: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(name, _)| name == field)
            .and_then(|(_, value)| value.as_deref())
    }
}

/// The row's own fields as a sort reads them: the value as text, numbers as themselves so that
/// 9 comes before 10, and `None` where the row holds null there.
fn row_values(object: &Map<String, Value>) -> Vec<(String, Option<String>)> {
    object
        .iter()
        .map(|(field, value)| {
            let text = match value {
                Value::Null => None,
                // A string is compared as its own text, without the quotes the pane writes
                // around it, so a name sorts by its letters.
                Value::String(text) => Some(text.clone()),
                other => Some(compact(other)),
            };
            (field.clone(), text)
        })
        .collect()
}

/// Every field of one object, in the JSON's own order. A nested object names itself on its own
/// line and its fields follow, one level deeper each time; an empty object and an array stay on
/// the line of the field that holds them, so `clauses[3]` does not unfold into forty lines.
pub fn field_lines(object: &Map<String, Value>) -> Vec<FieldLine> {
    let mut lines = Vec::new();
    push_fields(object, 0, &mut lines);
    lines
}

fn push_fields(object: &Map<String, Value>, depth: usize, out: &mut Vec<FieldLine>) {
    for (key, value) in object {
        match value {
            Value::Object(nested) if !nested.is_empty() => {
                out.push(FieldLine {
                    depth,
                    text: format!("{}:", labels::label(key)),
                });
                push_fields(nested, depth + 1, out);
            }
            other => out.push(FieldLine {
                depth,
                text: format!("{}={}", labels::label(key), shown(key, other)),
            }),
        }
    }
}

/// A value as the detail pane writes it: a string quoted as it was written, unless the field's
/// values are codes — a staff member's `job`, a season line's `kind` — which read as words.
fn shown(field: &str, value: &Value) -> String {
    match value {
        Value::String(text) => quote(&labels::value(field, text)),
        other => compact(other),
    }
}

/// A value on one line: a string quoted, a number and a bool as themselves, `null` as `null`,
/// an array as `[a, b]` and an object as `{key: value}`. Nothing is left out; nothing is
/// pretty-printed into a tree of its own.
pub fn compact(value: &Value) -> String {
    match value {
        Value::Null => String::from("null"),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => quote(text),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(compact).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(object) => format!(
            "{{{}}}",
            object
                .iter()
                .map(|(key, value)| format!("{key}: {}", compact(value)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// A string as the pane shows it: quoted, so an empty name or a name with a trailing space
/// cannot be mistaken for a missing value.
fn quote(text: &str) -> String {
    format!("{text:?}")
}

/// A row's line in the list: the first [`ROW_FIELDS`] fields, `key=value`, values shortened.
pub fn leading_fields(object: &Map<String, Value>) -> String {
    object
        .iter()
        .take(ROW_FIELDS)
        .map(|(key, value)| format!("{key}={}", shorten(&compact(value), VALUE_CHARS)))
        .collect::<Vec<_>>()
        .join("  ")
}

/// A value cut to `limit` characters with the cut marked. Counted in characters, so a
/// multi-byte name is never split in half.
pub fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut cut = text
        .chars()
        .take(limit.saturating_sub(1))
        .collect::<String>();
    cut.push('…');
    cut
}

/// What the pane says when the list holds every row the read kept. Where the read counted more
/// rows than it kept, the summary above holds the table's size; where it counted exactly the
/// cap, the reader stopped decoding there and the table may hold more, which the note says
/// instead of claiming the summary counts the whole table.
pub fn cap_note(shown: usize, cap: usize, counted: Option<usize>) -> Option<String> {
    if shown < cap {
        return None;
    }
    Some(match counted {
        Some(total) if total > shown => format!(
            "The list holds the first {cap} of the {} rows counted above.",
            crate::preferences::group_thousands(total as i64)
        ),
        _ => format!(
            "The list holds the first {cap} rows; the read stops decoding there, so the table may \
             hold more."
        ),
    })
}

/// What a JSON value is, for the note a row that is not an object carries.
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(text: &str) -> Map<String, Value> {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(object)) => object,
            other => panic!("{text} is not a JSON object: {other:?}"),
        }
    }

    fn texts(lines: &[FieldLine]) -> Vec<String> {
        lines
            .iter()
            .map(|line| format!("{}{}", "  ".repeat(line.depth), line.text))
            .collect()
    }

    #[test]
    fn every_field_is_listed_in_the_json_order_under_the_name_the_window_writes() {
        let row = object(r#"{"uid":7,"name":"Ada","note":null,"tags":[1,"two",null]}"#);
        assert_eq!(
            texts(&field_lines(&row)),
            [
                "UID=7",
                r#"Name="Ada""#,
                "Note=null",
                r#"Tags=[1, "two", null]"#,
            ]
        );
    }

    #[test]
    fn a_coded_value_is_written_as_its_label_beside_the_name_it_belongs_to() {
        let row = object(r#"{"player_uid":7,"kind":"non_competitive","job":"head_physio"}"#);
        assert_eq!(
            texts(&field_lines(&row)),
            [
                "Player UID=7",
                r#"Kind="Non Competitive""#,
                r#"Job="Head Physio""#,
            ]
        );
    }

    #[test]
    fn a_nested_object_is_split_out_one_level_per_depth() {
        let row = object(r#"{"uid":1,"profile":{"club":{"uid":3,"name":"City"},"empty":{}}}"#);
        assert_eq!(
            texts(&field_lines(&row)),
            [
                "UID=1",
                "Profile:",
                "  Club:",
                "    UID=3",
                r#"    Name="City""#,
                "  Empty={}",
            ]
        );
    }

    #[test]
    fn an_object_inside_an_array_stays_compact_on_its_line() {
        let row = object(r#"{"chain":[{"uid":1,"name":"A"},{"uid":2,"name":"B"}]}"#);
        assert_eq!(
            texts(&field_lines(&row)),
            [r#"Chain=[{uid: 1, name: "A"}, {uid: 2, name: "B"}]"#]
        );
    }

    #[test]
    fn a_row_line_leads_with_six_fields_and_none_beyond_them() {
        let row = object(r#"{"a":1,"b":2,"c":3,"d":4,"e":5,"f":"x","g":7}"#);
        assert_eq!(leading_fields(&row), r#"a=1  b=2  c=3  d=4  e=5  f="x""#);
    }

    #[test]
    fn a_long_value_is_shortened_without_losing_the_fields_after_it() {
        let row =
            object(r#"{"name":"a name far longer than one line of the row has room for","uid":7}"#);
        let line = leading_fields(&row);
        assert!(
            line.contains('…'),
            "the long value was not shortened: {line}"
        );
        assert!(
            !line.contains("room for"),
            "the tail of the long value was listed: {line}"
        );
        assert!(
            line.chars().count() <= "name=".len() + VALUE_CHARS + "  uid=7".len(),
            "the shortened value still fills the line: {line}"
        );
        assert!(
            line.contains("uid=7"),
            "the field after the long value was lost: {line}"
        );
    }

    #[test]
    fn shortening_counts_characters_and_marks_the_cut() {
        assert_eq!(shorten("abc", 3), "abc");
        assert_eq!(shorten("abcdef", 3), "ab…");
        assert_eq!(shorten("éééé", 2), "é…");
        assert_eq!(shorten("", 0), "");
    }

    #[test]
    fn a_row_that_does_not_parse_keeps_its_raw_text_and_a_note() {
        let row = Row::new(3, "{not json");
        assert_eq!(row.index, 3);
        assert_eq!(row.raw.as_deref(), Some("{not json"));
        assert!(
            row.note
                .as_deref()
                .is_some_and(|note| note.starts_with("the row did not parse")),
            "an unparsable row carries no note: {:?}",
            row.note
        );
        assert!(row.fields.is_empty());

        let scalar = Row::new(4, "17");
        assert_eq!(scalar.raw.as_deref(), Some("17"));
        assert!(
            scalar
                .note
                .as_deref()
                .is_some_and(|note| note.contains("number")),
            "a scalar row says what it is: {:?}",
            scalar.note
        );
    }

    #[test]
    fn rows_are_indexed_from_zero_and_none_is_dropped() {
        let data = TableData::new(
            String::from("3 rows decoded in 0.01 s"),
            &[
                String::from(r#"{"uid":1}"#),
                String::from("{oops"),
                String::from(r#"{"uid":3,"nested":{"a":1}}"#),
            ],
        );
        assert_eq!(data.rows.len(), 3);
        assert_eq!(
            data.rows.iter().map(|row| row.index).collect::<Vec<_>>(),
            [0, 1, 2]
        );
        assert_eq!(data.rows[0].line, "uid=1");
        assert!(data.rows[1].raw.is_some());
        assert_eq!(texts(&data.rows[2].fields), ["UID=3", "Nested:", "  A=1"]);
    }

    #[test]
    fn the_header_row_names_the_fields_the_rows_lead_with() {
        let data = TableData::new(
            String::from("2 rows decoded in 0.00 s"),
            &[
                String::from("{not json"),
                String::from(r#"{"uid":7,"name":"Ada","age":30}"#),
            ],
        );
        assert_eq!(
            data.headers(),
            ["uid", "name", "age"],
            "the header row is read off a row that failed to parse"
        );
        assert_eq!(
            data.rows[0].line, "{not json",
            "a header row was found in a row with no fields"
        );
    }

    #[test]
    fn a_header_click_orders_the_list_by_that_fields_value() {
        let data = TableData::new(
            String::from("3 rows decoded in 0.00 s"),
            &[
                String::from(r#"{"uid":10,"name":"Ada"}"#),
                String::from(r#"{"uid":9,"name":"bo"}"#),
                String::from(r#"{"uid":100,"name":"Cy"}"#),
            ],
        );
        let mut pane = TablesView::new();
        // The uid column, ordered as numbers rather than as text.
        pane.sort_by(0);
        assert_eq!(pane.order(&data), [1, 0, 2]);
        pane.sort_by(0);
        assert_eq!(pane.order(&data), [2, 0, 1]);
        pane.sort_by(0);
        assert_eq!(pane.order(&data), [0, 1, 2], "the read's own order");
    }

    #[test]
    fn a_row_without_the_sorted_field_comes_last_whichever_way_the_list_runs() {
        let data = TableData::new(
            String::from("3 rows decoded in 0.00 s"),
            &[
                String::from(r#"{"uid":1,"name":"Ada"}"#),
                String::from(r#"{"uid":2}"#),
                String::from(r#"{"uid":3,"name":"Cy"}"#),
            ],
        );
        let mut pane = TablesView::new();
        // The name column: the second row has no name at all.
        pane.sort_by(1);
        assert_eq!(pane.order(&data), [0, 2, 1]);
        pane.sort_by(1);
        assert_eq!(pane.order(&data), [2, 0, 1]);
    }

    #[test]
    fn another_table_drops_the_order_the_last_one_had() {
        let save = Path::new("/saves/a.fm");
        let mut pane = TablesView::new();
        pane.begin(save, None);
        pane.reading("players");
        pane.finish(
            save,
            "players",
            None,
            vec![String::from(r#"{"uid":7}"#), String::from(r#"{"uid":3}"#)],
            String::from("2 rows decoded in 0.00 s"),
        );
        pane.sort_by(0);
        assert_eq!(pane.sort().column(), Some(0));

        // Opening a row's detail is not a replacement: the order stands.
        pane.select_row(1);
        assert_eq!(pane.sort().column(), Some(0));

        pane.reading("clubs");
        pane.finish(
            save,
            "clubs",
            None,
            vec![String::from(r#"{"uid":7}"#)],
            String::from("1 rows decoded in 0.00 s"),
        );
        assert_eq!(pane.sort().column(), None, "a new read kept the old order");
    }

    #[test]
    fn the_pane_picks_players_by_default() {
        let pane = TablesView::new();
        assert_eq!(pane.table(), DEFAULT_TABLE);
        assert!(fm_core::tables::IMPLEMENTED.contains(&DEFAULT_TABLE));
        assert!(matches!(pane.state(), TableState::Idle));
        assert_eq!(pane.pending(), Some("players"));
    }

    #[test]
    fn the_cap_note_names_the_cap_only_when_the_list_stops_there() {
        assert_eq!(cap_note(ROW_CAP - 1, ROW_CAP, Some(199)), None);
        let note =
            cap_note(ROW_CAP, ROW_CAP, None).expect("a full list says it stopped at the cap");
        assert!(
            note.contains("200"),
            "the note does not name the cap: {note}"
        );
    }

    #[test]
    fn the_summary_groups_its_row_count() {
        let data = TableData::new(String::from("77137 rows decoded in 2.20 s"), &[]);
        assert_eq!(data.summary_text(), "77,137 rows decoded in 2.20 s");
        let data = TableData::new(String::from("season 2028 only"), &[]);
        assert_eq!(data.summary_text(), "season 2028 only");
    }

    #[test]
    fn the_cap_note_and_the_summary_agree_on_what_was_counted() {
        // The season read stops decoding at the cap: its summary counts 200, so the note must
        // not claim the summary counts the whole table.
        let stopped = TableData::new(
            String::from("200 rows decoded in 1.30 s; season 2028 only"),
            &[],
        );
        assert_eq!(stopped.counted(), Some(200));
        let note = cap_note(200, ROW_CAP, stopped.counted()).unwrap();
        assert!(note.contains("may hold more"), "{note}");
        assert!(!note.contains("counts all"), "{note}");
        // A reader that built its whole table counted every row; the note names that count.
        let whole = TableData::new(
            String::from("77205 rows decoded in 2.20 s; the first 200 of them kept"),
            &[],
        );
        let note = cap_note(200, ROW_CAP, whole.counted()).unwrap();
        assert!(note.contains("77,205 rows counted above"), "{note}");
        // A summary in another shape is not guessed at.
        let other = TableData::new(String::from("league tables read"), &[]);
        assert_eq!(other.counted(), None);
    }

    #[test]
    fn list_cells_line_up_under_the_headers() {
        let data = TableData::new(
            String::new(),
            &[
                String::from(r#"{"uid":1,"name":"Ana","club":null}"#),
                String::from(r#"{"uid":22,"club":"Benfica","name":"Rui"}"#),
            ],
        );
        assert_eq!(data.headers(), ["uid", "name", "club"]);
        assert_eq!(data.cells[0], ["1", "Ana", "null"]);
        // A row that writes its fields in another order still fills the columns by name.
        assert_eq!(data.cells[1], ["22", "Rui", "Benfica"]);
        assert_eq!(data.widths.len(), 3);
    }

    #[test]
    fn a_read_is_taken_only_while_the_pane_still_holds_its_save_and_table() {
        let save = Path::new("/saves/a.fm");
        let other = Path::new("/saves/b.fm");
        let mut pane = TablesView::new();
        pane.begin(save, None);
        pane.reading("players");

        assert!(!pane.finish(other, "players", None, Vec::new(), String::from("x")));
        assert!(!pane.finish(save, "clubs", None, Vec::new(), String::from("x")));
        assert!(matches!(pane.state(), TableState::Reading { .. }));

        assert!(pane.finish(
            save,
            "players",
            None,
            vec![String::from(r#"{"uid":1}"#)],
            String::from("1 rows decoded in 0.00 s"),
        ));
        assert!(matches!(pane.state(), TableState::Ready { .. }));
    }

    #[test]
    fn picking_another_table_reads_it_and_picking_the_shown_one_does_not() {
        let save = Path::new("/saves/a.fm");
        let mut pane = TablesView::new();
        pane.begin(save, None);
        pane.reading("players");
        pane.finish(
            save,
            "players",
            None,
            Vec::new(),
            String::from("0 rows decoded in 0.00 s"),
        );
        pane.select_row(2);
        assert_eq!(pane.selected(), Some(2));

        assert_eq!(pane.pick("players"), None, "the table shown was read again");
        assert_eq!(
            pane.selected(),
            Some(2),
            "a click on the shown table closed the detail"
        );

        assert_eq!(pane.pick("clubs"), Some("clubs"));
        assert_eq!(pane.table(), "clubs");
        assert_eq!(
            pane.selected(),
            None,
            "another table kept a detail from the last one"
        );
        assert_eq!(pane.pending(), Some("clubs"));
    }

    #[test]
    fn a_failed_read_keeps_the_picker_usable_and_the_table_retryable() {
        let save = Path::new("/saves/a.fm");
        let mut pane = TablesView::new();
        pane.begin(save, None);
        pane.reading("players");
        assert!(pane.failed(save, "players", String::from("no such file")));
        assert!(!pane.is_reading());
        assert!(matches!(pane.state(), TableState::Failed { .. }));
        assert_eq!(
            pane.pending(),
            Some("players"),
            "a failed table cannot be retried"
        );
        assert_eq!(pane.pick("clubs"), Some("clubs"));
        assert_eq!(pane.pending(), Some("clubs"));
    }

    #[test]
    fn another_save_forgets_the_rows_of_the_last_one() {
        let mut pane = TablesView::new();
        assert!(pane.begin(Path::new("/saves/a.fm"), None));
        assert!(!pane.begin(Path::new("/saves/a.fm"), None));
        pane.reading("players");
        pane.finish(
            Path::new("/saves/a.fm"),
            "players",
            None,
            vec![String::from(r#"{"uid":1}"#)],
            String::from("1 rows decoded in 0.00 s"),
        );
        assert!(pane.begin(Path::new("/saves/b.fm"), None));
        assert!(matches!(pane.state(), TableState::Idle));
        assert_eq!(pane.pending(), Some("players"));
    }

    #[test]
    fn the_history_table_opens_on_the_save_s_own_year_and_the_other_tables_hold_none() {
        let save = Path::new("/saves/a.fm");
        let mut pane = TablesView::new();
        pane.begin(save, Some(2028));

        // The table a fresh pane opens with carries no season, so nothing narrows it and there
        // is no season to walk the save for.
        assert_eq!(pane.table(), "players");
        assert_eq!(pane.season(), None);
        assert!(!pane.needs_seasons());

        assert_eq!(pane.pick(SEASON_TABLE), Some(SEASON_TABLE));
        assert_eq!(
            pane.season(),
            Some(2028),
            "the history table did not open on the save's own year"
        );
        assert!(
            pane.needs_seasons(),
            "the pane reads the history table without asking for its seasons"
        );

        // Another table forgets the season, and coming back to the history table opens it on the
        // save's year again rather than on the last season read.
        assert_eq!(pane.pick("players"), Some("players"));
        assert_eq!(pane.season(), None);
        assert!(!pane.needs_seasons());
        pane.pick(SEASON_TABLE);
        assert_eq!(pane.season(), Some(2028));
    }

    #[test]
    fn a_save_with_no_readable_year_opens_the_history_table_on_every_season() {
        let mut pane = TablesView::new();
        pane.begin(Path::new("/saves/a.fm"), None);
        pane.pick(SEASON_TABLE);
        assert_eq!(pane.season(), None);
        assert_eq!(pane.save_year(), None);
    }

    #[test]
    fn a_season_click_reads_the_same_table_again_and_a_late_read_of_another_season_is_dropped() {
        let save = Path::new("/saves/a.fm");
        let mut pane = TablesView::new();
        pane.begin(save, Some(2028));
        pane.pick(SEASON_TABLE);
        pane.reading(SEASON_TABLE);

        // All seasons, while the 2028 read is still in flight.
        assert!(pane.pick_season(None));
        assert_eq!(pane.season(), None);
        assert_eq!(
            pane.pending(),
            Some(SEASON_TABLE),
            "the seasons are not read with the table they narrow"
        );
        assert!(
            !pane.finish(
                save,
                SEASON_TABLE,
                Some(2028),
                Vec::new(),
                String::from("x")
            ),
            "a read of a season the pane left was taken"
        );

        pane.reading(SEASON_TABLE);
        assert!(pane.finish(
            save,
            SEASON_TABLE,
            None,
            Vec::new(),
            String::from("0 rows decoded in 0.00 s"),
        ));
        // A click on the season already read changes nothing, so nothing is read again.
        assert!(!pane.pick_season(None));
        // The season buttons belong to the one table that holds a season.
        pane.pick("players");
        assert!(!pane.pick_season(Some(2027)));
    }

    #[test]
    fn the_seasons_a_save_holds_are_taken_once_and_another_save_s_are_not() {
        let save = Path::new("/saves/a.fm");
        let mut pane = TablesView::new();
        pane.begin(save, Some(2028));
        pane.pick(SEASON_TABLE);
        assert_eq!(pane.seasons(), None);

        assert!(!pane.take_seasons(Path::new("/saves/b.fm"), vec![2028]));
        assert_eq!(pane.seasons(), None, "another save's seasons were taken");

        assert!(pane.take_seasons(save, vec![2028, 2027, 2026, 2025]));
        assert_eq!(pane.seasons(), Some([2028, 2027, 2026, 2025].as_slice()));
        assert!(
            !pane.needs_seasons(),
            "the seasons were walked again for a table the pane already knows"
        );

        // Coming back to the tab is the same save, so the season and its list stand.
        assert!(!pane.begin(save, Some(2028)));
        assert_eq!(pane.seasons(), Some([2028, 2027, 2026, 2025].as_slice()));
        // Another save forgets them, because they are that save's archive.
        assert!(pane.begin(Path::new("/saves/b.fm"), Some(2029)));
        assert_eq!(pane.seasons(), None);
        assert_eq!(pane.season(), Some(2029));
    }
}
