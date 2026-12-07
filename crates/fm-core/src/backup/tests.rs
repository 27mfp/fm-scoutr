//! Backup and restore against real files: the logic copies bytes, so its tests copy too.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use super::*;
use crate::container::{Container, FILE_MAGIC, FRAME_BASE, HEADER_SIZE, TRAILER_POINTER_AT};
use crate::info::{Date, decode_date};

const SAVE_NAME: &str = "Miguel Paulo - Benfica";

fn date(year: u16, month: u8, day: u8) -> Date {
    Date { year, month, day }
}

/// A folder of its own for one test, removed when the test ends however it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!(
            "fm-scoutr-backup-{}-{unique}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("the scratch folder is made");
        Scratch(folder)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    /// A save at this path, and the backup root beside it.
    fn save(&self, name: &str, save_name: &str, game_date: Option<Date>) -> PathBuf {
        let path = self.0.join(name);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).expect("the save's folder is made");
        }
        write_save(&path, save_name, game_date);
        path
    }

    fn root(&self) -> PathBuf {
        self.0.join("backups")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn put(buf: &mut [u8], at: usize, bytes: &[u8]) {
    buf[at..at + bytes.len()].copy_from_slice(bytes);
}

fn push_string(buf: &mut Vec<u8>, text: &[u8]) {
    buf.extend_from_slice(&(text.len() as u32).to_le_bytes());
    buf.extend_from_slice(text);
}

/// A date as the save stores it: the day of the year, then the year. The decoder is the only
/// day-of-year table in the crate, so the fixture asks it instead of repeating one.
fn packed_date(date: Date) -> [u8; 4] {
    let day_of_year = (1..=366)
        .find(|day| {
            let word = date_word(*day as u16, date.year);
            decode_date(&word, 0) == Some(date)
        })
        .expect("a real date has a day of the year");
    date_word(day_of_year as u16, date.year)
}

fn date_word(day_of_year: u16, year: u16) -> [u8; 4] {
    let mut word = [0u8; 4];
    put(&mut word, 0, &day_of_year.to_le_bytes());
    put(&mut word, 2, &year.to_le_bytes());
    word
}

/// The build whose layout the fixture is written to, and its build word.
const BUILD: &str = "27.0.0+2486695";
const BUILD_NUMBER: u32 = 2_486_695;
/// Where FM27's `game_info` layout reads each field, from the end of the database version.
const BUILD_WORD_AFTER_VERSION: usize = 38;
const FILENAME_COUNT_AFTER_VERSION: usize = 167;
const GAME_DATE_AFTER_VERSION: usize = 174;
const LATE_BUILD_WORD_AFTER_VERSION: usize = 400;

fn game_info(game_date: Date) -> Vec<u8> {
    let mut bytes = vec![0u8; 8];
    push_string(&mut bytes, b"27.0");
    let version_end = bytes.len();
    bytes.resize(version_end + 512, 0);
    put(
        &mut bytes,
        version_end + BUILD_WORD_AFTER_VERSION,
        &BUILD_NUMBER.to_le_bytes(),
    );
    // An empty filename list, so the clock sits at its unshifted offset.
    put(
        &mut bytes,
        version_end + FILENAME_COUNT_AFTER_VERSION,
        &0u32.to_le_bytes(),
    );
    put(
        &mut bytes,
        version_end + GAME_DATE_AFTER_VERSION,
        &packed_date(game_date),
    );
    put(
        &mut bytes,
        version_end + LATE_BUILD_WORD_AFTER_VERSION,
        &BUILD_NUMBER.to_le_bytes(),
    );
    bytes
}

/// The summary's own clock, which is the one the game displays: a setup string, the build
/// string, the division names, the manager header, manager and club, a club uid, then the day.
fn save_game_summary(game_date: Date) -> Vec<u8> {
    let mut bytes = vec![0u8; 8];
    push_string(&mut bytes, b"fixture setup");
    push_string(&mut bytes, BUILD.as_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 8]);
    push_string(&mut bytes, b"miguel paulo");
    push_string(&mut bytes, b"benfica");
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&packed_date(game_date));
    bytes
}

/// A save file the container reads: header, one frame per section, then the trailer
/// directory. A save's clock is all a backup test needs, since no record is decoded.
fn write_save(path: &Path, save_name: &str, game_date: Option<Date>) {
    let sections: Vec<(&str, Vec<u8>)> = match game_date {
        Some(game_date) => vec![
            ("game_info", game_info(game_date)),
            ("save_game_summary", save_game_summary(game_date)),
        ],
        None => vec![("game_db", vec![7u8; 64])],
    };
    let mut file = Vec::new();
    file.extend_from_slice(FILE_MAGIC);
    file.resize(TRAILER_POINTER_AT as usize, 0);
    file.extend_from_slice(&0u64.to_le_bytes()); // the trailer pointer, patched below
    file.resize(HEADER_SIZE as usize, 0);
    let mut entries = Vec::new();
    for (name, bytes) in &sections {
        let compressed = zstd::bulk::compress(bytes, 1).expect("zstd compresses");
        let offset = file.len() as u64;
        file.extend_from_slice(&compressed);
        entries.push((*name, offset, compressed.len() as u64, bytes.len() as u64));
    }
    let trailer_offset = file.len() as u64;
    let mut payload = Vec::new();
    push_string(&mut payload, save_name.as_bytes());
    payload.extend_from_slice(&(sections.len() as u32).to_le_bytes());
    for (name, offset, compressed, decompressed) in entries {
        push_string(&mut payload, name.as_bytes());
        payload.extend_from_slice(&4u32.to_le_bytes());
        payload.extend_from_slice(b".dat");
        payload.extend_from_slice(&(offset - FRAME_BASE).to_le_bytes());
        payload.extend_from_slice(&compressed.to_le_bytes());
        payload.extend_from_slice(&decompressed.to_le_bytes());
        payload.extend_from_slice(&0u64.to_le_bytes());
        payload.extend_from_slice(&0u64.to_le_bytes());
    }
    file.extend_from_slice(FILE_MAGIC);
    let trailer_header = crate::container::TRAILER_HEADER_SIZE as usize;
    file.resize(file.len() + trailer_header - FILE_MAGIC.len(), 0);
    file.extend_from_slice(&zstd::bulk::compress(&payload, 1).expect("zstd compresses"));
    put(
        &mut file,
        TRAILER_POINTER_AT as usize,
        &(trailer_offset - TRAILER_POINTER_AT).to_le_bytes(),
    );
    fs::write(path, &file).expect("the fixture writes");
}

/// Valid tagged backups of one career, with deterministic timestamps for retention.
fn earlier_backups(folder: &Path, source: &Path, count: usize) -> Vec<PathBuf> {
    fs::create_dir_all(folder).expect("the backup folder is made");
    (1..=count)
        .map(|day| {
            let path = folder.join(file_name(
                "Benfica",
                None,
                UNIX_EPOCH + Duration::from_secs(day as u64 * SECONDS_PER_DAY),
                &career_tag(SAVE_NAME),
            ));
            fs::copy(source, &path).expect("the earlier backup writes");
            path
        })
        .collect()
}

/// Every file name in a folder, sorted.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .expect("the folder reads")
        .map(|entry| {
            entry
                .expect("an entry reads")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// No staged copy is left in the folder, whether the run succeeded or failed.
fn assert_no_staging(folder: &Path) {
    let staged: Vec<String> = names(folder)
        .into_iter()
        .filter(|name| name.starts_with(STAGING_PREFIX) && name.ends_with(STAGING_SUFFIX))
        .collect();
    assert!(
        staged.is_empty(),
        "staged copies left in {folder:?}: {staged:?}"
    );
}

/// What a backup of `save` finds in it, as `backup` would read it.
fn source_of(save: &Path) -> Source<'_> {
    let container = Container::open(save).expect("the fixture opens");
    Source {
        path: save,
        bytes: container.file_size(),
        save_name: container.save_name.clone(),
        game_date: SaveInfo::read(&container)
            .ok()
            .and_then(|info| info.game_date),
    }
}

#[test]
fn retention_keeps_the_newest_backups_and_evicts_the_oldest_first() {
    let scratch = Scratch::new("retention");
    let save = scratch.save("Benfica.fm", SAVE_NAME, Some(date(2026, 11, 1)));
    let root = scratch.root();
    let earlier = earlier_backups(&root.join("Benfica"), &save, DEFAULT_KEEP);

    let (made, evicted) = backup(&save, &root, DEFAULT_KEEP).expect("the save backs up");

    assert_eq!(evicted, vec![earlier[0].clone()]);
    assert!(!earlier[0].exists());
    let listed = list_save(&save, &root).expect("the folder lists");
    assert_eq!(listed.len(), DEFAULT_KEEP);
    assert_eq!(listed[0].path, made.path, "the new copy is the newest");
    assert!(earlier[1..].iter().all(|path| path.exists()));
}

#[test]
fn keeping_one_copy_evicts_every_earlier_backup() {
    let scratch = Scratch::new("keep-one");
    let save = scratch.save("Benfica.fm", SAVE_NAME, None);
    let root = scratch.root();
    let earlier = earlier_backups(&root.join("Benfica"), &save, 3);

    let (made, evicted) = backup(&save, &root, 1).expect("the save backs up");

    assert_eq!(evicted, earlier);
    let listed = list_save(&save, &root).expect("the folder lists");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].path, made.path);
}

#[test]
fn retention_keeps_each_careers_copies_in_a_shared_folder() {
    let scratch = Scratch::new("shared-stem");
    let first = scratch.save("live-a/Benfica!.fm", "Career A", Some(date(2026, 11, 1)));
    let second = scratch.save("live-b/Benfica?.fm", "Career B", Some(date(2026, 11, 2)));
    let root = scratch.root();
    let (old_first, _) = backup(&first, &root, 2).unwrap();
    let (old_second, _) = backup(&second, &root, 2).unwrap();
    assert_eq!(old_first.path.parent(), old_second.path.parent());
    std::thread::sleep(Duration::from_millis(2));

    let (new_first, evicted) = backup(&first, &root, 1).unwrap();
    assert!(
        old_second.path.exists(),
        "first career evicted the second career's copy"
    );
    assert_eq!(evicted, [old_first.path]);

    let (new_second, evicted) = backup(&second, &root, 1).unwrap();
    assert!(
        new_first.path.exists(),
        "second career evicted the first career's copy"
    );
    assert_eq!(evicted, [old_second.path]);
    assert!(new_second.path.exists());
}

#[test]
fn an_untagged_legacy_backup_is_listed_and_never_evicted() {
    let scratch = Scratch::new("legacy");
    let save = scratch.save("Benfica.fm", SAVE_NAME, None);
    let root = scratch.root();
    let folder = root.join("Benfica");
    fs::create_dir_all(&folder).unwrap();
    let legacy = folder.join("Benfica-no-date-20200101T120000000Z.fm");
    fs::copy(&save, &legacy).unwrap();

    let (made, evicted) = backup(&save, &root, 1).unwrap();

    assert!(legacy.exists(), "retention evicted a legacy backup");
    assert!(evicted.is_empty());
    let listed = list_save(&save, &root).unwrap();
    assert_eq!(
        listed.into_iter().map(|copy| copy.path).collect::<Vec<_>>(),
        [made.path, legacy]
    );
}

#[test]
fn a_backup_may_not_keep_nothing_at_all() {
    let scratch = Scratch::new("keep-zero");
    let save = scratch.save("Benfica.fm", SAVE_NAME, None);
    let root = scratch.root();

    let error = backup(&save, &root, 0).expect_err("keeping nothing is refused");

    assert!(error.to_string().contains("at least one"), "{error}");
    assert!(!root.exists(), "a refused run copies nothing");
}

#[test]
fn a_backup_is_named_for_its_save_its_game_date_and_its_time() {
    let scratch = Scratch::new("naming");
    let save = scratch.save(
        "Miguel Paulo - Benfica.fm",
        SAVE_NAME,
        Some(date(2026, 11, 1)),
    );
    let root = scratch.root();

    let (made, evicted) = backup(&save, &root, DEFAULT_KEEP).expect("the save backs up");

    assert!(evicted.is_empty());
    assert_eq!(
        made.path.parent().and_then(Path::file_name),
        Some(std::ffi::OsStr::new("Miguel_Paulo_-_Benfica")),
        "the folder is the save's stem, made safe"
    );
    let name = made
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .expect("a backup name reads as text");
    assert!(
        name.starts_with("Miguel_Paulo_-_Benfica-2026-11-01-"),
        "{name}"
    );
    assert!(name.ends_with(&format!("~{}.fm", career_tag(SAVE_NAME))));
    let listed = list(&root).expect("the root lists");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].save_name, "Miguel_Paulo_-_Benfica");
    assert_eq!(listed[0].game_date, Some(date(2026, 11, 1)));
    assert_eq!(listed[0].bytes, made.bytes);
    assert_eq!(timestamp(listed[0].created), timestamp(made.created));
}

#[test]
fn a_backup_name_reads_back_as_the_fields_it_holds() {
    let named = parse_name("Miguel_Paulo_-_Benfica-2026-11-01-20261121T101112123Z.fm")
        .expect("a backup name parses");
    assert_eq!(named.0, "Miguel_Paulo_-_Benfica");
    assert_eq!(named.1, Some(date(2026, 11, 1)));
    assert_eq!(timestamp(named.2), "20261121T101112123Z");

    let undated =
        parse_name("Benfica-no-date-20200101T120000000Z.fm").expect("a name with no date parses");
    assert_eq!(undated.0, "Benfica");
    assert_eq!(undated.1, None);

    // Anything that is not a backup name is left alone rather than read as one.
    assert_eq!(parse_name("Benfica.fm"), None);
    assert_eq!(parse_name("Benfica-2026-11-01-nope.fm"), None);
    assert_eq!(
        parse_name("Benfica-2026-11-01-20261121T101112123Z.txt"),
        None
    );
}

#[test]
fn a_restore_refuses_a_target_the_game_has_played_past() {
    let scratch = Scratch::new("newer-target");
    let earlier = scratch.save("earlier/Benfica.fm", SAVE_NAME, Some(date(2026, 11, 1)));
    let root = scratch.root();
    let (made, _) = backup(&earlier, &root, DEFAULT_KEEP).expect("the save backs up");
    let target = scratch.save("live/Benfica.fm", SAVE_NAME, Some(date(2026, 12, 1)));
    let before = fs::read(&target).expect("the target reads");

    let error = restore(&made.path, &target, &root, false).expect_err("a later target is refused");

    assert!(error.to_string().contains("2026-12-01"), "{error}");
    assert_eq!(fs::read(&target).expect("the target reads"), before);
    assert_no_staging(target.parent().expect("the target has a folder"));

    restore(&made.path, &target, &root, true).expect("--force restores anyway");
    assert_eq!(
        fs::read(&target).expect("the target reads"),
        fs::read(&earlier).expect("the backup reads")
    );
}

#[test]
fn a_restore_refuses_a_backup_of_another_career() {
    let scratch = Scratch::new("another-career");
    let other = scratch.save("Sporting.fm", "Ana Silva - Sporting", None);
    let root = scratch.root();
    let (made, _) = backup(&other, &root, DEFAULT_KEEP).expect("the save backs up");
    let target = scratch.save("Benfica.fm", SAVE_NAME, None);
    let before = fs::read(&target).expect("the target reads");

    let error = restore(&made.path, &target, &root, true).expect_err("another career is refused");

    let message = error.to_string();
    assert!(message.contains("Ana Silva - Sporting"), "{message}");
    assert!(message.contains(SAVE_NAME), "{message}");
    assert_eq!(fs::read(&target).expect("the target reads"), before);
}

#[test]
fn a_file_that_is_not_a_save_is_neither_backed_up_nor_restored() {
    let scratch = Scratch::new("not-a-save");
    let junk = scratch.path().join("junk.fm");
    fs::write(&junk, b"not a save at all").expect("the junk file writes");
    let root = scratch.root();

    assert!(backup(&junk, &root, DEFAULT_KEEP).is_err());
    assert!(!root.exists(), "a refused run copies nothing");

    let target = scratch.save("Benfica.fm", SAVE_NAME, None);
    let before = fs::read(&target).expect("the target reads");
    assert!(restore(&junk, &target, &root, true).is_err());
    assert_eq!(fs::read(&target).expect("the target reads"), before);
}

#[test]
fn a_restore_will_not_replace_something_that_was_never_a_save() {
    let scratch = Scratch::new("junk-target");
    let save = scratch.save("Benfica.fm", SAVE_NAME, None);
    let root = scratch.root();
    let (made, _) = backup(&save, &root, DEFAULT_KEEP).expect("the save backs up");
    let target = scratch.path().join("live/Benfica.fm");
    fs::create_dir_all(target.parent().expect("the target has a folder"))
        .expect("the target folder is made");
    fs::write(&target, b"notes, not a save").expect("the stray file writes");

    for force in [false, true] {
        assert!(restore_to_save(&made.path, &target, &root, force).is_err());
        assert_eq!(
            fs::read(&target).expect("the target reads"),
            b"notes, not a save"
        );
    }

    assert!(restore(&made.path, &target, &root, false).is_err());
    let report = restore(&made.path, &target, &root, true).expect("force replaces the file");
    assert!(report.copy.is_none());
    assert_eq!(fs::read(&target).unwrap(), fs::read(&save).unwrap());
}

#[test]
fn a_round_trip_leaves_the_save_byte_identical() {
    let scratch = Scratch::new("round-trip");
    let save = scratch.save("Benfica.fm", SAVE_NAME, Some(date(2026, 11, 1)));
    let root = scratch.root();
    let (made, _) = backup(&save, &root, DEFAULT_KEEP).expect("the save backs up");
    let fresh = scratch.path().join("restored/Benfica.fm");
    fs::create_dir_all(fresh.parent().expect("the fresh target has a folder"))
        .expect("the fresh folder is made");

    restore(&made.path, &fresh, &root, false).expect("a new target restores");

    assert_eq!(
        fs::read(&fresh).expect("the restored save reads"),
        fs::read(&save).expect("the save reads")
    );
    let container = Container::open(&fresh).expect("the restored save opens");
    assert_eq!(container.save_name, SAVE_NAME);
    assert_eq!(
        crate::info::SaveInfo::read(&container)
            .expect("the restored save reads its clock")
            .game_date,
        Some(date(2026, 11, 1))
    );
}

#[test]
fn a_restore_keeps_the_save_it_replaces() {
    for (year, month, day) in [(2026, 11, 1), (2028, 2, 29), (2030, 12, 30)] {
        for (incoming, displaced) in [
            (Some(date(year, month, day)), Some(date(year + 1, 1, 1))),
            (Some(date(year + 1, 1, 1)), Some(date(year, month, day))),
            (None, Some(date(year, month, day))),
            (Some(date(year, month, day)), None),
        ] {
            let scratch = Scratch::new("kept-copy");
            let saved = scratch.save("earlier/Benfica.fm", SAVE_NAME, incoming);
            let root = scratch.root();
            let (made, _) =
                backup(&saved, &root, DEFAULT_KEEP).expect("the incoming save backs up");
            let target = scratch.save("live/Benfica.fm", SAVE_NAME, displaced);
            let before = fs::read(&target).expect("the target reads before the restore");

            let report =
                restore(&made.path, &target, &root, true).expect("the forced restore runs");

            let copy = report.copy.expect("the save it replaced is kept");
            assert!(
                copy.path.starts_with(&root),
                "{incoming:?} over {displaced:?}"
            );
            assert_eq!(
                fs::read(&copy.path).unwrap(),
                before,
                "displaced save bytes"
            );
            assert_eq!(
                fs::read(&target).unwrap(),
                fs::read(&saved).unwrap(),
                "incoming save bytes"
            );
            let container = Container::open(&copy.path).expect("the kept copy opens as a save");
            assert_eq!(container.save_name, SAVE_NAME);
            assert_eq!(
                crate::info::SaveInfo::read(&container)
                    .ok()
                    .and_then(|info| info.game_date),
                displaced,
                "the copy carries the date of the replaced save"
            );
        }
    }
}

#[test]
fn a_restore_completes_when_its_own_backup_is_the_oldest() {
    let scratch = Scratch::new("oldest-backup");
    let earlier = scratch.save("earlier/Benfica.fm", SAVE_NAME, Some(date(2026, 11, 1)));
    let root = scratch.root();
    // Six copies of the same save, all kept, so the oldest is both the one to restore from and
    // the one retention must evict once the safety copy makes seven. The stamp in a name is
    // only millisecond-granular, so the calls are spaced to keep every name distinct.
    let mut made = Vec::new();
    for _ in 0..6 {
        let (copy, _) = backup(&earlier, &root, 6).expect("the earlier save backs up");
        made.push(copy.path);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        list_save(&earlier, &root).expect("the folder lists").len(),
        6,
        "six distinct copies"
    );
    let oldest = made[0].clone();
    let restored_bytes = fs::read(&oldest).expect("the oldest copy reads");
    let target = scratch.save("live/Benfica.fm", SAVE_NAME, Some(date(2026, 12, 1)));

    let report = restore(&oldest, &target, &root, true).expect("the restore completes");

    assert!(!report.evicted.is_empty(), "retention had to make room");
    assert!(
        report.evicted.contains(&oldest),
        "the copy being restored from was evicted: {:?}",
        report.evicted
    );
    assert!(!oldest.exists());
    assert_eq!(
        fs::read(&target).expect("the target reads"),
        restored_bytes,
        "the staged copy survived the eviction of its source"
    );
}

#[test]
fn a_stamp_reads_back_as_the_moment_it_was_written_for() {
    let now = SystemTime::now();
    let stamp = timestamp(now);
    assert_eq!(stamp.len(), 19);
    let read = parse_timestamp(&stamp).expect("a stamp parses");
    // A stamp carries milliseconds, so it comes back within one of them.
    let drift = now
        .duration_since(read)
        .or_else(|_| read.duration_since(now))
        .expect("both are times");
    assert!(drift < Duration::from_millis(1), "{drift:?}");
}

#[test]
fn a_copy_that_fails_its_check_is_never_listed_and_leaves_no_staging() {
    let scratch = Scratch::new("failed-copy");
    let save = scratch.save("Benfica.fm", SAVE_NAME, None);
    let root = scratch.root();
    let folder = root.join("Benfica");
    let earlier = earlier_backups(&folder, &save, 1);
    let good = fs::read(&earlier[0]).expect("the earlier backup reads");
    let at = UNIX_EPOCH + Duration::from_millis(1_700_000_000_000);

    for (case, mut source) in [
        ("a size the save never had", source_of(&save)),
        ("another career's name", source_of(&save)),
    ] {
        if case.starts_with("a size") {
            source.bytes += 1;
        } else {
            source.save_name = String::from("Ana Silva - Sporting");
        }

        let error = store(&source, &root, DEFAULT_KEEP, at).expect_err(case);

        assert!(error.to_string().contains("the copy at"), "{case}: {error}");
        let listed = list_save(&save, &root).expect("the folder lists");
        assert_eq!(
            listed.into_iter().map(|copy| copy.path).collect::<Vec<_>>(),
            earlier,
            "{case}: a failed copy was listed"
        );
        assert_no_staging(&folder);
        assert_eq!(
            fs::read(&earlier[0]).expect("the earlier backup reads"),
            good,
            "{case}"
        );
        let files: Vec<String> = names(&folder)
            .into_iter()
            .filter(|name| name != BACKUP_LOCK)
            .collect();
        assert_eq!(files.len(), 1, "{case}: {files:?}");
    }
}

#[test]
fn a_taken_name_moves_the_stamp_on_instead_of_replacing_the_file() {
    let scratch = Scratch::new("name-taken");
    let save = scratch.save("Benfica.fm", SAVE_NAME, None);
    let root = scratch.root();
    let folder = root.join("Benfica");
    fs::create_dir_all(&folder).expect("the backup folder is made");
    let source = source_of(&save);
    let tag = career_tag(SAVE_NAME);
    let at = UNIX_EPOCH + Duration::from_millis(1_700_000_000_123);
    let first = folder.join(file_name("Benfica", None, at, &tag));
    let second = folder.join(file_name(
        "Benfica",
        None,
        at + Duration::from_millis(1),
        &tag,
    ));
    fs::write(&first, b"a backup that was already here").expect("the first name is taken");
    fs::write(&second, b"another one").expect("the second name is taken");

    let (made, evicted) = store(&source, &root, DEFAULT_KEEP, at).expect("the save backs up");

    let expected = at + Duration::from_millis(2);
    assert_eq!(made.created, expected);
    assert_eq!(
        made.path,
        folder.join(file_name("Benfica", None, expected, &tag))
    );
    assert_eq!(
        fs::read(&first).expect("the first reads"),
        b"a backup that was already here"
    );
    assert_eq!(fs::read(&second).expect("the second reads"), b"another one");
    assert_eq!(
        fs::read(&made.path).expect("the new copy reads"),
        fs::read(&save).expect("the save reads")
    );
    assert!(
        evicted.is_empty(),
        "the files that were not backups were evicted: {evicted:?}"
    );
    let name = made
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .expect("a name reads");
    assert_eq!(parse_name(name).expect("the name parses").2, made.created);
    assert_eq!(timestamp(made.created), "20231114T221320125Z");
    let listed = list_save(&save, &root).expect("the folder lists");
    assert!(
        listed
            .iter()
            .any(|copy| copy.path == made.path && copy.created == made.created)
    );
    assert_no_staging(&folder);
}

#[test]
fn a_staged_copy_is_never_read_as_a_backup() {
    let scratch = Scratch::new("staged-name");
    let save = scratch.save("Benfica.fm", SAVE_NAME, Some(date(2026, 11, 1)));
    let folder = scratch.path().join("staging");
    fs::create_dir_all(&folder).expect("the folder is made");
    let source = source_of(&save);

    let staged = staged_copy(&save, &folder, source.bytes, SAVE_NAME).expect("the copy stages");

    let name = staged
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .expect("a name reads");
    assert!(
        name.starts_with(STAGING_PREFIX) && name.ends_with(STAGING_SUFFIX),
        "{name}"
    );
    assert!(
        name.len() < 40,
        "the staging name grew with the save's: {name}"
    );
    assert_eq!(parse_name(name), None);
    assert_eq!(parse_name(BACKUP_LOCK), None);
    assert_eq!(parse_name(RESTORE_LOCK), None);
    assert!(
        folder_backups(&folder)
            .expect("the folder lists")
            .is_empty()
    );
    assert_eq!(
        fs::read(staged.path()).expect("the staged copy reads"),
        fs::read(&save).expect("the save reads")
    );
    drop(staged);
    assert_no_staging(&folder);
}

#[cfg(unix)]
#[test]
fn a_copy_keeps_the_permissions_of_the_file_it_came_from() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = Scratch::new("permissions");
    let save = scratch.save("Benfica.fm", SAVE_NAME, None);
    fs::set_permissions(&save, fs::Permissions::from_mode(0o640)).expect("the mode is set");
    let root = scratch.root();

    let (made, _) = backup(&save, &root, DEFAULT_KEEP).expect("the save backs up");

    let mode = fs::metadata(&made.path)
        .expect("the copy has metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o640);
}

#[test]
fn a_restore_that_fails_leaves_the_target_and_no_staging_behind() {
    let scratch = Scratch::new("restore-failure");
    let earlier = scratch.save("earlier/Benfica.fm", SAVE_NAME, Some(date(2026, 11, 1)));
    let (made, _) = backup(&earlier, &scratch.root(), DEFAULT_KEEP).expect("the save backs up");
    let target = scratch.save("live/Benfica.fm", SAVE_NAME, Some(date(2026, 12, 1)));
    let before = fs::read(&target).expect("the target reads");
    let kept = fs::read(&made.path).expect("the backup reads");
    // A backup root that is a file cannot hold the safety copy, so the restore fails after the
    // copy is staged and before it is published.
    let blocked = scratch.path().join("not-a-folder");
    fs::write(&blocked, b"a file where the backups should go").expect("the blocker writes");

    let error =
        restore(&made.path, &target, &blocked, true).expect_err("no safety copy, no restore");

    assert!(!error.to_string().is_empty());
    assert_eq!(fs::read(&target).expect("the target reads"), before);
    assert_eq!(fs::read(&made.path).expect("the backup reads"), kept);
    assert_no_staging(target.parent().expect("the target has a folder"));
    assert_eq!(
        fs::read(&blocked).expect("the blocker reads"),
        b"a file where the backups should go"
    );
}

#[test]
fn the_restore_lock_is_not_the_backup_lock() {
    use std::fs::TryLockError;

    let scratch = Scratch::new("locks");
    let folder = scratch.path();
    assert_ne!(BACKUP_LOCK, RESTORE_LOCK);
    let probe = |name: &str| {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(folder.join(name))
            .expect("the lock file opens")
    };

    let held = lock(&folder.join(RESTORE_LOCK)).expect("the restore lock is taken");

    assert!(matches!(
        probe(RESTORE_LOCK).try_lock(),
        Err(TryLockError::WouldBlock)
    ));
    let backup_lock = probe(BACKUP_LOCK);
    assert!(
        backup_lock.try_lock().is_ok(),
        "a restore holding its lock blocks its own backup"
    );
    drop(backup_lock);
    drop(held);
    assert!(
        probe(RESTORE_LOCK).try_lock().is_ok(),
        "the lock outlived its holder"
    );
    assert!(
        folder.join(RESTORE_LOCK).exists(),
        "the lock file stays for the next run"
    );
}

#[test]
fn a_restore_waits_for_the_one_ahead_and_keeps_the_save_it_actually_replaces() {
    let scratch = Scratch::new("restore-waits");
    let earlier = scratch.save("earlier/Benfica.fm", SAVE_NAME, Some(date(2026, 11, 1)));
    let root = scratch.root();
    let (made, _) = backup(&earlier, &root, DEFAULT_KEEP).expect("the save backs up");
    let target = scratch.save("live/Benfica.fm", SAVE_NAME, Some(date(2026, 12, 1)));
    let held = lock(
        &target
            .parent()
            .expect("the target has a folder")
            .join(RESTORE_LOCK),
    )
    .expect("the restore lock is taken");
    let (finished, outcome) = std::sync::mpsc::channel();

    std::thread::scope(|scope| {
        scope.spawn(|| {
            finished
                .send(restore(&made.path, &target, &root, true))
                .expect("the test is listening");
        });
        // The restore has a long head start on this check, so one that does not wait for the
        // lock would be done by now; a waiting one is still blocked, whatever the scheduler does.
        // A correct restore never fails here, it only spends the interval.
        assert!(
            matches!(
                outcome.recv_timeout(Duration::from_millis(300)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ),
            "the restore went ahead without the lock"
        );
        // Another restore finishes while this one waits: the target now holds what it left.
        write_save(&target, SAVE_NAME, Some(date(2026, 12, 15)));
        let left = fs::read(&target).expect("the target reads");
        drop(held);

        let report = outcome
            .recv()
            .expect("the restore reports")
            .expect("it restores");

        let copy = report.copy.expect("the save it replaced is kept");
        assert_eq!(
            fs::read(&copy.path).expect("the kept copy reads"),
            left,
            "the kept copy is the save as it stood when the restore got its turn"
        );
        assert_eq!(
            fs::read(&target).expect("the target reads"),
            fs::read(&earlier).expect("the earlier save reads")
        );
    });
}

#[test]
fn overlapping_restores_each_keep_the_state_they_replace() {
    let scratch = Scratch::new("restore-overlap");
    let root = scratch.root();
    let first = scratch.save("a/Benfica.fm", SAVE_NAME, Some(date(2026, 11, 1)));
    let second = scratch.save("b/Benfica.fm", SAVE_NAME, Some(date(2026, 11, 2)));
    let (from_first, _) = backup(&first, &root, DEFAULT_KEEP).expect("the first backs up");
    let (from_second, _) = backup(&second, &root, DEFAULT_KEEP).expect("the second backs up");
    let target = scratch.save("live/Benfica.fm", SAVE_NAME, Some(date(2026, 12, 1)));
    let original = fs::read(&target).expect("the target reads");
    let (first_bytes, second_bytes) = (
        fs::read(&first).expect("the first reads"),
        fs::read(&second).expect("the second reads"),
    );
    assert_ne!(first_bytes, second_bytes);

    let (one, two) = std::thread::scope(|scope| {
        let one = scope.spawn(|| restore(&from_first.path, &target, &root, true));
        let two = scope.spawn(|| restore(&from_second.path, &target, &root, true));
        (one.join().expect("no panic"), two.join().expect("no panic"))
    });

    let copies: Vec<Vec<u8>> = [one, two]
        .into_iter()
        .map(|report| {
            let copy = report
                .expect("both restores complete")
                .copy
                .expect("both replace a save");
            fs::read(copy.path).expect("a kept copy reads")
        })
        .collect();
    let finished = fs::read(&target).expect("the target reads");
    let loser = if finished == first_bytes {
        &second_bytes
    } else {
        assert_eq!(
            finished, second_bytes,
            "the target holds neither restored save"
        );
        &first_bytes
    };
    // Whichever went first replaced the original; the other replaced what the first put there.
    assert_eq!(copies.iter().filter(|copy| **copy == original).count(), 1);
    assert_eq!(copies.iter().filter(|copy| *copy == loser).count(), 1);
    assert_no_staging(target.parent().expect("the target has a folder"));
}
