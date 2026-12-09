//! The Tables tab: reading, formatting, sorting, and inspecting one save table.

use crate::i18n::Language;
use crate::labels;
use crate::panes::Sort;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub const ROW_CAP: usize = 200;
pub const DEFAULT_TABLE: &str = "players";
pub const SEASON_TABLE: &str = "player-season-history";
pub const ALL_SEASONS: &str = "All seasons";
pub const ROW_FIELDS: usize = 6;
pub const VALUE_CHARS: usize = 48;
pub const CELL_CHARS: usize = 28;
pub const INDENT: f32 = 14.0;
pub const PICKER_LABEL: &str = "Choose table";

pub fn column_width(chars: usize) -> f32 {
    (chars.clamp(3, CELL_CHARS) as f32) * 7.0 + 12.0
}

macro_rules! def_types {
    ($( $item:item )+) => { $( $item )+ };
}

def_types! {
    #[derive(Debug, Clone, PartialEq, Eq)] pub struct FieldLine { pub depth: usize, pub text: String }
    #[derive(Debug, Clone, PartialEq, Eq)] pub struct Row { pub index: usize, pub line: String, pub fields: Vec<FieldLine>, pub values: Vec<(String, Option<String>)>, pub note: Option<String>, pub raw: Option<String> }
    #[derive(Debug, Clone, PartialEq)] pub struct TableData { pub summary: String, pub rows: Vec<Row>, pub cells: Vec<Vec<String>>, pub widths: Vec<f32> }
    #[derive(Debug, Clone, PartialEq, Default)] pub enum TableState { #[default] Idle, Reading { table: &'static str }, Ready { data: Rc<TableData> }, Failed { table: &'static str, error: String } }
    pub struct TablesView { save: Option<PathBuf>, table: &'static str, picker_open: bool, state: TableState, selected: Option<usize>, sort: Sort, save_year: Option<u16>, season: Option<u16>, seasons: Option<Vec<u16>>, pub rows_scroll: gpui::ScrollHandle }
}

impl Default for TablesView {
    fn default() -> Self {
        Self::new()
    }
}

macro_rules! getters {
    ($( $name:ident -> $ty:ty : |$s:ident| $body:expr );* $(;)?) => {
        $( pub fn $name(&self) -> $ty { let $s = self; $body } )*
    };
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
    getters! {
        table -> &'static str: |s| s.table;
        picker_open -> bool: |s| s.picker_open;
        state -> &TableState: |s| &s.state;
        selected -> Option<usize>: |s| s.selected;
        sort -> Sort: |s| s.sort;
        save_year -> Option<u16>: |s| s.save_year;
        season -> Option<u16>: |s| s.season;
        seasons -> Option<&[u16]>: |s| s.seasons.as_deref();
        needs_seasons -> bool: |s| s.table == SEASON_TABLE && s.seasons.is_none();
        is_reading -> bool: |s| matches!(s.state, TableState::Reading { .. });
        pending -> Option<&'static str>: |s| matches!(s.state, TableState::Idle | TableState::Failed { .. }).then_some(s.table);
    }
    pub fn toggle_picker(&mut self) {
        self.picker_open = !self.picker_open;
    }
    pub fn sort_by(&mut self, column: usize) {
        self.sort = self.sort.cycle(column);
    }
    pub fn select_row(&mut self, index: usize) {
        self.selected = (self.selected != Some(index)).then_some(index);
    }
    pub fn take_seasons(&mut self, save: &Path, seasons: Vec<u16>) -> bool {
        (self.save.as_deref() == Some(save))
            .then(|| self.seasons = Some(seasons))
            .is_some()
    }

    pub fn order(&self, data: &TableData) -> Vec<usize> {
        let rows: Vec<usize> = (0..data.rows.len()).collect();
        let Some(field) = self
            .sort
            .column()
            .and_then(|c| data.headers().get(c).copied())
        else {
            return rows;
        };
        let keys: Vec<_> = data
            .rows
            .iter()
            .map(|r| r.value(field).map(str::to_owned))
            .collect();
        self.sort.order(&rows, &keys)
    }

    pub fn begin(&mut self, save: &Path, save_year: Option<u16>) -> bool {
        if self.save.as_deref() == Some(save) {
            return false;
        }
        self.save = Some(save.to_path_buf());
        self.picker_open = false;
        self.state = TableState::Idle;
        (self.selected, self.save_year, self.seasons) = (None, save_year, None);
        self.season = (self.table == SEASON_TABLE).then_some(save_year).flatten();
        true
    }

    pub fn pick(&mut self, table: &'static str) -> Option<&'static str> {
        self.picker_open = false;
        if self.table == table && self.pending().is_none() {
            return None;
        }
        let moved = self.table != table;
        (self.table, self.selected, self.state) = (table, None, TableState::Idle);
        if moved {
            self.season = (table == SEASON_TABLE).then_some(self.save_year).flatten();
        }
        Some(table)
    }

    pub fn pick_season(&mut self, season: Option<u16>) -> bool {
        if self.table != SEASON_TABLE || self.season == season {
            return false;
        }
        (self.season, self.selected, self.state) = (season, None, TableState::Idle);
        true
    }

    pub fn reading(&mut self, table: &'static str) {
        (self.table, self.state, self.selected) = (table, TableState::Reading { table }, None);
    }

    pub fn finish(
        &mut self,
        save: &Path,
        table: &'static str,
        season: Option<u16>,
        rows: Vec<String>,
        summary: String,
    ) -> bool {
        if self.save.as_deref() != Some(save) || self.table != table || self.season != season {
            return false;
        }
        let data = Rc::new(TableData::new(summary, &rows));
        (self.state, self.selected, self.sort) =
            (TableState::Ready { data }, None, Sort::default());
        self.rows_scroll.set_offset(gpui::Point::default());
        true
    }

    pub fn failed(&mut self, save: &Path, table: &'static str, error: String) -> bool {
        if self.save.as_deref() != Some(save) || self.table != table {
            return false;
        }
        (self.state, self.selected) = (TableState::Failed { table, error }, None);
        true
    }
}

impl TableData {
    pub fn new(summary: String, lines: &[String]) -> Self {
        let rows: Vec<Row> = lines
            .iter()
            .enumerate()
            .map(|(i, l)| Row::new(i, l))
            .collect();
        let mut data = Self {
            summary,
            rows,
            cells: vec![],
            widths: vec![],
        };
        let headers: Vec<String> = data.headers().into_iter().map(String::from).collect();
        data.cells = data
            .rows
            .iter()
            .map(|row| {
                headers
                    .iter()
                    .map(|f| match row.value(f) {
                        Some(v) => shorten(v, CELL_CHARS),
                        None if row.values.iter().any(|(n, _)| n == f) => "null".into(),
                        None => String::new(),
                    })
                    .collect()
            })
            .collect();
        data.widths = headers
            .iter()
            .enumerate()
            .map(|(c, f)| {
                let widest = data
                    .cells
                    .iter()
                    .filter_map(|cs| cs.get(c))
                    .map(|s| s.chars().count())
                    .chain(std::iter::once(labels::label(f).chars().count() + 2))
                    .max()
                    .unwrap_or(4);
                column_width(widest)
            })
            .collect();
        data
    }

    pub fn summary_text(&self) -> String {
        self.counted().map_or_else(
            || self.summary.clone(),
            |n| {
                let rest = self
                    .summary
                    .trim_start()
                    .trim_start_matches(|c: char| c.is_ascii_digit());
                format!("{}{rest}", crate::preferences::group_thousands(n as i64))
            },
        )
    }

    pub fn counted(&self) -> Option<usize> {
        let mut w = self.summary.split_whitespace();
        let n = w.next()?.parse().ok()?;
        (w.next()? == "rows").then_some(n)
    }

    pub fn row(&self, index: usize) -> Option<&Row> {
        self.rows.get(index)
    }

    pub fn headers(&self) -> Vec<&str> {
        self.rows
            .iter()
            .find(|r| !r.values.is_empty())
            .map(|r| {
                r.values
                    .iter()
                    .take(ROW_FIELDS)
                    .map(|(f, _)| f.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Row {
    pub fn new(index: usize, line: &str) -> Self {
        match serde_json::from_str::<Value>(line) {
            Ok(Value::Object(obj)) => {
                let leading = leading_fields(&obj);
                let values = obj
                    .iter()
                    .map(|(f, v)| {
                        let s = match v {
                            Value::Null => None,
                            Value::String(s) => Some(s.clone()),
                            other => Some(compact(other)),
                        };
                        (f.clone(), s)
                    })
                    .collect();
                Self {
                    index,
                    line: if leading.is_empty() {
                        "{}".into()
                    } else {
                        leading
                    },
                    fields: field_lines(&obj),
                    values,
                    note: None,
                    raw: None,
                }
            }
            Ok(other) => {
                let kind = match other {
                    Value::Null => "null",
                    Value::Bool(_) => "bool",
                    Value::Number(_) => "number",
                    Value::String(_) => "string",
                    Value::Array(_) => "array",
                    Value::Object(_) => "object",
                };
                let note = Some(format!(
                    "the row is a JSON {kind}, not an object, so it has no fields"
                ));
                Self {
                    index,
                    line: shorten(&compact(&other), VALUE_CHARS),
                    fields: vec![],
                    values: vec![],
                    note,
                    raw: Some(line.into()),
                }
            }
            Err(e) => {
                let note = Some(format!("the row did not parse as JSON: {e}"));
                Self {
                    index,
                    line: shorten(line, VALUE_CHARS),
                    fields: vec![],
                    values: vec![],
                    note,
                    raw: Some(line.into()),
                }
            }
        }
    }

    fn value(&self, field: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(n, _)| n == field)
            .and_then(|(_, v)| v.as_deref())
    }
}

pub fn field_lines(object: &Map<String, Value>) -> Vec<FieldLine> {
    fn push(obj: &Map<String, Value>, depth: usize, out: &mut Vec<FieldLine>) {
        for (k, v) in obj {
            match v {
                Value::Object(n) if !n.is_empty() => {
                    out.push(FieldLine {
                        depth,
                        text: format!("{}:", labels::label(k)),
                    });
                    push(n, depth + 1, out);
                }
                other => {
                    let s = match other {
                        Value::String(t) => format!("{:?}", labels::value(k, t)),
                        _ => compact(other),
                    };
                    out.push(FieldLine {
                        depth,
                        text: format!("{}={s}", labels::label(k)),
                    });
                }
            }
        }
    }
    let mut lines = Vec::new();
    push(object, 0, &mut lines);
    lines
}

pub fn compact(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => format!("{s:?}"),
        Value::Array(xs) => format!(
            "[{}]",
            xs.iter().map(compact).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(m) => {
            let body = m
                .iter()
                .map(|(k, v)| format!("{k}: {}", compact(v)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{{body}}}")
        }
    }
}

pub fn leading_fields(object: &Map<String, Value>) -> String {
    object
        .iter()
        .take(ROW_FIELDS)
        .map(|(k, v)| format!("{k}={}", shorten(&compact(v), VALUE_CHARS)))
        .collect::<Vec<_>>()
        .join("  ")
}

pub fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut s: String = text.chars().take(limit.saturating_sub(1)).collect();
    s.push('…');
    s
}

#[allow(dead_code)]
pub fn cap_note(shown: usize, cap: usize, counted: Option<usize>) -> Option<String> {
    cap_note_in(shown, cap, counted, Language::English)
}
pub fn cap_note_in(
    shown: usize,
    cap: usize,
    counted: Option<usize>,
    lang: Language,
) -> Option<String> {
    (shown >= cap).then(|| match (lang, counted) {
        (Language::English, Some(total)) if total > shown => format!(
            "The list holds the first {cap} of the {} rows counted above.",
            crate::preferences::group_thousands(total as i64)
        ),
        (Language::English, _) => format!(
            "The list holds the first {cap} rows; the read stops decoding there, so the table may hold more."
        ),
        (Language::Portuguese, Some(total)) if total > shown => format!(
            "A lista mostra as primeiras {cap} das {} linhas contadas acima.",
            crate::preferences::group_thousands(total as i64)
        ),
        (Language::Portuguese, _) => format!(
            "A lista mostra as primeiras {cap} linhas; a leitura para aqui, pelo que a tabela pode ter mais."
        ),
    })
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
