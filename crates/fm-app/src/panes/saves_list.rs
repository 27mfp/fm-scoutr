//! Career grouping, row titles, and save-watch staleness formatting for the sidebar.

use crate::i18n::{self, Language};
use crate::preferences::{ImportTime, Preferences};
use crate::saves::{self, SaveEntry};
use crate::saves_view::count_of;
use fm_store::Snapshot;
use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[allow(dead_code)]
pub const DEFAULT_VISIBLE_SAVES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub saves: Vec<usize>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub snapshot_id: i64,
    pub last_saved: String,
}
#[allow(dead_code)]
pub fn latest_save_index(entries: &[SaveEntry]) -> Option<usize> {
    group_saves(entries)
        .first()
        .and_then(|g| g.saves.first().copied())
}
#[cfg(test)]
pub fn group_heading(g: &Group, entries: &[SaveEntry], d: &Preferences) -> String {
    group_heading_parts(g, entries, d).join("  ·  ")
}
#[cfg(test)]
pub fn save_line(entry: &SaveEntry, d: &Preferences) -> String {
    save_parts(entry, d).join("  ·  ")
}
pub fn save_count_in(saves: usize, lang: Language) -> String {
    match lang {
        Language::English => count_of(saves, "save"),
        Language::Portuguese => {
            if saves == 1 {
                String::from("1 gravação")
            } else {
                format!("{saves} gravações")
            }
        }
    }
}
pub fn older_saves_label(n: usize, lang: Language) -> String {
    match lang {
        Language::English => format!("Show {}…", count_of(n, "older save")),
        Language::Portuguese => {
            if n == 1 {
                String::from("Mostrar mais 1 gravação anterior…")
            } else {
                format!("Mostrar mais {n} gravações anteriores…")
            }
        }
    }
}
#[cfg(test)]
pub fn careers_count(careers: usize, saves: usize) -> Option<String> {
    careers_count_in(careers, saves, Language::English)
}
pub fn careers_count_in(careers: usize, saves: usize, lang: Language) -> Option<String> {
    (saves > 0).then(|| format!("{careers} · {}", save_count_in(saves, lang)))
}
fn split_ext(name: &str) -> (&str, &str) {
    name.rfind('.')
        .filter(|&i| i > 0)
        .map_or((name, ""), |i| name.split_at(i))
}
pub fn written_since_import(entry: &SaveEntry, snapshot: &Snapshot) -> Option<Written> {
    (entry.modified? > imported_at(&snapshot.imported_at)?).then(|| Written {
        snapshot_id: snapshot.id,
        last_saved: saves::last_saved_label(entry.modified),
    })
}

impl Written {
    #[cfg(test)]
    pub fn line(&self) -> String {
        format!(
            "This save was written after snapshot {} was imported (last saved {}).",
            self.snapshot_id, self.last_saved
        )
    }
}

pub fn group_saves(entries: &[SaveEntry]) -> Vec<Group> {
    let mut by_name: HashMap<&str, usize> = HashMap::with_capacity(entries.len());
    let mut groups: Vec<Group> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let slot = *by_name.entry(&e.name).or_insert_with(|| {
            groups.push(Group {
                name: e.name.clone(),
                saves: vec![],
            });
            groups.len() - 1
        });
        groups[slot].saves.push(i);
    }
    for g in &mut groups {
        g.saves
            .sort_by(|a, b| entries[*b].modified.cmp(&entries[*a].modified));
    }
    groups.sort_by(|a, b| {
        let m = |g: &Group| g.saves.first().and_then(|&i| entries.get(i)?.modified);
        m(b).cmp(&m(a)).then_with(|| a.name.cmp(&b.name))
    });
    groups
}

#[cfg(test)]
pub fn group_heading_parts(g: &Group, entries: &[SaveEntry], d: &Preferences) -> Vec<String> {
    let mut parts = vec![count_of(g.saves.len(), "save")];
    if let Some(n) = g.saves.first().and_then(|&i| entries.get(i)) {
        parts.extend(save_parts(n, d));
    }
    parts
}
pub fn group_heading_parts_in(g: &Group, entries: &[SaveEntry], d: &Preferences) -> Vec<String> {
    let mut parts = vec![save_count_in(g.saves.len(), d.language)];
    if let Some(n) = g.saves.first().and_then(|&i| entries.get(i)) {
        parts.extend(save_parts_in(n, d));
    }
    parts
}

/// Two letters for a career's avatar: the first letters of its first two words, or the first two
/// letters of a single word.
pub fn career_initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let letters: Vec<char> = match words.as_slice() {
        [] => Vec::new(),
        [one] => one.chars().take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    letters.iter().flat_map(|c| c.to_uppercase()).collect()
}

#[cfg(test)]
pub fn save_parts(entry: &SaveEntry, d: &Preferences) -> Vec<String> {
    let date = entry.info.as_ref().map_or_else(
        || "date unreadable".into(),
        |i| {
            i.game_date
                .map_or_else(|| "no date".into(), |g| d.game_date(g))
        },
    );
    vec![
        date,
        format!("saved {}", d.optional_timestamp(entry.modified)),
    ]
}
pub fn save_parts_in(entry: &SaveEntry, d: &Preferences) -> Vec<String> {
    let date = entry.info.as_ref().map_or_else(
        || i18n::tr(d.language, "date unreadable").into(),
        |i| {
            i.game_date.map_or_else(
                || i18n::tr(d.language, "no date").into(),
                |g| d.game_date(g),
            )
        },
    );
    let saved_word = match d.language {
        Language::English => "saved",
        Language::Portuguese => "guardado",
    };
    vec![
        date,
        format!("{saved_word} {}", d.optional_timestamp(entry.modified)),
    ]
}

pub fn row_name(entry: &SaveEntry, career: &str) -> String {
    let (stem, ext) = split_ext(&entry.file_name);
    stem.strip_prefix(career)
        .map(|r| r.trim_start_matches([' ', '-', '_']))
        .filter(|r| !r.trim().is_empty())
        .map_or_else(|| entry.file_name.clone(), |r| format!("{r}{ext}"))
}

pub fn name_units(name: &str) -> Vec<String> {
    let (stem, ext) = split_ext(name);
    let (mut units, mut unit) = (Vec::new(), String::new());
    for ch in stem.chars() {
        unit.push(ch);
        if matches!(ch, '-' | '_' | '.' | ' ') {
            units.push(std::mem::take(&mut unit));
        }
    }
    match units.last_mut() {
        Some(last) if unit.is_empty() => last.push_str(ext),
        _ => {
            unit.push_str(ext);
            units.push(unit);
        }
    }
    units
}

pub fn imported_at(stamp: &str) -> Option<SystemTime> {
    let b = stamp.as_bytes();
    let ok = b.len() == 19
        && matches!(
            (b[4], b[7], b[10], b[13], b[16]),
            (b'-', b'-', b' ' | b'T', b':', b':')
        )
        && b.iter()
            .enumerate()
            .all(|(i, c)| matches!(i, 4 | 7 | 10 | 13 | 16) || c.is_ascii_digit());
    let p = |r: std::ops::Range<usize>| ok.then(|| stamp[r].parse::<u32>().ok()).flatten();
    let dt = chrono::NaiveDate::from_ymd_opt(p(0..4)? as i32, p(5..7)?, p(8..10)?)?.and_hms_opt(
        p(11..13)?,
        p(14..16)?,
        p(17..19)?,
    )?;
    Some(UNIX_EPOCH + Duration::from_secs(u64::try_from(dt.and_utc().timestamp()).ok()?))
}

pub fn ago(at: SystemTime, now: SystemTime) -> String {
    let s = now.duration_since(at).map(|e| e.as_secs()).unwrap_or(0);
    let (n, u) = match s {
        0..60 => return "just now".into(),
        60..3_600 => (s / 60, "minute"),
        3_600..86_400 => (s / 3_600, "hour"),
        _ => (s / 86_400, "day"),
    };
    format!("{} ago", count_of(n as usize, u))
}

pub fn catalog_line(snapshot: Option<&Snapshot>, now: SystemTime, d: &Preferences) -> String {
    let Some(s) = snapshot else {
        return "Not imported yet".into();
    };
    let Some(at) = imported_at(&s.imported_at) else {
        return "Data imported".into();
    };
    let t = match d.import_time {
        ImportTime::Relative => ago(at, now),
        ImportTime::Exact => d.timestamp(at),
    };
    format!("Data imported {t}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn career_initials_use_two_words_or_two_letters() {
        use super::career_initials as i;
        assert_eq!(i("Tiago Ramos - Houston oferta"), "TR");
        assert_eq!(i("scoutr-dogfood-small"), "SD");
        assert_eq!(i("Benfica"), "BE");
        assert_eq!(i("---"), "");
    }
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
            save_name: String::from("Carlos Silva - Benfica"),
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
                "Carlos Silva - Benfica",
                "current.fm",
                date(2028, 7, 25),
                1_790_000_000,
            ),
            save(
                "Carlos Silva - Benfica",
                "Carlos Silva - Benfica-before-direct-display.fm",
                date(2026, 7, 13),
                1_780_000_000,
            ),
            save(
                "Carlos Silva - Benfica",
                "Benfica-before-startup-repair-20261110.fm",
                date(2027, 6, 6),
                1_785_000_000,
            ),
            save(
                "Carlos Silva - Chelsea",
                "Carlos Silva - Chelsea.fm",
                date(2026, 7, 20),
                1_770_000_000,
            ),
            save(
                "Carlos Silva - Chelsea",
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
        assert_eq!(groups[0].name, "Carlos Silva - Benfica");
        assert_eq!(groups[0].saves, vec![0, 2, 1]);
        assert_eq!(groups[1].name, "Carlos Silva - Chelsea");
        // The overwrite backup is Chelsea's, though nothing in its file name says so.
        assert_eq!(groups[1].saves, vec![3, 4]);
    }

    #[test]
    fn the_most_recently_written_career_comes_first_and_its_newest_file_with_it() {
        let entries = machine();
        let groups = group_saves(&entries);
        assert_eq!(groups[0].name, "Carlos Silva - Benfica");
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
            "Carlos Silva - Benfica",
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
            "Carlos Silva - Benfica",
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

    #[test]
    fn portuguese_save_counts_and_parts_use_portuguese_wording() {
        assert_eq!(
            careers_count_in(1, 1, Language::Portuguese).as_deref(),
            Some("1 · 1 gravação")
        );
        assert_eq!(
            careers_count_in(2, 5, Language::Portuguese).as_deref(),
            Some("2 · 5 gravações")
        );
        assert_eq!(
            older_saves_label(1, Language::Portuguese),
            "Mostrar mais 1 gravação anterior…"
        );
        assert_eq!(
            older_saves_label(3, Language::Portuguese),
            "Mostrar mais 3 gravações anteriores…"
        );
        let pt = Preferences {
            language: Language::Portuguese,
            ..iso_utc()
        };
        let parts = save_parts_in(&machine()[0], &pt);
        assert_eq!(parts[0], "2028-07-25");
        assert!(parts[1].starts_with("guardado "), "got {}", parts[1]);
    }
}
