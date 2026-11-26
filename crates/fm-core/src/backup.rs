//! Backup copies of a save file, and putting one back.
//!
//! A backup is a byte copy of the whole save, so restoring it is exact. A folder named for
//! the file's safe stem holds the copies, and each name carries the stem, in-game date and
//! UTC timestamp. New names also carry a hash of the career name stored in the container.
//! Retention checks the tag and the container before deleting a copy. Legacy copies remain
//! visible in listings, which read names and file metadata.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::container::{Container, Error, Result};
use crate::info::{Date, SaveInfo};
use crate::paths;

/// How many backups of one save are kept unless the caller asks for another count.
pub const DEFAULT_KEEP: usize = 5;

const EXTENSION: &str = "fm";
const NO_DATE: &str = "no-date";
const CAREER_SEPARATOR: char = '~';
const CAREER_TAG_LEN: usize = 32;
const MAX_FILENAME_BYTES: usize = 255;
/// Where a restore writes before it puts the copy in place, so a failure part-way through
/// never leaves a half-written save where the game expects a whole one.
const RESTORING_SUFFIX: &str = ".restoring";

const SECONDS_PER_DAY: u64 = 86_400;

/// One backup file, as its name and size describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    /// The save file's stem, reduced to what a file name may hold. A listing takes it from
    /// the name, so it reads no save bytes.
    pub save_name: String,
    pub game_date: Option<Date>,
    pub bytes: u64,
    pub created: SystemTime,
}

/// The folder every backup lives below: `$FM_SCOUTR_BACKUPS`, else the user's data folder.
pub fn root() -> PathBuf {
    if let Some(root) = paths::env_override("FM_SCOUTR_BACKUPS", "FM_SCOUT_BACKUPS")
        .filter(|value| !value.is_empty())
    {
        return PathBuf::from(root);
    }
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".local/share"))
        })
        .unwrap_or_else(|| PathBuf::from(".local/share"));
    paths::data_path(&data_home, "backups")
}

/// Copy `save` into its backup folder and prune its verified, tagged copies to `keep`.
///
/// Returns the backup just written and the paths it evicted, oldest first.
pub fn backup(save: &Path, root: &Path, keep: usize) -> Result<(Backup, Vec<PathBuf>)> {
    if keep == 0 {
        return Err(Error::Backup(
            "a backup run must keep at least one copy, not zero".into(),
        ));
    }
    // Only a save can be backed up: a copy of a file that does not open would look like a
    // backup while restoring nothing.
    let container = Container::open(save)?;
    let source_bytes = container.file_size();
    let save_name = container.save_name.clone();
    // An unreadable clock is not a reason to refuse a backup; the name says so instead.
    let game_date = SaveInfo::read(&container)
        .ok()
        .and_then(|info| info.game_date);
    drop(container);
    let folder = save_folder(save, root);
    fs::create_dir_all(&folder)?;
    let stem = safe_stem(save);
    let tag = career_tag(&save_name);
    let now = SystemTime::now();
    let path = folder.join(file_name(&stem, game_date, now, &tag));
    fs::copy(save, &path)?;
    let bytes = fs::metadata(&path)?.len();
    // A copy of a save the game was writing is not a backup: it would restore as a file that
    // does not open. The copy reads back as a container or it is thrown away, and the save's
    // own size is the second half of the check.
    if let Err(error) = verify_copy(&path, source_bytes, &save_name) {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    let made = Backup {
        path: path.clone(),
        save_name: stem,
        game_date,
        bytes,
        created: now,
    };
    // The new copy counts as the newest whatever the clock says, so a clock that stepped
    // backwards can never evict the backup this run just took.
    let mut kept = folder_backups(&folder)?;
    kept.retain(|backup| {
        backup.path != path
            && backup
                .path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| split_career_tag(stem).1)
                == Some(tag.as_str())
            && Container::open(&backup.path).is_ok_and(|copy| copy.save_name == save_name)
    });
    kept.insert(0, made.clone());
    let mut evicted = Vec::new();
    while kept.len() > keep {
        let oldest = kept.pop().expect("more than keep backups remain");
        fs::remove_file(&oldest.path)?;
        evicted.push(oldest.path);
    }
    Ok((made, evicted))
}

/// Every backup below `root`, newest first.
pub fn list(root: &Path) -> Result<Vec<Backup>> {
    let mut backups = Vec::new();
    for folder in subfolders(root)? {
        backups.extend(folder_backups(&folder)?);
    }
    backups.sort_by_key(|backup| std::cmp::Reverse(backup.created));
    Ok(backups)
}

/// The backups of one save, newest first. A save never backed up has none, not an error.
pub fn list_save(save: &Path, root: &Path) -> Result<Vec<Backup>> {
    folder_backups(&save_folder(save, root))
}

/// What a restore put back, and what it kept of the save it replaced.
///
/// A restore is the one action that cannot be undone from the save itself, so the copy it takes
/// of the target is part of its result rather than a side effect a caller can forget to report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replaced {
    /// The copy taken of the save this restore replaced; `None` when the target held no save.
    pub copy: Option<Backup>,
    /// Copies the retention policy deleted to make room for it, oldest first.
    pub evicted: Vec<PathBuf>,
}

/// Put `backup` back over `target`.
///
/// Refuses a backup that does not open, a target that holds another career, and a target the
/// game has played past the backup; the last of these is what `force` overrides.
///
/// The save being replaced is copied into `root` first, so a restore can always be undone to
/// the state it overwrote. A target that is not a save is not copied, because there is nothing
/// there to lose.
pub fn restore(backup: &Path, target: &Path, root: &Path, force: bool) -> Result<Replaced> {
    // A backup that does not open is not a save, and copying it back would replace a working
    // save with nothing.
    let source = Container::open(backup)?;
    let save_name = source.save_name.clone();
    // A clock that does not read is no reason to refuse a restore: the name check still
    // holds, and the copy is exact either way.
    let backup_date = SaveInfo::read(&source).ok().and_then(|info| info.game_date);
    let bytes = fs::metadata(backup)?.len();
    let mut replaces_a_save = false;
    match Container::open(target) {
        Ok(existing) => {
            replaces_a_save = true;
            if existing.save_name != save_name {
                return Err(Error::SaveNameMismatch {
                    backup: save_name,
                    target: existing.save_name,
                });
            }
            let target_date = SaveInfo::read(&existing)
                .ok()
                .and_then(|info| info.game_date);
            if let (Some(target_date), Some(backup_date)) = (target_date, backup_date)
                && target_date > backup_date
                && !force
            {
                return Err(Error::TargetIsNewer {
                    target: target_date.to_string(),
                    backup: backup_date.to_string(),
                });
            }
        }
        Err(_) if target.exists() && !force => {
            return Err(Error::Backup(format!(
                "{} is not a save, so restoring onto it would replace something that was \
                 never a save; pass --force to do it anyway",
                target.display()
            )));
        }
        Err(_) => {}
    }
    let partial = partial_path(target)?;
    fs::copy(backup, &partial)?;
    if let Err(error) = verify_copy(&partial, bytes, &save_name) {
        // The half-made copy is never worth keeping, and the target is still untouched.
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    // The incoming save is now whole on disk and verified, so a failure below still leaves both
    // the target and the copy it came from intact.
    let mut replaced = Replaced {
        copy: None,
        evicted: Vec::new(),
    };
    if replaces_a_save {
        // The path parameter shares the function's name, so the module's own `backup` is named.
        match self::backup(target, root, DEFAULT_KEEP) {
            Ok((copy, evicted)) => {
                replaced = Replaced {
                    copy: Some(copy),
                    evicted,
                }
            }
            Err(error) => {
                let _ = fs::remove_file(&partial);
                return Err(error);
            }
        }
    }
    fs::rename(&partial, target)?;
    Ok(replaced)
}

/// The UTC stamp a backup name carries: `YYYYMMDDTHHMMSSmmmZ`, which sorts as it reads.
///
/// A stamp carries milliseconds so that two backups of one save can share a second without
/// sharing a name.
pub fn timestamp(at: SystemTime) -> String {
    // A file stamped before 1970 is written as the epoch itself, which no save can manage.
    let since = at.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let (year, month, day) = civil_from_days((since.as_secs() / SECONDS_PER_DAY) as i64);
    let seconds = since.as_secs() % SECONDS_PER_DAY;
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}{:03}Z",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60,
        since.subsec_millis(),
    )
}

/// The folder one save's backups live in, named for the save file's own stem.
fn save_folder(save: &Path, root: &Path) -> PathBuf {
    root.join(safe_stem(save))
}

/// The save file's stem, reduced to characters a file name may hold.
fn safe_stem(save: &Path) -> String {
    let stem = save
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let safe: String = stem
        .chars()
        .map(|letter| match letter {
            c if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') => c,
            _ => '_',
        })
        .collect();
    if safe.is_empty() || safe.chars().all(|letter| letter == '.') {
        return String::from("save");
    }
    safe
}

/// Two different file names for the same career carry the same tag.
fn career_tag(save_name: &str) -> String {
    let hash = Sha256::digest(save_name.as_bytes());
    let prefix = u128::from_be_bytes(
        hash[..16]
            .try_into()
            .expect("a SHA-256 digest has 32 bytes"),
    );
    format!("{prefix:032x}")
}

/// `<stem>-<game date or "no-date">-<stamp>~<career tag>.fm`.
fn file_name(stem: &str, game_date: Option<Date>, at: SystemTime, tag: &str) -> String {
    let date = match game_date {
        Some(date) => date.to_string(),
        None => String::from(NO_DATE),
    };
    let suffix = format!(
        "-{date}-{}{CAREER_SEPARATOR}{tag}.{EXTENSION}",
        timestamp(at)
    );
    let end = stem.floor_char_boundary(MAX_FILENAME_BYTES - suffix.len());
    format!("{}{suffix}", &stem[..end])
}

fn split_career_tag(stem: &str) -> (&str, Option<&str>) {
    match stem.rsplit_once(CAREER_SEPARATOR) {
        Some((base, tag))
            if tag.len() == CAREER_TAG_LEN && tag.bytes().all(|c| c.is_ascii_hexdigit()) =>
        {
            (base, Some(tag))
        }
        _ => (stem, None),
    }
}

/// The save stem, date and time a backup file name carries.
///
/// The stamp is the last `-` field and holds no `-` of its own, so the fields are read from
/// the right; the stem may hold as many `-` as its file name does.
fn parse_name(name: &str) -> Option<(String, Option<Date>, SystemTime)> {
    let stem = name.strip_suffix(&format!(".{EXTENSION}"))?;
    let (stem, _) = split_career_tag(stem);
    let (rest, stamp) = stem.rsplit_once('-')?;
    let created = parse_timestamp(stamp)?;
    if let Some(save_name) = rest.strip_suffix(&format!("-{NO_DATE}")) {
        return Some((save_name.to_owned(), None, created));
    }
    // The date holds its own `-`, so it is matched by shape from the end rather than split.
    let date_at = rest.len().checked_sub(11)?;
    let date = parse_date(rest.get(date_at + 1..)?)?;
    if rest.as_bytes()[date_at] != b'-' {
        return None;
    }
    Some((rest[..date_at].to_owned(), Some(date), created))
}

fn parse_timestamp(text: &str) -> Option<SystemTime> {
    let digits =
        |from: usize, to: usize| text.get(from..to).and_then(|part| part.parse::<u64>().ok());
    if text.len() != 19 || !text.ends_with('Z') || text.as_bytes()[8] != b'T' {
        return None;
    }
    let (year, month, day) = (digits(0, 4)?, digits(4, 6)?, digits(6, 8)?);
    let (hour, minute, second) = (digits(9, 11)?, digits(11, 13)?, digits(13, 15)?);
    let millis = digits(15, 18)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    if second > 59 || millis > 999 {
        return None;
    }
    let days = days_from_civil(year as i64, month as u32, day as u32);
    let seconds = u64::try_from(days).ok()? * SECONDS_PER_DAY;
    Some(
        UNIX_EPOCH
            + Duration::from_secs(seconds + hour * 3600 + minute * 60 + second)
            + Duration::from_millis(millis),
    )
}

fn parse_date(text: &str) -> Option<Date> {
    let mut fields = text.split('-');
    let date = Date {
        year: fields.next()?.parse().ok()?,
        month: fields.next()?.parse().ok()?,
        day: fields.next()?.parse().ok()?,
    };
    // A date field is only a date if it is written the way the save writes one.
    let malformed =
        !(1..=12).contains(&date.month) || !(1..=31).contains(&date.day) || fields.next().is_some();
    if malformed || date.to_string() != text {
        return None;
    }
    Some(date)
}

/// The days from 1970-01-01 to a proleptic Gregorian date, and back again: Howard Hinnant's
/// civil calendar algorithms, so a stamp needs no date dependency.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_from_march = (month as i64 + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_from_march + 2) / 5 + 1) as u32;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    } as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

/// The copy a restore writes before it swaps in, beside the target so the swap is a rename.
fn partial_path(target: &Path) -> Result<PathBuf> {
    let name = target.file_name().ok_or_else(|| {
        Error::Backup(format!(
            "{} names no file to restore into",
            target.display()
        ))
    })?;
    let mut partial = name.to_owned();
    partial.push(RESTORING_SUFFIX);
    Ok(target.with_file_name(partial))
}

/// A copy is only a restore if it is the whole file and names the same career.
fn verify_copy(copy: &Path, bytes: u64, save_name: &str) -> Result<()> {
    let written = fs::metadata(copy)?.len();
    if written != bytes {
        return Err(Error::Backup(format!(
            "the copy at {} holds {written} bytes, not {bytes}",
            copy.display()
        )));
    }
    let container = Container::open(copy).map_err(|error| {
        Error::Backup(format!(
            "the copy at {} does not open: {error}",
            copy.display()
        ))
    })?;
    if container.save_name != save_name {
        return Err(Error::Backup(format!(
            "the copy at {} holds {:?}, not {save_name:?}",
            copy.display(),
            container.save_name
        )));
    }
    Ok(())
}

/// Every backup file in one save's folder, newest first.
fn folder_backups(folder: &Path) -> Result<Vec<Backup>> {
    let mut backups = Vec::new();
    for path in files(folder)? {
        let Some((save_name, game_date, created)) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(parse_name)
        else {
            continue;
        };
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        backups.push(Backup {
            path,
            save_name,
            game_date,
            bytes: meta.len(),
            created,
        });
    }
    backups.sort_by_key(|backup| std::cmp::Reverse(backup.created));
    Ok(backups)
}

fn subfolders(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut folders: Vec<PathBuf> = read_dir(folder)?
        .unwrap_or_default()
        .into_iter()
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    Ok(folders)
}

fn files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = read_dir(folder)?
        .unwrap_or_default()
        .into_iter()
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    Ok(files)
}

/// A folder's entries, or nothing at all when the folder was never made.
fn read_dir(folder: &Path) -> Result<Option<Vec<PathBuf>>> {
    match fs::read_dir(folder) {
        Ok(entries) => Ok(Some(
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .collect(),
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests;
