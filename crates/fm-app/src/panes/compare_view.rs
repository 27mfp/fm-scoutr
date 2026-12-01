//! The Compare tab: what two imported snapshots of one catalog differ by, table by table.
//!
//! Nothing here reads the catalog. The pane keeps the pair a reader picked, what the last worker
//! read, and the pure rules that turn a [`SnapshotDiff`] into the lines it shows, so the choice
//! of pair, the shape of every line and the truncation are all tested without a window.

use std::rc::Rc;

use crate::preferences::Preferences;
use fm_store::{Change, FieldChange, RowDiff, Snapshot, SnapshotDiff, TableDiff};

/// What the pane shows in place of a comparison when the catalog holds fewer than two snapshots.
pub const NEEDS_TWO: &str =
    "Compare needs two imported snapshots: import the same save twice, or two saves.";

/// How many differing keys of one table the list holds before it stops.
pub const KEY_LIMIT: u32 = 100;

/// How many moved fields of one changed key the list names before it counts the rest. A row can
/// hold fifty fields, and the first few are what a reader acts on.
pub const FIELD_LIMIT: usize = 8;

/// How many characters of one field value a key line shows before it cuts the value. A league
/// table's `rows` field is one JSON value of tens of thousands of characters; shaping that as one
/// line every frame is what froze the window.
pub const VALUE_PREVIEW: usize = 120;

/// How many characters of one value an expanded field shows. The whole value goes to the
/// clipboard instead: a wrapped block of 50,000 characters is not something to read on screen.
pub const VALUE_EXPANDED: usize = 4000;

/// The summary table's columns, left to right. Every row has one cell per column.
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

/// Which of the two pickers a click moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Old,
    New,
}

/// What a worker thread read for the pane.
pub enum CompareRead {
    /// Every table's difference between the pair.
    Tables(Box<SnapshotDiff>),
    /// One table's differing keys, already turned into the lines the pane shows, so neither a
    /// render nor a return to the tab formats a value again.
    Keys {
        table: &'static str,
        lines: Vec<KeyLine>,
    },
}

/// What the pane holds for the pair its pickers show.
pub enum PairState {
    /// The catalog holds fewer than two snapshots, so there is nothing to compare.
    NeedsTwo,
    /// A worker is reading the pair.
    Comparing { old: i64, new: i64 },
    /// The read failed; the pickers keep working and the message stays in the pane.
    Failed { error: String },
    /// The pair's differences.
    Ready { diff: Rc<SnapshotDiff> },
}

/// What the pane holds for the picked table's keys.
pub enum KeysState {
    /// No table row is picked.
    None,
    /// The keys are being read.
    Loading { table: &'static str },
    /// The table has no keys to list, and `note` says why.
    Keyless { note: String },
    /// The table's differing keys, in the order the store returns them.
    Ready {
        table: &'static str,
        lines: Rc<Vec<KeyLine>>,
    },
    /// The keys could not be read; the summary above them stays as it was.
    Failed { table: &'static str, error: String },
}

/// One differing key as the pane lists it.
#[derive(Debug, PartialEq, Eq)]
pub struct KeyLine {
    /// "changed", "added" or "removed".
    pub change: &'static str,
    /// The name the table indexes for the key, where it has one. A key without one is titled
    /// by its key text instead of a dash.
    pub name: Option<String>,
    /// The key columns and their values: `uid=12345`.
    pub key: String,
    /// The moved fields of a changed key, at most [`FIELD_LIMIT`], with a `+N more` marker.
    pub fields: Vec<FieldLine>,
}

impl KeyLine {
    /// What the line is titled by: the indexed name, or the key when the row has none.
    pub fn title(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.key)
    }
}

/// One moved field of a changed key.
#[derive(Debug, PartialEq, Eq)]
pub struct FieldLine {
    /// `path old -> new`, each value cut at [`VALUE_PREVIEW`] characters.
    pub text: String,
    /// When a value was cut: the same line with each value cut at [`VALUE_EXPANDED`] instead,
    /// and the whole `old -> new` for the clipboard.
    pub long: Option<LongField>,
}

/// The longer forms of a field line whose values were cut.
#[derive(Debug, PartialEq, Eq)]
pub struct LongField {
    pub expanded: String,
    pub full: String,
}

/// The Compare pane's state. It outlives a visit to the tab, so switching back shows the same
/// pair without reading the catalog again.
pub struct CompareView {
    /// The pair the pickers hold, as snapshot ids, so a list that grew cannot shift them.
    old: Option<i64>,
    new: Option<i64>,
    state: PairState,
    /// The summary row the reader picked, by table name.
    selected: Option<&'static str>,
    keys: KeysState,
    /// The field lines a reader expanded, by key line and field index.
    expanded: std::collections::HashSet<(usize, usize)>,
    /// The two lists' scroll positions, kept here so a click, a key read or a visit to another
    /// tab does not put either list back at its top.
    pub tables_scroll: gpui::ScrollHandle,
    /// The summary's counts scroll sideways under a pinned table name; their header and their
    /// rows share this one handle, so the two move together.
    pub counts_scroll: gpui::ScrollHandle,
    pub keys_scroll: gpui::ScrollHandle,
}

impl Default for CompareView {
    fn default() -> Self {
        Self::new()
    }
}

impl CompareView {
    pub fn new() -> Self {
        Self {
            old: None,
            new: None,
            state: PairState::NeedsTwo,
            selected: None,
            keys: KeysState::None,
            expanded: Default::default(),
            tables_scroll: gpui::ScrollHandle::new(),
            counts_scroll: gpui::ScrollHandle::new(),
            keys_scroll: gpui::ScrollHandle::new(),
        }
    }

    /// Whether one field line shows its expanded value.
    pub fn is_expanded(&self, line: usize, field: usize) -> bool {
        self.expanded.contains(&(line, field))
    }

    /// Expand or fold one field line.
    pub fn toggle_expanded(&mut self, line: usize, field: usize) {
        if !self.expanded.remove(&(line, field)) {
            self.expanded.insert((line, field));
        }
    }

    /// What the pane holds for the pair its pickers show.
    pub fn state(&self) -> &PairState {
        &self.state
    }

    /// What the pane holds for the picked table's keys.
    pub fn keys(&self) -> &KeysState {
        &self.keys
    }

    /// The summary row the reader picked, by table name.
    pub fn selected(&self) -> Option<&'static str> {
        self.selected
    }

    /// The pair to read next, or `None` when the pane already shows or is reading the pair its
    /// pickers hold. It fills the pickers in from the catalog the first time and whenever an id
    /// they hold is gone, which is why the caller needs no rule of its own.
    pub fn pending(&mut self, snapshots: &[Snapshot]) -> Option<(i64, i64)> {
        let Some(pair) = self.resolve(snapshots) else {
            self.state = PairState::NeedsTwo;
            self.selected = None;
            self.keys = KeysState::None;
            return None;
        };
        match &self.state {
            PairState::Comparing { old, new } if (*old, *new) == pair => None,
            PairState::Ready { diff } if (diff.old.id, diff.new.id) == pair => None,
            _ => Some(pair),
        }
    }

    /// Record that the pair is being read, and drop what was listed for the old one.
    pub fn reading(&mut self, old: i64, new: i64) {
        self.old = Some(old);
        self.new = Some(new);
        self.state = PairState::Comparing { old, new };
        self.selected = None;
        self.keys = KeysState::None;
    }

    /// Take what a worker read, unless the pane has moved on to another pair in the meantime.
    pub fn finish(&mut self, old: i64, new: i64, read: CompareRead) {
        if (self.old, self.new) != (Some(old), Some(new)) {
            return;
        }
        match read {
            CompareRead::Tables(diff) => {
                self.state = PairState::Ready {
                    diff: Rc::new(*diff),
                };
                self.selected = None;
                self.keys = KeysState::None;
            }
            CompareRead::Keys { table, lines } => {
                if self.selected == Some(table) {
                    self.expanded.clear();
                    self.keys_scroll.set_offset(gpui::Point::default());
                    self.keys = KeysState::Ready {
                        table,
                        lines: Rc::new(lines),
                    };
                }
            }
        }
    }

    /// Take a failed read. `table` names the table whose keys were being read, so a key read
    /// that fails leaves the summary and its counts in place instead of blanking the pane.
    pub fn failed(&mut self, old: i64, new: i64, table: Option<&'static str>, error: String) {
        if (self.old, self.new) != (Some(old), Some(new)) {
            return;
        }
        match table {
            Some(table) => {
                if self.selected == Some(table) {
                    self.keys = KeysState::Failed { table, error };
                }
            }
            None => self.state = PairState::Failed { error },
        }
    }

    /// Move one picker through the catalog's newest-first list, skipping the snapshot the other
    /// picker holds. Returns whether the pair moved, so an impossible click reads nothing.
    pub fn step(&mut self, snapshots: &[Snapshot], picker: Picker, delta: i32) -> bool {
        let Some((old, new)) = self.resolve(snapshots) else {
            return false;
        };
        let order = newest_first(snapshots);
        let (current, other) = match picker {
            Picker::Old => (old, new),
            Picker::New => (new, old),
        };
        let (Some(index), Some(other_index)) = (
            order.iter().position(|snapshot| snapshot.id == current),
            order.iter().position(|snapshot| snapshot.id == other),
        ) else {
            return false;
        };
        let moved = step_index(index, other_index, order.len(), delta);
        if moved == index {
            return false;
        }
        let id = order[moved].id;
        match picker {
            Picker::Old => self.old = Some(id),
            Picker::New => self.new = Some(id),
        }
        true
    }

    /// The label under one picker: the snapshot the pair holds on that side.
    pub fn picker_label(
        &self,
        snapshots: &[Snapshot],
        picker: Picker,
        display: &Preferences,
    ) -> String {
        let id = match picker {
            Picker::Old => self.old,
            Picker::New => self.new,
        };
        id.and_then(|id| snapshots.iter().find(|snapshot| snapshot.id == id))
            .map(|snapshot| snapshot_label(snapshot, display))
            .unwrap_or_else(|| String::from("—"))
    }

    /// Pick a summary row. Returns the pair to read the table's keys for and the table's key
    /// columns, or `None` when the table lists no keys or is already picked.
    pub fn select_table(
        &mut self,
        table: &'static str,
    ) -> Option<(i64, i64, &'static [&'static str])> {
        if self.selected == Some(table) {
            return None;
        }
        let (pair, listed) = match &self.state {
            PairState::Ready { diff } => {
                let known = diff.tables.iter().find(|known| known.table == table)?;
                ((diff.old.id, diff.new.id), known)
            }
            _ => return None,
        };
        let keyless = !listed.comparable || listed.key.is_empty();
        self.selected = Some(table);
        if keyless {
            self.keys = KeysState::Keyless {
                note: keyless_note(listed),
            };
            return None;
        }
        let columns = listed.key;
        self.keys = KeysState::Loading { table };
        Some((pair.0, pair.1, columns))
    }

    /// Fill the pickers in from the catalog, keeping the ids that still exist. `None` when the
    /// catalog cannot offer two snapshots.
    fn resolve(&mut self, snapshots: &[Snapshot]) -> Option<(i64, i64)> {
        let (default_old, default_new) = default_pair(snapshots)?;
        let existing =
            |id: Option<i64>| id.filter(|id| snapshots.iter().any(|snapshot| snapshot.id == *id));
        let mut old = existing(self.old).unwrap_or(default_old);
        let mut new = existing(self.new).unwrap_or(default_new);
        // One side's snapshot is gone from the catalog: the default pair is the only pair the
        // pane can still read, and comparing a snapshot with itself says nothing.
        if old == new {
            old = default_old;
            new = default_new;
        }
        self.old = Some(old);
        self.new = Some(new);
        Some((old, new))
    }
}

/// The two newest snapshots of one save, or the two newest snapshots when no two share a
/// source. Returned as `(old, new)`: the older snapshot first.
pub fn default_pair(snapshots: &[Snapshot]) -> Option<(i64, i64)> {
    let order = newest_first(snapshots);
    let newest = *order.first()?;
    // Two imports of one save compare the same rows, so the older half of that pair answers
    // "what changed since I last saved" better than the newest unrelated save would.
    let older = order[1..]
        .iter()
        .find(|other| other.source == newest.source)
        .copied()
        .unwrap_or(*order.get(1)?);
    Some((older.id, newest.id))
}

/// The catalog's snapshots newest first. The pane orders them by id rather than trusting the
/// list it is handed, so a snapshot appended after the window opened cannot pass for the oldest.
fn newest_first(snapshots: &[Snapshot]) -> Vec<&Snapshot> {
    let mut order = snapshots.iter().collect::<Vec<_>>();
    order.sort_by_key(|snapshot| std::cmp::Reverse(snapshot.id));
    order
}

/// Where a picker lands after one click: `delta` steps through the newest-first list, wrapping,
/// and never onto the snapshot the other picker holds, so the pair is always two snapshots.
pub fn step_index(current: usize, other: usize, count: usize, delta: i32) -> usize {
    if count < 3 {
        return current;
    }
    let mut index = current;
    for _ in 0..count {
        index = (index as i32 + delta).rem_euclid(count as i32) as usize;
        if index != other {
            return index;
        }
    }
    current
}

/// A snapshot as the pickers and the pair line name it: save, game date and id.
pub fn snapshot_label(snapshot: &Snapshot, display: &Preferences) -> String {
    format!(
        "{}  ·  {}  ·  snapshot {}",
        snapshot.save_name,
        snapshot
            .game_date
            .as_deref()
            .map(|date| display.game_date_text(date))
            .unwrap_or_else(|| "date unreadable".into()),
        snapshot.id,
    )
}

/// The pair a ready diff was read for.
pub fn pair_line(diff: &SnapshotDiff, display: &Preferences) -> String {
    format!(
        "{}  →  {}",
        snapshot_label(&diff.old, display),
        snapshot_label(&diff.new, display)
    )
}

/// How many tables the pair imported between them, and how many of those differ.
pub fn summary_line(diff: &SnapshotDiff) -> String {
    format!(
        "{} tables  ·  {} differ",
        imported_tables(diff),
        changed_tables(diff)
    )
}

/// The tables neither snapshot imported say nothing about either of them, so the pane leaves
/// them out.
pub fn imported_tables(diff: &SnapshotDiff) -> usize {
    diff.tables
        .iter()
        .filter(|table| table.old_imported || table.new_imported)
        .count()
}

/// How many of the tables the pair imported differ at all.
pub fn changed_tables(diff: &SnapshotDiff) -> usize {
    diff.tables
        .iter()
        .filter(|table| (table.old_imported || table.new_imported) && differs(table))
        .count()
}

/// Whether a table's rows differ at all. `keys_changed` is what an edited row shows: it moves
/// no row in or out, so the added and removed counts stay at zero while the row changed.
fn differs(table: &TableDiff) -> bool {
    table.added > 0 || table.removed > 0 || table.keys_changed > 0
}

/// One summary row's cells, in [`TABLE_HEADERS`] order.
pub fn table_cells(table: &TableDiff) -> [String; 9] {
    let mut cells = std::array::from_fn(|_| String::from("—"));
    cells[0] = table.table.to_owned();
    cells[1] = count(table.old_imported, table.old_rows);
    cells[2] = count(table.new_imported, table.new_rows);
    if !table.comparable {
        return cells;
    }
    cells[3] = grouped(table.unchanged);
    cells[4] = grouped(table.added);
    cells[5] = grouped(table.removed);
    // A table with no key of its own has no keys to count: a zero there would be read as "no
    // key changed" rather than "keys are not what this table is compared by".
    if !table.key.is_empty() {
        cells[6] = grouped(table.keys_added);
        cells[7] = grouped(table.keys_removed);
        cells[8] = grouped(table.keys_changed);
    }
    cells
}

/// A table's row count, or that the snapshot never imported it. A catalog written before the
/// table existed lacks it, which is not the same as importing it and finding no rows.
fn count(imported: bool, rows: i64) -> String {
    if imported {
        grouped(rows)
    } else {
        String::from("not imported")
    }
}

/// A count with its thousands grouped, the way every other count in the window reads.
fn grouped(value: i64) -> String {
    crate::preferences::group_thousands(value)
}

/// A short note beside a table's counts, for the numbers that need one.
pub fn table_note(table: &TableDiff) -> Option<String> {
    if !table.comparable {
        return Some(String::from(
            "rows imported before hashes existed; re-import that save to compare",
        ));
    }
    if table.key.is_empty() {
        return Some(String::from("no row key; compared by row content"));
    }
    None
}

/// Why a table has no keys to list.
pub fn keyless_note(table: &TableDiff) -> String {
    if !table.comparable {
        format!(
            "The {} rows of one snapshot were imported before rows were hashed, so there are no \
             keys to list; re-import that save to compare them.",
            table.table
        )
    } else {
        format!(
            "The {} table has no row key, so its rows are compared by content alone; there are \
             no keys to list.",
            table.table
        )
    }
}

/// How many keys one table has that differ between the pair.
pub fn listed_keys(table: &TableDiff) -> i64 {
    table.keys_changed + table.keys_added + table.keys_removed
}

/// Says how much of a table's differing keys the list holds, when it holds only the first few:
/// the store stops at [`KEY_LIMIT`] rows and the pane says so rather than passing the head of
/// the list for the whole of it.
pub fn cap_line(shown: usize, keys: i64) -> Option<String> {
    if keys <= shown as i64 {
        return None;
    }
    Some(format!(
        "{} of {} differing keys; the list stops there",
        grouped(shown as i64),
        grouped(keys)
    ))
}

/// The differing keys of one table, in the order the store returns them: changed first, then
/// added, then removed. Built on the worker that read them: a value can be a whole JSON array.
pub fn key_lines(rows: &[RowDiff], columns: &[&str]) -> Vec<KeyLine> {
    rows.iter()
        .map(|row| KeyLine {
            change: change_label(row.change),
            name: row.name.clone().filter(|name| !name.trim().is_empty()),
            key: key_text(columns, row),
            fields: field_lines(&row.fields),
        })
        .collect()
}

/// One key, as the columns that name it and their values.
pub fn key_text(columns: &[&str], row: &RowDiff) -> String {
    columns
        .iter()
        .zip(&row.key)
        .map(|(column, value)| format!("{column}={value}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What one key's change is called.
pub fn change_label(change: Change) -> &'static str {
    match change {
        Change::Added => "added",
        Change::Removed => "removed",
        Change::Changed => "changed",
    }
}

/// A changed key's moved fields, each as `path old -> new`, cut at [`FIELD_LIMIT`], and each
/// value cut at [`VALUE_PREVIEW`] characters with the longer forms kept beside it.
pub fn field_lines(fields: &[FieldChange]) -> Vec<FieldLine> {
    let mut lines = fields
        .iter()
        .take(FIELD_LIMIT)
        .map(|field| {
            let (old, old_cut) = cut(&field.old, VALUE_PREVIEW);
            let (new, new_cut) = cut(&field.new, VALUE_PREVIEW);
            let long = (old_cut || new_cut).then(|| LongField {
                expanded: format!(
                    "{} {} -> {}",
                    field.path,
                    cut(&field.old, VALUE_EXPANDED).0,
                    cut(&field.new, VALUE_EXPANDED).0
                ),
                full: format!("{} -> {}", field.old, field.new),
            });
            FieldLine {
                text: format!("{} {old} -> {new}", field.path),
                long,
            }
        })
        .collect::<Vec<_>>();
    if fields.len() > FIELD_LIMIT {
        lines.push(FieldLine {
            text: format!("+{} more", fields.len() - FIELD_LIMIT),
            long: None,
        });
    }
    lines
}

/// A value cut at `limit` characters, with how many it left out, and whether it was cut.
pub fn cut(value: &str, limit: usize) -> (String, bool) {
    let Some((index, _)) = value.char_indices().nth(limit) else {
        return (value.to_owned(), false);
    };
    let left = value[index..].chars().count();
    (
        format!(
            "{}… (+{} characters)",
            &value[..index],
            grouped(left as i64)
        ),
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{DateStyle, Zone};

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
