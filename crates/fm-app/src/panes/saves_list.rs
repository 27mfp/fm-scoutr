//! What the window says about the saves it lists: one group per career with its newest file
//! first, and whether a save was written after the snapshot it was imported as.
//!
//! Nothing here reads a save, stats a file or renders a row: the window hands over what
//! discovery found and this module decides the words and the order, so the grouping and the
//! save-watch comparison are tested without a window.

use std::cmp::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fm_store::Snapshot;

use crate::preferences::{ImportTime, Preferences};
use crate::saves::{self, SaveEntry};
use crate::saves_view::count_of;

const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: u64 = 3_600;
const SECONDS_PER_DAY: u64 = 86_400;

/// How many saves each career shows by default before collapsing older backups.
#[allow(dead_code)]
pub const DEFAULT_VISIBLE_SAVES: usize = 3;

/// One career in the sidebar: the name its containers carry, and its saves newest file first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    /// Indices into the window's save list, newest file first.
    pub saves: Vec<usize>,
}

/// Group the saves by the career their container names, the most recently written career first.
///
/// The career comes from the container, not from the file name: `last save overwrite backup.fm`
/// is the Chelsea career, and grouped by file name it would read as a career of its own. Inside a
/// group the newest file is first, because the file written last is the one a reader opens. A
/// save whose metadata did not read keeps its file stem as its name and so groups alone, which
/// says what is known rather than guessing a career for it.
pub fn group_saves(entries: &[SaveEntry]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match groups.iter_mut().find(|group| group.name == entry.name) {
            Some(group) => group.saves.push(index),
            None => groups.push(Group {
                name: entry.name.clone(),
                saves: vec![index],
            }),
        }
    }
    for group in &mut groups {
        group
            .saves
            .sort_by(|a, b| newest_first(&entries[*a], &entries[*b]));
    }
    // Descending by newest file, so the career written last is the first heading; a career whose
    // files report no time at all sorts after every career that reports one.
    groups.sort_by(|a, b| {
        newest_of(b, entries)
            .cmp(&newest_of(a, entries))
            .then_with(|| a.name.cmp(&b.name))
    });
    groups
}

/// Index into `entries` of the most recently saved file of the most recently played career.
#[allow(dead_code)]
pub fn latest_save_index(entries: &[SaveEntry]) -> Option<usize> {
    group_saves(entries)
        .first()
        .and_then(|group| group.saves.first().copied())
}

/// The newest file time of a group, or `None` when none of its files reports one.
fn newest_of(group: &Group, entries: &[SaveEntry]) -> Option<SystemTime> {
    group
        .saves
        .iter()
        .filter_map(|index| entries.get(*index)?.modified)
        .max()
}

/// Newest first, and a file with no readable time after every file that has one.
fn newest_first(a: &SaveEntry, b: &SaveEntry) -> Ordering {
    b.modified.cmp(&a.modified)
}

/// A group's heading under the career name: how many saves it holds, and its newest save's
/// in-game date and last-saved time.
#[cfg(test)]
pub fn group_heading(group: &Group, entries: &[SaveEntry], display: &Preferences) -> String {
    group_heading_parts(group, entries, display).join("  ·  ")
}

/// The same heading as the units a narrow sidebar may move onto another line: a date or a
/// date with its time is never split in the middle.
pub fn group_heading_parts(
    group: &Group,
    entries: &[SaveEntry],
    display: &Preferences,
) -> Vec<String> {
    let newest = group.saves.first().and_then(|index| entries.get(*index));
    let count = count_of(group.saves.len(), "save");
    match newest {
        Some(newest) => vec![
            count,
            date_label(newest, display),
            format!("saved {}", display.optional_timestamp(newest.modified)),
        ],
        None => vec![count],
    }
}

/// One save's line under its career: its in-game date, then when the game last wrote the file.
#[cfg(test)]
pub fn save_line(entry: &SaveEntry, display: &Preferences) -> String {
    save_parts(entry, display).join("  ·  ")
}

/// The same line as the units that wrap whole.
pub fn save_parts(entry: &SaveEntry, display: &Preferences) -> Vec<String> {
    vec![
        date_label(entry, display),
        format!("saved {}", display.optional_timestamp(entry.modified)),
    ]
}

/// The sidebar's count beside "Careers": nothing at all for an empty list, which the main pane
/// already explains, rather than `0 · 0 saves`.
pub fn careers_count(careers: usize, saves: usize) -> Option<String> {
    if saves == 0 {
        return None;
    }
    Some(format!("{careers} · {}", count_of(saves, "save")))
}

/// A save's row title: its file name without the career the group above it already names, so
/// the part that tells two saves apart is the part that survives a narrow sidebar. A file that
/// does not start with its career's name keeps the whole name, and so does a file named exactly
/// for its career — `123.fm` in the career `123` — which would otherwise be titled `.fm`.
pub fn row_name(entry: &SaveEntry, career: &str) -> String {
    let file = entry.file_name.as_str();
    let (stem, extension) = match file.rfind('.') {
        Some(dot) if dot > 0 => file.split_at(dot),
        _ => (file, ""),
    };
    if let Some(rest) = stem.strip_prefix(career) {
        let rest = rest.trim_start_matches([' ', '-', '_']);
        if !rest.trim().is_empty() {
            return format!("{rest}{extension}");
        }
    }
    file.to_owned()
}

/// A row title cut into the pieces a narrow sidebar may wrap between: after a `-`, `_`, `.` or
/// space, each separator staying at the end of the piece before it. The extension is glued to the
/// last piece, so `.fm` never stands on a line of its own.
pub fn name_units(name: &str) -> Vec<String> {
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let mut units = Vec::new();
    let mut unit = String::new();
    for ch in stem.chars() {
        unit.push(ch);
        if matches!(ch, '-' | '_' | '.' | ' ') {
            units.push(std::mem::take(&mut unit));
        }
    }
    match units.last_mut() {
        Some(last) if unit.is_empty() => last.push_str(extension),
        _ => {
            unit.push_str(extension);
            units.push(unit);
        }
    }
    units
}

/// A save's in-game date, or that its own metadata did not read.
fn date_label(entry: &SaveEntry, display: &Preferences) -> String {
    match &entry.info {
        Some(info) => info
            .game_date
            .map(|date| display.game_date(date))
            .unwrap_or_else(|| String::from("no date")),
        None => String::from("date unreadable"),
    }
}

/// A save whose file was written after the snapshot imported from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub snapshot_id: i64,
    pub last_saved: String,
}

impl Written {
    /// The line the identity area carries, naming the snapshot a re-import would replace.
    #[cfg(test)]
    pub fn line(&self) -> String {
        format!(
            "This save was written after snapshot {} was imported (last saved {}).",
            self.snapshot_id, self.last_saved
        )
    }
}

/// Whether the save's file is newer than the snapshot the catalog imported from it.
///
/// The two times are compared as instants, never as strings: `Snapshot::imported_at` is SQLite's
/// `CURRENT_TIMESTAMP`, `YYYY-MM-DD HH:MM:SS` in UTC, while the file's time is whatever the
/// disk's metadata says. A stamp that is not that shape means the comparison cannot be made, and
/// the window says nothing rather than warning on a guess.
pub fn written_since_import(entry: &SaveEntry, snapshot: &Snapshot) -> Option<Written> {
    let modified = entry.modified?;
    let imported = imported_at(&snapshot.imported_at)?;
    if modified <= imported {
        return None;
    }
    Some(Written {
        snapshot_id: snapshot.id,
        last_saved: saves::last_saved_label(entry.modified),
    })
}

/// Parse SQLite's `YYYY-MM-DD HH:MM:SS` as the UTC instant it wrote, or `None` when the string is
/// not that shape.
pub fn imported_at(stamp: &str) -> Option<SystemTime> {
    let bytes = stamp.as_bytes();
    if bytes.len() != 19 {
        return None;
    }
    let shapes = bytes.iter().enumerate().all(|(index, byte)| match index {
        4 | 7 => *byte == b'-',
        // SQLite writes a space between the date and the clock; a stamp that spells the
        // separator out is read as well.
        10 => *byte == b' ' || *byte == b'T',
        13 | 16 => *byte == b':',
        _ => byte.is_ascii_digit(),
    });
    if !shapes {
        return None;
    }
    let field = |from: usize, to: usize| stamp.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (field(0, 4)?, field(5, 7)?, field(8, 10)?);
    let (hour, minute, second) = (field(11, 13)?, field(14, 16)?, field(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month as u32, day as u32);
    if days < 0 {
        return None;
    }
    let seconds = days as u64 * SECONDS_PER_DAY
        + hour as u64 * SECONDS_PER_HOUR
        + minute as u64 * SECONDS_PER_MINUTE
        + second as u64;
    Some(UNIX_EPOCH + Duration::from_secs(seconds))
}

/// Days since 1970-01-01 for a proleptic Gregorian date: Howard Hinnant's `days_from_civil`, the
/// inverse of the `civil_from_days` that `fm_core::backup` formats a file's stamp with.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_from_march = (i64::from(month) + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// How long ago an instant was, in the unit a reader would use.
pub fn ago(at: SystemTime, now: SystemTime) -> String {
    let seconds = now
        .duration_since(at)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    match seconds {
        0..SECONDS_PER_MINUTE => String::from("just now"),
        SECONDS_PER_MINUTE..SECONDS_PER_HOUR => format!(
            "{} ago",
            count_of((seconds / SECONDS_PER_MINUTE) as usize, "minute")
        ),
        SECONDS_PER_HOUR..SECONDS_PER_DAY => format!(
            "{} ago",
            count_of((seconds / SECONDS_PER_HOUR) as usize, "hour")
        ),
        days => format!("{} ago", count_of((days / SECONDS_PER_DAY) as usize, "day")),
    }
}

/// The identity area's one line about the catalog: the snapshot this save was imported as and how
/// long ago, or that there is none.
pub fn catalog_line(snapshot: Option<&Snapshot>, now: SystemTime, display: &Preferences) -> String {
    let Some(snapshot) = snapshot else {
        return String::from("Not imported yet");
    };
    match imported_at(&snapshot.imported_at) {
        Some(at) => format!(
            "Data imported {}",
            match display.import_time {
                ImportTime::Relative => ago(at, now),
                ImportTime::Exact => display.timestamp(at),
            }
        ),
        None => String::from("Data imported"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use crate::preferences::{DateStyle, Zone};
    use fm_core::{Date, SaveInfo};

    fn iso_utc() -> Preferences {
        Preferences {
            date_style: DateStyle::Iso,
            zone: Zone::Utc,
            ..Preferences::default()
        }
    }

    /// A save as discovery hands one over: named by its container, timed by its file.
    fn save(name: &str, file_name: &str, game_date: Date, saved: u64) -> SaveEntry {
        SaveEntry {
            path: PathBuf::from(format!("/saves/{file_name}")),
            name: String::from(name),
            file_name: String::from(file_name),
            size_bytes: 148_000_000,
            modified: Some(UNIX_EPOCH + Duration::from_secs(saved)),
            info: Some(SaveInfo {
                game: String::from("FM27"),
                build: String::from("27.0.0+2493426"),
                build_number: 2_493_426,
                known_build: true,
                db_version: String::from("27.0.0+0"),
                game_date: Some(game_date),
                time_slot: 2,
                section_schemas: Vec::new(),
            }),
            error: None,
            read_ms: 5.0,
        }
    }

    fn date(year: u16, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }

    fn snapshot(id: i64, imported_at: &str) -> Snapshot {
        Snapshot {
            id,
            source: String::from("/saves/Benfica.fm"),
            save_name: String::from("Miguel Paulo - Benfica"),
            game: String::from("FM27"),
            build: String::from("27.0.0+2493426"),
            game_date: Some(String::from("2034-06-30")),
            size_bytes: 148_000_000,
            imported_at: String::from(imported_at),
        }
    }

    /// The three careers of this machine in the order discovery lists them: the live snapshot, the
    /// test folder's saves, then the game's own folder.
    fn machine() -> Vec<SaveEntry> {
        vec![
            save(
                "Miguel Paulo - Benfica",
                "current.fm",
                date(2028, 7, 25),
                1_790_000_000,
            ),
            save(
                "Miguel Paulo - Benfica",
                "Miguel Paulo - Benfica-before-direct-display.fm",
                date(2026, 7, 13),
                1_780_000_000,
            ),
            save(
                "Miguel Paulo - Benfica",
                "Benfica-before-startup-repair-20261110.fm",
                date(2027, 6, 6),
                1_785_000_000,
            ),
            save(
                "Miguel Paulo - Chelsea",
                "Miguel Paulo - Chelsea.fm",
                date(2026, 7, 20),
                1_770_000_000,
            ),
            save(
                "Miguel Paulo - Chelsea",
                "last save overwrite backup.fm",
                date(2026, 7, 20),
                1_769_000_000,
            ),
        ]
    }

    #[test]
    fn a_career_groups_by_the_name_its_container_carries_not_its_file_name() {
        let entries = machine();
        let groups = group_saves(&entries);
        assert_eq!(groups.len(), 2, "the sidebar invented a career: {groups:?}");
        assert_eq!(groups[0].name, "Miguel Paulo - Benfica");
        assert_eq!(groups[0].saves, vec![0, 2, 1]);
        assert_eq!(groups[1].name, "Miguel Paulo - Chelsea");
        // The overwrite backup is Chelsea's, though nothing in its file name says so.
        assert_eq!(groups[1].saves, vec![3, 4]);
    }

    #[test]
    fn the_most_recently_written_career_comes_first_and_its_newest_file_with_it() {
        let entries = machine();
        let groups = group_saves(&entries);
        assert_eq!(groups[0].name, "Miguel Paulo - Benfica");
        let newest = groups[0].saves[0];
        let older = groups[0].saves[1];
        assert!(
            entries[newest].modified > entries[older].modified,
            "the group's first save is not its newest"
        );
        assert_eq!(entries[newest].file_name, "current.fm");
    }

    #[test]
    fn a_career_whose_files_report_no_time_sorts_last_and_keeps_discovery_order() {
        let mut entries = vec![
            save("Untimed", "untimed.fm", date(2026, 7, 13), 0),
            save("Timed", "timed.fm", date(2026, 7, 13), 1_780_000_000),
        ];
        entries[0].modified = None;
        let groups = group_saves(&entries);
        assert_eq!(groups[0].name, "Timed");
        assert_eq!(groups[1].name, "Untimed");
        assert_eq!(
            group_heading(&groups[1], &entries, &iso_utc()),
            "1 save  ·  2026-07-13  ·  saved unknown"
        );
    }

    #[test]
    fn a_career_heading_names_the_count_and_its_newest_save_two_facts() {
        let entries = machine();
        let groups = group_saves(&entries);
        assert_eq!(
            group_heading(&groups[0], &entries, &iso_utc()),
            "3 saves  ·  2028-07-25  ·  saved 2026-09-21 14:13"
        );
        assert_eq!(
            group_heading(&groups[1], &entries, &iso_utc()),
            "2 saves  ·  2026-07-20  ·  saved 2026-02-02 02:40"
        );
    }

    #[test]
    fn a_row_drops_the_career_its_group_already_names() {
        let entries = machine();
        let career = entries[2].name.clone();
        let row = row_name(&entries[2], &career);
        assert!(
            !row.starts_with(&career),
            "{row:?} repeats the career {career:?} above it"
        );
        assert!(entries[2].file_name.ends_with(&row), "{row:?}");
        // A file whose name is not the career's keeps its whole name.
        assert_eq!(
            row_name(&entries[2], "Some Other Career"),
            entries[2].file_name
        );
    }

    #[test]
    fn a_row_title_wraps_at_its_separators_and_keeps_its_extension_whole() {
        assert_eq!(
            name_units("before-direct-display.fm"),
            ["before-", "direct-", "display.fm"]
        );
        assert_eq!(
            name_units("last save overwrite backup.fm"),
            ["last ", "save ", "overwrite ", "backup.fm"]
        );
        assert_eq!(name_units("a_b.2027.fm"), ["a_", "b.", "2027.fm"]);
        assert_eq!(name_units("123.fm"), ["123.fm"]);
        assert_eq!(name_units("trailing-.fm"), ["trailing-.fm"]);
        assert_eq!(name_units("noext"), ["noext"]);
        assert_eq!(name_units("").concat(), "");
        for name in ["before-direct-display.fm", "a_b.2027.fm", "x - y.fm"] {
            assert_eq!(name_units(name).concat(), name);
        }
    }

    #[test]
    fn a_file_named_for_its_career_keeps_its_name_rather_than_becoming_dot_fm() {
        let named = save("123", "123.fm", date(2026, 7, 13), 1_780_000_000);
        assert_eq!(row_name(&named, "123"), "123.fm");
        let auto = save("Auto", "Auto.fm", date(2026, 7, 13), 1_780_000_000);
        assert_eq!(row_name(&auto, "Auto"), "Auto.fm");
        // Only separators after the career: still the whole name.
        let dashed = save("Club", "Club - .fm", date(2026, 7, 13), 1_780_000_000);
        assert_eq!(row_name(&dashed, "Club"), "Club - .fm");
        let tail = save(
            "Club",
            "Club - Autosave 2.fm",
            date(2026, 7, 13),
            1_780_000_000,
        );
        assert_eq!(row_name(&tail, "Club"), "Autosave 2.fm");
    }

    #[test]
    fn an_empty_list_has_no_count_and_dates_wrap_whole() {
        assert_eq!(careers_count(0, 0), None);
        assert_eq!(careers_count(2, 5).as_deref(), Some("2 · 5 saves"));
        assert_eq!(careers_count(1, 1).as_deref(), Some("1 · 1 save"));
        let entries = machine();
        assert_eq!(
            save_parts(&entries[2], &iso_utc()),
            ["2027-06-06", "saved 2026-07-25 17:20"]
        );
        let groups = group_saves(&entries);
        assert_eq!(
            group_heading_parts(&groups[0], &entries, &iso_utc()),
            ["3 saves", "2028-07-25", "saved 2026-09-21 14:13"]
        );
    }

    #[test]
    fn a_row_names_the_in_game_date_and_when_the_game_last_saved_the_file() {
        let entries = machine();
        assert_eq!(
            save_line(&entries[2], &iso_utc()),
            "2027-06-06  ·  saved 2026-07-25 17:20"
        );
        let mut unreadable = entries[2].clone();
        unreadable.info = None;
        assert_eq!(
            save_line(&unreadable, &iso_utc()),
            "date unreadable  ·  saved 2026-07-25 17:20"
        );
    }

    #[test]
    fn a_sqlite_stamp_parses_into_the_instant_it_records() {
        let parsed = imported_at("2026-11-21 18:04:05").expect("a CURRENT_TIMESTAMP stamp parses");
        assert_eq!(fm_core::backup::timestamp(parsed), "20261121T180405000Z");
        assert_eq!(imported_at("1970-01-01 00:00:00"), Some(UNIX_EPOCH));
        for malformed in [
            "",
            "2026-11-21",
            "2026-11-21 18:04",
            "2026-13-21 18:04:05",
            "2026-11-21 24:04:05",
            "2026/11/21 18:04:05",
            "2026-11-21T18:04:0x",
            "1969-12-31 23:59:59",
        ] {
            assert_eq!(imported_at(malformed), None, "{malformed:?} parsed");
        }
    }

    #[test]
    fn a_save_written_after_its_import_says_so_and_one_written_before_says_nothing() {
        let imported = imported_at("2026-11-21 18:04:00").expect("a stamp");
        let seconds = imported.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let entry = save(
            "Miguel Paulo - Benfica",
            "current.fm",
            date(2028, 7, 25),
            seconds,
        );
        assert_eq!(
            written_since_import(&entry, &snapshot(2, "2026-11-21 18:04:00")),
            None
        );

        let written = written_since_import(&entry, &snapshot(2, "2026-11-21 17:04:00"))
            .expect("a newer file says so");
        assert_eq!(written.snapshot_id, 2);
        assert_eq!(
            written.line(),
            "This save was written after snapshot 2 was imported (last saved 2026-11-21 18:04)."
        );

        // A day later in the file's own time is later than a stamp written out in a month whose
        // name sorts before it: the two are compared as instants, not as strings.
        let later = save(
            "Miguel Paulo - Benfica",
            "current.fm",
            date(2028, 7, 25),
            seconds + 86_400,
        );
        assert!(written_since_import(&later, &snapshot(2, "2026-12-01 09:00:00")).is_none());
        assert!(written_since_import(&later, &snapshot(2, "2026-11-21 17:04:00")).is_some());
        // A stamp the catalog cannot explain is not a reason to warn.
        assert!(written_since_import(&later, &snapshot(2, "yesterday")).is_none());
    }

    #[test]
    fn the_catalog_line_names_when_data_was_imported_without_technical_ids() {
        let now = imported_at("2026-11-21 20:04:00").expect("a stamp");
        assert_eq!(
            catalog_line(Some(&snapshot(2, "2026-11-21 18:04:00")), now, &iso_utc()),
            "Data imported 2 hours ago"
        );
        assert_eq!(catalog_line(None, now, &iso_utc()), "Not imported yet");
        assert_eq!(
            catalog_line(Some(&snapshot(3, "bad stamp")), now, &iso_utc()),
            "Data imported"
        );
        assert_eq!(ago(now, now), "just now");
        assert_eq!(ago(now - Duration::from_secs(90), now), "1 minute ago");
        assert_eq!(
            ago(now - Duration::from_secs(3 * 86_400), now),
            "3 days ago"
        );
    }

    #[test]
    fn exact_import_time_and_save_rows_follow_the_chosen_display_formats() {
        let now = imported_at("2026-11-21 20:04:00").unwrap();
        let prefs = Preferences {
            date_style: DateStyle::European,
            zone: Zone::Utc,
            import_time: ImportTime::Exact,
            ..Preferences::default()
        };
        assert_eq!(
            catalog_line(Some(&snapshot(2, "2026-11-21 18:04:00")), now, &prefs),
            "Data imported 21/11/2026 18:04"
        );
        assert!(save_line(&machine()[0], &prefs).starts_with("25/07/2028  ·  saved "));
    }

    #[test]
    fn latest_save_index_picks_the_newest_save_of_the_most_recently_played_career() {
        assert_eq!(DEFAULT_VISIBLE_SAVES, 3);
        assert_eq!(latest_save_index(&[]), None);

        let entries = machine();
        assert_eq!(latest_save_index(&entries), Some(0));

        // Even when the newest career appears later in discovery order, its newest save wins.
        let scrambled = vec![
            save(
                "Chelsea",
                "chelsea-old.fm",
                date(2026, 7, 10),
                1_700_000_000,
            ),
            save("Benfica", "benfica-old.fm", date(2027, 1, 1), 1_750_000_000),
            save("Benfica", "benfica-new.fm", date(2028, 5, 1), 1_795_000_000),
            save("Chelsea", "chelsea-new.fm", date(2026, 8, 1), 1_780_000_000),
        ];
        assert_eq!(latest_save_index(&scrambled), Some(2));
    }
}
