//! The Compare tab: diffing two imported snapshots of one catalog, table by table.

use crate::i18n::{self, Language};
use crate::preferences::Preferences;
use fm_store::{Change, FieldChange, RowDiff, Snapshot, SnapshotDiff, TableDiff};
use std::rc::Rc;

pub const NEEDS_TWO: &str =
    "Compare needs two imported snapshots: import the same save twice, or two saves.";
pub const KEY_LIMIT: u32 = 100;
pub const FIELD_LIMIT: usize = 8;
pub const VALUE_PREVIEW: usize = 120;
pub const VALUE_EXPANDED: usize = 4000;
pub const TABLE_HEADERS: [&str; 9] = [
    "Table",
    "Old rows",
    "New rows",
    "Unchanged",
    "Added",
    "Removed",
    "Keys+",
    "Keys-",
    "Changed",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Old,
    New,
}
pub enum CompareRead {
    Tables(Box<SnapshotDiff>),
    Keys {
        table: &'static str,
        lines: Vec<KeyLine>,
    },
}
#[derive(Default)]
pub enum PairState {
    #[default]
    NeedsTwo,
    Comparing {
        old: i64,
        new: i64,
    },
    Failed {
        error: String,
    },
    Ready {
        diff: Rc<SnapshotDiff>,
    },
}
#[derive(Default)]
pub enum KeysState {
    #[default]
    None,
    Loading {
        table: &'static str,
    },
    Keyless {
        note: String,
    },
    Ready {
        table: &'static str,
        lines: Rc<Vec<KeyLine>>,
    },
    Failed {
        table: &'static str,
        error: String,
    },
}
#[derive(Debug, PartialEq, Eq)]
pub struct KeyLine {
    pub change: &'static str,
    pub name: Option<String>,
    pub key: String,
    pub art: Option<DiffArtwork>,
    pub fields: Vec<FieldLine>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffArtwork {
    Person(i64),
    Club(i64),
}

#[derive(Debug, PartialEq, Eq)]
pub struct FieldLine {
    pub text: String,
    pub long: Option<LongField>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct LongField {
    pub expanded: String,
    pub full: String,
}
#[derive(Default)]
pub struct CompareView {
    old: Option<i64>,
    new: Option<i64>,
    state: PairState,
    selected: Option<&'static str>,
    keys: KeysState,
    expanded: std::collections::HashSet<(usize, usize)>,
    pub tables_scroll: gpui::ScrollHandle,
    pub counts_scroll: gpui::ScrollHandle,
    pub keys_scroll: gpui::ScrollHandle,
}

impl KeyLine {
    pub fn title(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.key)
    }
}

impl CompareView {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_expanded(&self, line: usize, field: usize) -> bool {
        self.expanded.contains(&(line, field))
    }
    pub fn toggle_expanded(&mut self, line: usize, field: usize) {
        if !self.expanded.remove(&(line, field)) {
            self.expanded.insert((line, field));
        }
    }
    pub fn state(&self) -> &PairState {
        &self.state
    }
    pub fn keys(&self) -> &KeysState {
        &self.keys
    }
    pub fn selected(&self) -> Option<&'static str> {
        self.selected
    }

    pub fn pending(&mut self, snapshots: &[Snapshot]) -> Option<(i64, i64)> {
        let Some(pair) = self.resolve(snapshots) else {
            (self.state, self.selected, self.keys) = (PairState::NeedsTwo, None, KeysState::None);
            return None;
        };
        match &self.state {
            PairState::Comparing { old, new } if (*old, *new) == pair => None,
            PairState::Ready { diff } if (diff.old.id, diff.new.id) == pair => None,
            _ => Some(pair),
        }
    }

    pub fn reading(&mut self, old: i64, new: i64) {
        (self.old, self.new) = (Some(old), Some(new));
        (self.state, self.selected, self.keys) =
            (PairState::Comparing { old, new }, None, KeysState::None);
    }

    pub fn finish(&mut self, old: i64, new: i64, read: CompareRead) {
        if (self.old, self.new) != (Some(old), Some(new)) {
            return;
        }
        match read {
            CompareRead::Tables(diff) => {
                (self.state, self.selected, self.keys) = (
                    PairState::Ready {
                        diff: Rc::new(*diff),
                    },
                    None,
                    KeysState::None,
                );
            }
            CompareRead::Keys { table, lines } if self.selected == Some(table) => {
                self.expanded.clear();
                self.keys_scroll.set_offset(gpui::Point::default());
                self.keys = KeysState::Ready {
                    table,
                    lines: Rc::new(lines),
                };
            }
            CompareRead::Keys { .. } => {}
        }
    }

    pub fn failed(&mut self, old: i64, new: i64, table: Option<&'static str>, error: String) {
        if (self.old, self.new) != (Some(old), Some(new)) {
            return;
        }
        match table {
            Some(table) if self.selected == Some(table) => {
                self.keys = KeysState::Failed { table, error }
            }
            Some(_) => {}
            None => self.state = PairState::Failed { error },
        }
    }

    pub fn step(&mut self, snapshots: &[Snapshot], picker: Picker, delta: i32) -> bool {
        let Some((old, new)) = self.resolve(snapshots) else {
            return false;
        };
        let order = newest_first(snapshots);
        let (cur, other) = if picker == Picker::Old {
            (old, new)
        } else {
            (new, old)
        };
        let (Some(i), Some(oi)) = (
            order.iter().position(|s| s.id == cur),
            order.iter().position(|s| s.id == other),
        ) else {
            return false;
        };
        let moved = step_index(i, oi, order.len(), delta);
        if moved == i {
            return false;
        }
        if picker == Picker::Old {
            self.old = Some(order[moved].id);
        } else {
            self.new = Some(order[moved].id);
        }
        true
    }

    pub fn picker_label(
        &self,
        snapshots: &[Snapshot],
        picker: Picker,
        display: &Preferences,
    ) -> String {
        let id = if picker == Picker::Old {
            self.old
        } else {
            self.new
        };
        id.and_then(|id| snapshots.iter().find(|s| s.id == id))
            .map_or_else(|| "—".into(), |s| snapshot_label(s, display))
    }

    pub fn select_table(
        &mut self,
        table: &'static str,
    ) -> Option<(i64, i64, &'static [&'static str])> {
        if self.selected == Some(table) {
            return None;
        }
        let PairState::Ready { diff } = &self.state else {
            return None;
        };
        let listed = diff.tables.iter().find(|t| t.table == table)?;
        let (old, new, cols) = (diff.old.id, diff.new.id, listed.key);
        self.selected = Some(table);
        if !listed.comparable || cols.is_empty() {
            self.keys = KeysState::Keyless {
                note: keyless_note(listed),
            };
            return None;
        }
        self.keys = KeysState::Loading { table };
        Some((old, new, cols))
    }

    fn resolve(&mut self, snapshots: &[Snapshot]) -> Option<(i64, i64)> {
        let (d_old, d_new) = default_pair(snapshots)?;
        let has = |id: Option<i64>| id.filter(|id| snapshots.iter().any(|s| s.id == *id));
        let (mut old, mut new) = (
            has(self.old).unwrap_or(d_old),
            has(self.new).unwrap_or(d_new),
        );
        if old == new {
            (old, new) = (d_old, d_new);
        }
        (self.old, self.new) = (Some(old), Some(new));
        Some((old, new))
    }
}

pub fn default_pair(snapshots: &[Snapshot]) -> Option<(i64, i64)> {
    let order = newest_first(snapshots);
    let newest = *order.first()?;
    let older = order[1..]
        .iter()
        .find(|o| o.source == newest.source)
        .copied()
        .unwrap_or(*order.get(1)?);
    Some((older.id, newest.id))
}

fn newest_first(snapshots: &[Snapshot]) -> Vec<&Snapshot> {
    let mut order: Vec<_> = snapshots.iter().collect();
    order.sort_by_key(|s| std::cmp::Reverse(s.id));
    order
}

pub fn step_index(current: usize, other: usize, count: usize, delta: i32) -> usize {
    if count < 3 {
        return current;
    }
    let advance =
        |index: usize| (index as i128 + i128::from(delta)).rem_euclid(count as i128) as usize;
    let next = advance(current);
    if next != other {
        return next;
    }
    let after_other = advance(other);
    // If the blocked index advances to itself, every later step stays there too.
    if after_other == other {
        current
    } else {
        after_other
    }
}

#[allow(dead_code)]
pub fn table_cells(t: &TableDiff) -> [String; 9] {
    table_cells_in(t, Language::English)
}
pub fn table_cells_in(t: &TableDiff, lang: Language) -> [String; 9] {
    let mut c = std::array::from_fn(|_| "—".into());
    (c[0], c[1], c[2]) = (
        t.table.into(),
        count_in(t.old_imported, t.old_rows, lang),
        count_in(t.new_imported, t.new_rows, lang),
    );
    if t.comparable {
        (c[3], c[4], c[5]) = (grouped(t.unchanged), grouped(t.added), grouped(t.removed));
        if !t.key.is_empty() {
            (c[6], c[7], c[8]) = (
                grouped(t.keys_added),
                grouped(t.keys_removed),
                grouped(t.keys_changed),
            );
        }
    }
    c
}

pub fn snapshot_label(s: &Snapshot, display: &Preferences) -> String {
    format!(
        "{}  ·  {}  ·  snapshot {}",
        s.save_name,
        s.game_date.as_deref().map_or_else(
            || i18n::tr(display.language, "date unreadable").into(),
            |d| display.game_date_text(d),
        ),
        s.id
    )
}
pub fn pair_line(diff: &SnapshotDiff, display: &Preferences) -> String {
    format!(
        "{}  →  {}",
        snapshot_label(&diff.old, display),
        snapshot_label(&diff.new, display)
    )
}
#[allow(dead_code)]
pub fn summary_line(diff: &SnapshotDiff) -> String {
    summary_line_in(diff, Language::English)
}
pub fn summary_line_in(diff: &SnapshotDiff, lang: Language) -> String {
    let (imp, chg) = (imported_tables(diff), changed_tables(diff));
    match lang {
        Language::English => format!("{imp} tables  ·  {chg} differ"),
        Language::Portuguese => format!("{imp} tabelas  ·  {chg} com diferenças"),
    }
}
pub fn imported_tables(diff: &SnapshotDiff) -> usize {
    diff.tables
        .iter()
        .filter(|t| t.old_imported || t.new_imported)
        .count()
}
pub fn changed_tables(diff: &SnapshotDiff) -> usize {
    diff.tables
        .iter()
        .filter(|t| {
            (t.old_imported || t.new_imported)
                && (t.added > 0 || t.removed > 0 || t.keys_changed > 0)
        })
        .count()
}
#[cfg(test)]
fn count(imported: bool, rows: i64) -> String {
    count_in(imported, rows, Language::English)
}
fn count_in(imported: bool, rows: i64, lang: Language) -> String {
    if imported {
        grouped(rows)
    } else {
        i18n::tr(lang, "not imported").into()
    }
}
fn grouped(value: i64) -> String {
    crate::preferences::group_thousands(value)
}
#[allow(dead_code)]
pub fn table_note(t: &TableDiff) -> Option<String> {
    table_note_in(t, Language::English)
}
pub fn table_note_in(t: &TableDiff, lang: Language) -> Option<String> {
    if !t.comparable {
        Some(
            i18n::tr(
                lang,
                "rows imported before hashes existed; re-import that save to compare",
            )
            .into(),
        )
    } else if t.key.is_empty() {
        Some(i18n::tr(lang, "no row key; compared by row content").into())
    } else {
        None
    }
}
pub fn keyless_note(t: &TableDiff) -> String {
    keyless_note_in(t, Language::English)
}
pub fn keyless_note_in(t: &TableDiff, lang: Language) -> String {
    match (lang, t.comparable) {
        (Language::English, false) => format!(
            "The {} rows of one snapshot were imported before rows were hashed, so there are no keys to list; re-import that save to compare them.",
            t.table
        ),
        (Language::English, true) => format!(
            "The {} table has no row key, so its rows are compared by content alone; there are no keys to list.",
            t.table
        ),
        (Language::Portuguese, false) => format!(
            "As linhas de {} num dos snapshots foram importadas antes de existirem hashes, pelo que não há chaves para listar; importa novamente essa gravação para comparar.",
            t.table
        ),
        (Language::Portuguese, true) => format!(
            "A tabela {} não tem chave de linha, pelo que as linhas são comparadas apenas pelo conteúdo; não há chaves para listar.",
            t.table
        ),
    }
}
pub fn listed_keys(t: &TableDiff) -> i64 {
    t.keys_changed + t.keys_added + t.keys_removed
}
#[allow(dead_code)]
pub fn cap_line(shown: usize, keys: i64) -> Option<String> {
    cap_line_in(shown, keys, Language::English)
}
pub fn cap_line_in(shown: usize, keys: i64, lang: Language) -> Option<String> {
    (keys > shown as i64).then(|| {
        let (s, k) = (grouped(shown as i64), grouped(keys));
        match lang {
            Language::English => format!("{s} of {k} differing keys; the list stops there"),
            Language::Portuguese => format!("{s} de {k} chaves diferentes; a lista termina aqui"),
        }
    })
}
pub fn key_lines(rows: &[RowDiff], cols: &[&str]) -> Vec<KeyLine> {
    rows.iter()
        .map(|r| KeyLine {
            change: change_label(r.change),
            name: r.name.clone().filter(|n| !n.trim().is_empty()),
            key: key_text(cols, r),
            art: None,
            fields: field_lines(&r.fields),
        })
        .collect()
}
/// A changed record must carry the same verified graphics identity on both sides.
pub fn diff_art_id(change: Change, old: Option<i64>, new: Option<i64>) -> Option<i64> {
    match change {
        Change::Added => new,
        Change::Removed => old,
        Change::Changed => old.filter(|id| Some(*id) == new),
    }
}

pub fn key_text(cols: &[&str], row: &RowDiff) -> String {
    cols.iter()
        .zip(&row.key)
        .map(|(c, v)| format!("{c}={v}"))
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn change_label(change: Change) -> &'static str {
    match change {
        Change::Added => "added",
        Change::Removed => "removed",
        Change::Changed => "changed",
    }
}

pub fn field_lines(fields: &[FieldChange]) -> Vec<FieldLine> {
    let mut lines: Vec<_> = fields
        .iter()
        .take(FIELD_LIMIT)
        .map(|f| {
            let ((old, oc), (new, nc)) = (cut(&f.old, VALUE_PREVIEW), cut(&f.new, VALUE_PREVIEW));
            let long = (oc || nc).then(|| {
                let (eo, en) = (cut(&f.old, VALUE_EXPANDED).0, cut(&f.new, VALUE_EXPANDED).0);
                LongField {
                    expanded: format!("{} {eo} -> {en}", f.path),
                    full: format!("{} -> {}", f.old, f.new),
                }
            });
            FieldLine {
                text: format!("{} {old} -> {new}", f.path),
                long,
            }
        })
        .collect();
    if fields.len() > FIELD_LIMIT {
        lines.push(FieldLine {
            text: format!("+{} more", fields.len() - FIELD_LIMIT),
            long: None,
        });
    }
    lines
}

pub fn cut(value: &str, limit: usize) -> (String, bool) {
    let Some((i, _)) = value.char_indices().nth(limit) else {
        return (value.to_owned(), false);
    };
    (
        format!(
            "{}… (+{} characters)",
            &value[..i],
            grouped(value[i..].chars().count() as i64)
        ),
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{DateStyle, Zone};

    #[test]
    fn snapshot_artwork_never_uses_one_side_of_a_changed_identity() {
        assert_eq!(diff_art_id(Change::Changed, Some(88), Some(88)), Some(88));
        assert_eq!(diff_art_id(Change::Changed, Some(88), Some(99)), None);
        assert_eq!(diff_art_id(Change::Changed, Some(88), None), None);
        assert_eq!(diff_art_id(Change::Added, None, Some(99)), Some(99));
        assert_eq!(diff_art_id(Change::Removed, Some(88), None), Some(88));
    }

    fn iso_utc() -> Preferences {
        Preferences {
            date_style: DateStyle::Iso,
            zone: Zone::Utc,
            ..Preferences::default()
        }
    }

    fn snapshot(id: i64, source: &str) -> Snapshot {
        Snapshot {
            id,
            source: String::from(source),
            save_name: format!("save {id}"),
            game: String::from("FM24"),
            build: String::from("2400"),
            game_date: Some(String::from("2034-06-30")),
            size_bytes: 1,
            imported_at: String::from("2034-06-30 12:00:00"),
        }
    }

    fn table(name: &'static str) -> TableDiff {
        TableDiff {
            table: name,
            key: &["uid"],
            old_imported: true,
            new_imported: true,
            comparable: true,
            old_rows: 10,
            new_rows: 11,
            unchanged: 9,
            added: 2,
            removed: 1,
            keys_added: 2,
            keys_removed: 1,
            keys_changed: 3,
        }
    }

    fn diff(tables: Vec<TableDiff>) -> SnapshotDiff {
        SnapshotDiff {
            old: snapshot(4, "/saves/a.fm"),
            new: snapshot(5, "/saves/a.fm"),
            tables,
        }
    }

    fn row(change: Change, name: Option<&str>, uid: &str) -> RowDiff {
        RowDiff {
            key: vec![String::from(uid)],
            name: name.map(String::from),
            change,
            fields: Vec::new(),
        }
    }

    fn field(path: &str, old: &str, new: &str) -> FieldChange {
        FieldChange {
            path: String::from(path),
            old: String::from(old),
            new: String::from(new),
        }
    }

    #[test]
    fn the_default_pair_is_two_imports_of_one_save() {
        let snapshots = [
            snapshot(5, "/saves/a.fm"),
            snapshot(4, "/saves/b.fm"),
            snapshot(3, "/saves/a.fm"),
        ];
        assert_eq!(default_pair(&snapshots), Some((3, 5)));
    }

    #[test]
    fn the_default_pair_of_unrelated_saves_is_the_two_newest() {
        let snapshots = [
            snapshot(5, "/saves/a.fm"),
            snapshot(4, "/saves/b.fm"),
            snapshot(3, "/saves/c.fm"),
        ];
        assert_eq!(default_pair(&snapshots), Some((4, 5)));
    }

    #[test]
    fn the_default_pair_holds_whatever_order_the_list_arrives_in() {
        let snapshots = [
            snapshot(3, "/saves/a.fm"),
            snapshot(5, "/saves/a.fm"),
            snapshot(4, "/saves/b.fm"),
        ];
        assert_eq!(default_pair(&snapshots), Some((3, 5)));
    }

    #[test]
    fn one_snapshot_leaves_nothing_to_compare() {
        assert_eq!(default_pair(&[snapshot(5, "/saves/a.fm")]), None);
        assert_eq!(default_pair(&[]), None);
    }

    #[test]
    fn a_picker_step_skips_the_snapshot_the_other_picker_holds() {
        let snapshots = [
            snapshot(9, "/saves/a.fm"),
            snapshot(8, "/saves/b.fm"),
            snapshot(7, "/saves/c.fm"),
        ];
        let mut view = CompareView::new();
        view.reading(8, 9);
        assert!(view.step(&snapshots, Picker::Old, 1));
        assert_eq!(
            view.picker_label(&snapshots, Picker::Old, &iso_utc()),
            "save 7  ·  2034-06-30  ·  snapshot 7"
        );
        assert_eq!(
            view.picker_label(&snapshots, Picker::New, &iso_utc()),
            "save 9  ·  2034-06-30  ·  snapshot 9"
        );
    }

    #[test]
    fn two_snapshots_leave_both_pickers_where_they_are() {
        assert_eq!(step_index(0, 1, 2, 1), 0);
        assert_eq!(step_index(1, 0, 2, -1), 1);
    }

    #[test]
    fn picker_step_agrees_with_the_full_walk() {
        for count in 0..=12 {
            for current in 0..=count {
                for other in 0..=count {
                    for delta in (-24..=24).chain([i32::MIN, i32::MAX]) {
                        let expected = if count < 3 {
                            current
                        } else {
                            (1..=count)
                                .map(|steps| {
                                    (current as i64 + steps as i64 * i64::from(delta))
                                        .rem_euclid(count as i64)
                                        as usize
                                })
                                .find(|&index| index != other)
                                .unwrap_or(current)
                        };
                        assert_eq!(step_index(current, other, count, delta), expected);
                    }
                }
            }
        }
        assert_eq!(step_index(usize::MAX, 0, usize::MAX, 0), usize::MAX);
    }

    #[test]
    fn the_pair_is_only_read_once_per_change() {
        let snapshots = [
            snapshot(5, "/saves/a.fm"),
            snapshot(4, "/saves/a.fm"),
            snapshot(3, "/saves/b.fm"),
        ];
        let mut view = CompareView::new();
        assert_eq!(view.pending(&snapshots), Some((4, 5)));
        view.reading(4, 5);
        assert_eq!(view.pending(&snapshots), None);
        view.finish(
            4,
            5,
            CompareRead::Tables(Box::new(diff(vec![table("players")]))),
        );
        assert_eq!(view.pending(&snapshots), None);
        // A picker that moves reads the new pair, once.
        assert!(view.step(&snapshots, Picker::Old, -1));
        assert_eq!(view.pending(&snapshots), Some((3, 5)));
        view.reading(3, 5);
        assert_eq!(view.pending(&snapshots), None);
    }

    #[test]
    fn a_catalog_under_two_snapshots_asks_for_nothing() {
        let mut view = CompareView::new();
        assert_eq!(view.pending(&[snapshot(5, "/saves/a.fm")]), None);
        assert!(matches!(view.state(), PairState::NeedsTwo));
    }

    #[test]
    fn a_table_the_pair_never_imported_is_counted_as_not_imported() {
        let mut gone = table("clubs");
        gone.new_imported = false;
        gone.new_rows = 0;
        assert_eq!(count(gone.new_imported, gone.new_rows), "not imported");
        let cells = table_cells(&table("players"));
        assert_eq!(cells[0], "players");
        assert_eq!(cells[1], "10");
        assert_eq!(cells[5], "1");
        assert_eq!(cells[8], "3");
    }

    #[test]
    fn a_table_imported_before_hashes_shows_its_counts_and_a_note() {
        let mut old_rows = table("players");
        old_rows.comparable = false;
        let cells = table_cells(&old_rows);
        assert_eq!(cells[1], "10");
        assert_eq!(cells[2], "11");
        assert!(cells[3..].iter().all(|cell| cell == "—"));
        assert!(table_note(&old_rows).is_some_and(|note| note.contains("before hashes existed")));
    }

    #[test]
    fn a_table_without_a_row_key_has_no_key_counts() {
        let mut keyless = table("affiliates");
        keyless.key = &[];
        let cells = table_cells(&keyless);
        assert_eq!(cells[4], "2");
        assert!(cells[6..].iter().all(|cell| cell == "—"));
        assert!(table_note(&keyless).is_some_and(|note| note.contains("no row key")));
    }

    #[test]
    fn the_summary_names_the_tables_that_differ_in_rows_or_in_keys() {
        // An edited row moves nothing in or out, so only the key count shows the change.
        let mut edited = table("players");
        edited.added = 0;
        edited.removed = 0;
        let mut same = table("staff");
        same.added = 0;
        same.removed = 0;
        same.keys_added = 0;
        same.keys_removed = 0;
        same.keys_changed = 0;
        let mut absent = table("clubs");
        absent.old_imported = false;
        absent.new_imported = false;
        let summary = diff(vec![edited, same, absent]);
        assert_eq!(summary_line(&summary), "2 tables  ·  1 differ");
    }

    #[test]
    fn the_key_list_keeps_the_order_the_store_returns() {
        let rows = [
            row(Change::Changed, Some("Marco Silva"), "12"),
            row(Change::Added, None, "13"),
            row(Change::Removed, Some("Ana Reis"), "14"),
        ];
        let lines = key_lines(&rows, &["uid"]);
        assert_eq!(
            lines.iter().map(|line| line.change).collect::<Vec<_>>(),
            ["changed", "added", "removed"]
        );
        assert_eq!(lines[0].title(), "Marco Silva");
        assert_eq!(lines[0].key, "uid=12");
        // A key with no indexed name is titled by its key rather than a dash.
        assert_eq!(lines[1].name, None);
        assert_eq!(lines[1].title(), "uid=13");
    }

    #[test]
    fn a_changed_key_names_eight_fields_and_counts_the_rest() {
        let fields = (0..10)
            .map(|index| field("ability.current", "111", &format!("{index}")))
            .collect::<Vec<_>>();
        let lines = field_lines(&fields);
        assert_eq!(lines.len(), FIELD_LIMIT + 1);
        assert_eq!(lines[0].text, "ability.current 111 -> 0");
        assert_eq!(lines[0].long, None);
        assert_eq!(lines[FIELD_LIMIT].text, "+2 more");
    }

    #[test]
    fn a_huge_value_is_cut_and_its_whole_form_kept_for_the_clipboard() {
        // A league table's `rows` is one JSON array of tens of thousands of characters.
        let huge = format!("[{}]", "{\"club\":1,\"points\":3},".repeat(3000));
        let lines = field_lines(&[field("rows", "[]", &huge)]);
        let line = &lines[0];
        assert!(
            line.text.chars().count() < VALUE_PREVIEW + 60,
            "{}",
            line.text
        );
        assert!(line.text.contains("characters)"));
        let long = line
            .long
            .as_ref()
            .expect("a cut value keeps its long forms");
        assert!(long.expanded.chars().count() < VALUE_EXPANDED + 60);
        assert_eq!(long.full, format!("[] -> {huge}"));
    }

    #[test]
    fn a_value_is_cut_on_a_character_boundary() {
        assert_eq!(cut("abc", 3), (String::from("abc"), false));
        assert_eq!(cut("çãé", 1), (String::from("ç… (+2 characters)"), true));
    }

    #[test]
    fn counts_carry_thousands_separators() {
        let mut big = table("players");
        big.old_rows = 77_205;
        big.unchanged = 14_052;
        let cells = table_cells(&big);
        assert_eq!(cells[1], "77,205");
        assert_eq!(cells[3], "14,052");
        assert_eq!(
            cap_line(100, 4231).as_deref(),
            Some("100 of 4,231 differing keys; the list stops there")
        );
    }

    #[test]
    fn the_cap_line_appears_only_when_keys_were_left_out() {
        assert_eq!(
            cap_line(KEY_LIMIT as usize, 4231),
            Some(String::from(
                "100 of 4,231 differing keys; the list stops there"
            ))
        );
        assert_eq!(cap_line(100, 100), None);
        assert_eq!(cap_line(3, 3), None);
    }

    #[test]
    fn a_key_read_is_dropped_when_the_pane_moved_to_another_table() {
        let mut view = CompareView::new();
        view.reading(4, 5);
        let tables = vec![table("players"), table("staff")];
        view.finish(4, 5, CompareRead::Tables(Box::new(diff(tables))));
        assert_eq!(view.select_table("players"), Some((4, 5, &["uid"][..])));
        assert!(matches!(
            view.keys(),
            KeysState::Loading { table: "players" }
        ));
        assert_eq!(view.select_table("staff"), Some((4, 5, &["uid"][..])));
        view.finish(
            4,
            5,
            CompareRead::Keys {
                table: "players",
                lines: key_lines(&[row(Change::Added, None, "1")], &["uid"]),
            },
        );
        assert!(matches!(view.keys(), KeysState::Loading { table: "staff" }));
    }

    #[test]
    fn picking_a_table_without_keys_lists_a_note_instead() {
        let mut old_rows = table("players");
        old_rows.comparable = false;
        let mut view = CompareView::new();
        view.reading(4, 5);
        view.finish(4, 5, CompareRead::Tables(Box::new(diff(vec![old_rows]))));
        assert_eq!(view.select_table("players"), None);
        assert!(matches!(
            view.keys(),
            KeysState::Keyless { note } if note.contains("before rows were hashed")
        ));
    }

    #[test]
    fn a_failed_key_read_leaves_the_summary_in_place() {
        let mut view = CompareView::new();
        view.reading(4, 5);
        view.finish(
            4,
            5,
            CompareRead::Tables(Box::new(diff(vec![table("players")]))),
        );
        view.select_table("players");
        view.failed(4, 5, Some("players"), String::from("locked"));
        assert!(matches!(view.state(), PairState::Ready { .. }));
        assert!(matches!(
            view.keys(),
            KeysState::Failed { table: "players", error } if error == "locked"
        ));
    }
}
