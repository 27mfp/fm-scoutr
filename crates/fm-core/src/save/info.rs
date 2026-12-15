//! Save identity: the game, build, database version and in-game clock.
//!
//! Two sections carry it. `save_game_summary` holds the build string, which is found by
//! matching a whole length-prefixed string, and `game_info` holds the database version, the
//! stored build word and the game date. Both layouts differ per edition, so they are data.

use crate::container::{Container, Error, Result};

/// Which build word the save carries, since the layout differs by edition.
const SECTION_MAGIC_PREFIX: &[u8] = b"\x03\x01";
const SECTION_HEAD_BYTES: usize = 8;
const SCHEMA_OFFSET: usize = 6;

const MAX_METADATA_SECTION_BYTES: u64 = 1024 * 1024;
const MAX_VERSION_BYTES: u32 = 32;
const LENGTH_PREFIX_BYTES: usize = 4;

const DAY_OF_YEAR_MASK: u16 = 0x1FF;
const TIME_SLOT_SHIFT: u16 = 9;
const EARLIEST_GAME_YEAR: u16 = 1901;
const LATEST_GAME_YEAR: u16 = 2200;

/// Offsets inside `game_info`. Offsets named `*_after_db_version` count from the end of the
/// length-prefixed database version string, whose length varies. The filename list sits
/// before the clock, so its bytes shift the later offsets.
#[derive(Debug, Clone, Copy)]
pub struct GameInfoLayout {
    db_version_length_offset: u64,
    max_db_version_bytes: u32,
    build_number_offset_after_db_version: u64,
    game_date_offset_after_db_version: u64,
    late_build_number_window_after_db_version: (u64, u64),
    filename_count_offset_after_db_version: Option<u64>,
    max_filenames: u32,
    max_filename_bytes: u32,
}

pub const FM27_GAME_INFO: GameInfoLayout = GameInfoLayout {
    db_version_length_offset: 8,
    max_db_version_bytes: 64,
    build_number_offset_after_db_version: 38,
    game_date_offset_after_db_version: 174,
    late_build_number_window_after_db_version: (382, 446),
    filename_count_offset_after_db_version: Some(167),
    max_filenames: 256,
    max_filename_bytes: 4096,
};

pub const FM26_GAME_INFO: GameInfoLayout = GameInfoLayout {
    db_version_length_offset: 8,
    max_db_version_bytes: 64,
    build_number_offset_after_db_version: 38,
    game_date_offset_after_db_version: 172,
    late_build_number_window_after_db_version: (176, 240),
    filename_count_offset_after_db_version: Some(165),
    max_filenames: 256,
    max_filename_bytes: 4096,
};

impl GameInfoLayout {
    fn for_major(major: u16) -> Option<Self> {
        match major {
            26 => Some(FM26_GAME_INFO),
            27 => Some(FM27_GAME_INFO),
            _ => None,
        }
    }
}

/// The builds whose layouts this reader carries, per edition.
///
/// An FM27 build shares the 27.0.0 registrations unless a measurement says otherwise: 27.1.1's
/// club table moved five bytes inside its finance block, and that one table is registered
/// again. 27.2.0 and 27.2.1 have measured reader overrides but stay in compatibility mode;
/// this full-build list also controls permission to edit saves.
pub const FM27_REGISTERED_BUILDS: &[&str] = &["27.0.0+2486695", "27.1.1+2511875"];
pub const FM26_REGISTERED_BUILDS: &[&str] = &["26.3.2+2329565"];

/// The build an unregistered save borrows its layouts from, for the reader's own report.
pub const FM27_REGISTERED_BUILD: &str = FM27_REGISTERED_BUILDS[0];
pub const FM26_REGISTERED_BUILD: &str = FM26_REGISTERED_BUILDS[0];

/// A game version as the save writes it: `27.0.0+2493426`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameVersion {
    pub major: u16,
    pub build: String,
    pub build_number: u32,
}

impl GameVersion {
    pub fn game(&self) -> String {
        format!("FM{}", self.major)
    }
}

/// A calendar date, as the save stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

fn is_leap(year: u16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: u16, month: u8) -> u16 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// A 4-byte game date: the day of the year packed with the intra-day time slot, then the year.
pub fn decode_date(buf: &[u8], at: u64) -> Option<Date> {
    let at = usize::try_from(at).ok()?;
    let packed = u16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?);
    let year = u16::from_le_bytes(buf.get(at + 2..at + 4)?.try_into().ok()?);
    let day_of_year = packed & DAY_OF_YEAR_MASK;
    if !(EARLIEST_GAME_YEAR..=LATEST_GAME_YEAR).contains(&year) {
        return None;
    }
    let days_in_year = if is_leap(year) { 366 } else { 365 };
    if day_of_year == 0 || day_of_year > days_in_year {
        return None;
    }
    let mut month = 1u8;
    let mut day = day_of_year;
    while month < 12 && day > days_in_month(year, month) {
        day -= days_in_month(year, month);
        month += 1;
    }
    Some(Date {
        year,
        month,
        day: day as u8,
    })
}

/// The intra-day slot, stored in the high bits of the same word as the day of the year.
pub fn decode_time_slot(buf: &[u8], at: u64) -> Option<u16> {
    let at = usize::try_from(at).ok()?;
    let packed = u16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?);
    Some(packed >> TIME_SLOT_SHIFT)
}

/// Encode a calendar date into the game's 4-byte format, preserving `time_slot` in the high bits.
pub fn encode_date(date: Date, time_slot: u16) -> Option<[u8; 4]> {
    if !(EARLIEST_GAME_YEAR..=LATEST_GAME_YEAR).contains(&date.year)
        || !(1..=12).contains(&date.month)
    {
        return None;
    }
    let max_day = days_in_month(date.year, date.month);
    if date.day == 0 || u16::from(date.day) > max_day {
        return None;
    }
    let mut day_of_year = u16::from(date.day);
    for month in 1..date.month {
        day_of_year += days_in_month(date.year, month);
    }
    let packed = (time_slot << TIME_SLOT_SHIFT) | (day_of_year & DAY_OF_YEAR_MASK);
    let low = packed.to_le_bytes();
    let year = date.year.to_le_bytes();
    Some([low[0], low[1], year[0], year[1]])
}

/// Pack a [`Date`] into a `YYYYMMDD` integer (e.g. `2026-12-31` -> `20261231`).
pub fn pack_yyyymmdd(date: Date) -> u32 {
    u32::from(date.year) * 10_000 + u32::from(date.month) * 100 + u32::from(date.day)
}

/// Unpack a `YYYYMMDD` integer into a validated [`Date`].
pub fn unpack_yyyymmdd(value: u32) -> Option<Date> {
    let year = u16::try_from(value / 10_000).ok()?;
    let month = ((value / 100) % 100) as u8;
    let day = (value % 100) as u8;
    if !(EARLIEST_GAME_YEAR..=LATEST_GAME_YEAR).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let max_day = days_in_month(year, month);
    if day == 0 || u16::from(day) > max_day {
        return None;
    }
    Some(Date { year, month, day })
}

fn u16_at(buf: &[u8], at: u64) -> Option<u16> {
    let at = usize::try_from(at).ok()?;
    buf.get(at..at + 2)
        .map(|b| u16::from_le_bytes(b.try_into().expect("2 bytes")))
}

fn u32_at(buf: &[u8], at: u64) -> Option<u32> {
    let at = usize::try_from(at).ok()?;
    buf.get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
}

/// A u32 length and that many UTF-8 bytes, with the offset just past the text.
pub(crate) fn length_prefixed(buf: &[u8], at: u64, max: u32) -> Result<(&str, u64)> {
    let at_usize = usize::try_from(at)
        .map_err(|_| Error::Corrupt(format!("string offset {at} is out of range")))?;
    let length = u32_at(buf, at)
        .ok_or_else(|| Error::Corrupt(format!("string length at {at} runs past the section")))?;
    if length > max {
        return Err(Error::Corrupt(format!(
            "string at {at} claims {length} bytes, more than the {max} allowed"
        )));
    }
    let start = at_usize + LENGTH_PREFIX_BYTES;
    let end = start
        .checked_add(length as usize)
        .ok_or_else(|| Error::Corrupt(format!("string at {at} overflows")))?;
    let bytes = buf
        .get(start..end)
        .ok_or_else(|| Error::Corrupt(format!("string at {at} runs past the section")))?;
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Corrupt(format!("string at {at} is not valid UTF-8")))?;
    Ok((text, end as u64))
}

/// The schema number a section declares in its 8-byte header.
pub fn section_schema(head: &[u8], extension: &str) -> Result<u16> {
    let mut expected = Vec::with_capacity(2 + extension.len());
    expected.extend_from_slice(SECTION_MAGIC_PREFIX);
    expected.extend(extension.bytes().rev());
    if head.len() < SECTION_HEAD_BYTES || head[..expected.len()] != expected {
        return Err(Error::Corrupt(
            "section does not start with a section signature".into(),
        ));
    }
    u16_at(head, SCHEMA_OFFSET as u64)
        .ok_or_else(|| Error::Corrupt("section header is truncated".into()))
}

/// The first length-prefixed string that holds a whole `major.minor.patch+build` version.
///
/// The candidate must be preceded by its own length prefix whose span the version fills
/// exactly, which is what distinguishes the build string from any other digit run.
fn find_game_version(summary: &[u8]) -> Result<GameVersion> {
    for start in LENGTH_PREFIX_BYTES..summary.len() {
        if is_digit_or_dot(summary[start - 1]) || !summary[start].is_ascii_digit() {
            continue;
        }
        let Some(version) = parse_version_string(summary, start) else {
            continue;
        };
        let length_at = start - LENGTH_PREFIX_BYTES;
        let Some(declared) = u32_at(summary, length_at as u64) else {
            continue;
        };
        let end = start as u64 + version.0.len() as u64;
        if declared == 0 || declared > MAX_VERSION_BYTES || declared as usize != version.0.len() {
            continue;
        }
        if end > summary.len() as u64 || version.0.starts_with('0') {
            continue;
        }
        return Ok(version.1);
    }
    Err(Error::Corrupt(
        "no game version found; this is not a Football Manager 26 or 27 save".into(),
    ))
}

fn is_digit_or_dot(byte: u8) -> bool {
    byte.is_ascii_digit() || byte == b'.'
}

/// Match `major.minor.patch+build` starting exactly at `start`, requiring the whole string.
fn parse_version_string(buf: &[u8], start: usize) -> Option<(&str, GameVersion)> {
    let mut at = start;
    let mut parts = [0u32; 4];
    for part in 0..4 {
        let digits_start = at;
        while at < buf.len() && buf[at].is_ascii_digit() {
            at += 1;
        }
        let count = at - digits_start;
        let max_digits = if part == 2 {
            4
        } else if part == 3 {
            10
        } else {
            3
        };
        if count == 0 || count > max_digits {
            return None;
        }
        parts[part] = std::str::from_utf8(&buf[digits_start..at])
            .ok()?
            .parse()
            .ok()?;
        if part < 3 {
            let separator = if part == 2 { b'+' } else { b'.' };
            if buf.get(at) != Some(&separator) {
                return None;
            }
            at += 1;
        }
    }
    // The version must end the string, not continue into another digit or separator.
    if let Some(next) = buf.get(at)
        && (is_digit_or_dot(*next) || *next == b'+')
    {
        return None;
    }
    let text = std::str::from_utf8(&buf[start..at]).ok()?;
    Some((
        text,
        GameVersion {
            major: u16::try_from(parts[0]).ok()?,
            build: text.to_owned(),
            build_number: parts[3],
        },
    ))
}

/// The structured clock in `save_game_summary`, which is the clock the game displays.
///
/// `game_info` keeps its own clock and can hold the previous simulation day, so the summary
/// wins whenever it is readable. Its shape is the same for FM26 and FM27.
const SUMMARY_CLOCK: SummaryClockLayout = SummaryClockLayout {
    structured_strings_offset: 8,
    max_setup_string_bytes: 65_536,
    max_version_bytes: 32,
    max_divisions: 4096,
    max_summary_name_bytes: 1024,
    manager_header_bytes: 8,
    club_uid_bytes: 4,
};

struct SummaryClockLayout {
    structured_strings_offset: u64,
    max_setup_string_bytes: u32,
    max_version_bytes: u32,
    max_divisions: u32,
    max_summary_name_bytes: u32,
    manager_header_bytes: u64,
    club_uid_bytes: u64,
}

impl SummaryClockLayout {
    /// The summary's own clock: a setup string, the build string, counted division names, an
    /// eight-byte manager header, manager and club names, a club uid, then the date.
    fn read(&self, summary: &[u8], version: &GameVersion) -> Option<(Date, u16)> {
        let (_, mut at) = length_prefixed(
            summary,
            self.structured_strings_offset,
            self.max_setup_string_bytes,
        )
        .ok()?;
        let (stored, next) = length_prefixed(summary, at, self.max_version_bytes).ok()?;
        if stored != version.build {
            return None;
        }
        at = next;
        let divisions = u32_at(summary, at)?;
        if divisions > self.max_divisions {
            return None;
        }
        at += LENGTH_PREFIX_BYTES as u64;
        for _ in 0..divisions {
            let (_, next) = length_prefixed(summary, at, self.max_summary_name_bytes).ok()?;
            at = next;
        }
        let (_, next) = length_prefixed(
            summary,
            at + self.manager_header_bytes,
            self.max_summary_name_bytes,
        )
        .ok()?;
        let (_, next) = length_prefixed(summary, next, self.max_summary_name_bytes).ok()?;
        let clock_at = next + self.club_uid_bytes;
        let date = decode_date(summary, clock_at)?;
        Some((date, decode_time_slot(summary, clock_at)?))
    }
}

fn decode_game_info(
    game_info: &[u8],
    layout: &GameInfoLayout,
    version: &GameVersion,
) -> Result<GameInfoFacts> {
    let (db_version, version_end) = length_prefixed(
        game_info,
        layout.db_version_length_offset,
        layout.max_db_version_bytes,
    )?;
    let variable_bytes = filename_bytes(game_info, layout, version_end, version)?;
    let stored_build = u32_at(
        game_info,
        version_end + layout.build_number_offset_after_db_version,
    )
    .ok_or_else(|| Error::Corrupt("game_info is too short for its build word".into()))?;
    let mut mismatches = Vec::new();
    if stored_build != version.build_number {
        mismatches.push("the saved-by build word holds another value");
    }
    let (window_start, window_end) = layout.late_build_number_window_after_db_version;
    let search_start = version_end + variable_bytes + window_start;
    let search_end = (version_end + variable_bytes + window_end).min(game_info.len() as u64);
    let marker = version.build_number.to_le_bytes();
    let late_found = find_marker(game_info, &marker, search_start, search_end).is_some();
    if !late_found {
        mismatches.push("no late build word sits inside its window");
    }
    if !mismatches.is_empty() {
        return Err(Error::Corrupt(format!(
            "game_info does not match build {} ({}), so the save layout differs from this reader",
            version.build,
            mismatches.join(" and ")
        )));
    }
    let date_at = version_end + variable_bytes + layout.game_date_offset_after_db_version;
    Ok(GameInfoFacts {
        db_version: db_version.to_owned(),
        game_date: decode_date(game_info, date_at),
        time_slot: decode_time_slot(game_info, date_at).unwrap_or(0),
    })
}

/// Walk the bounded filename list before the clock without interpreting its strings.
fn filename_bytes(
    game_info: &[u8],
    layout: &GameInfoLayout,
    version_end: u64,
    version: &GameVersion,
) -> Result<u64> {
    let Some(count_offset) = layout.filename_count_offset_after_db_version else {
        return Ok(0);
    };
    let count_at = version_end + count_offset;
    let count = u32_at(game_info, count_at)
        .ok_or_else(|| Error::Corrupt("game_info is too short for its filename count".into()))?;
    if count > layout.max_filenames {
        return Err(Error::Corrupt(format!(
            "game_info does not match build {} (its filename list claims {count} entries, more \
             than the {} allowed)",
            version.build, layout.max_filenames
        )));
    }
    let strings_start = count_at + LENGTH_PREFIX_BYTES as u64;
    let mut cursor = strings_start;
    for _ in 0..count {
        let (_, next) = length_prefixed(game_info, cursor, layout.max_filename_bytes)?;
        cursor = next;
    }
    Ok(cursor - strings_start)
}

fn find_marker(buf: &[u8], marker: &[u8], start: u64, end: u64) -> Option<u64> {
    let start = usize::try_from(start).ok()?;
    let end = usize::try_from(end).ok().filter(|e| *e <= buf.len())?;
    if start > end || end - start < marker.len() {
        return None;
    }
    buf[start..end]
        .windows(marker.len())
        .position(|window| window == marker)
        .map(|offset| (start + offset) as u64)
}

#[derive(Debug, Clone)]
pub struct GameInfoFacts {
    pub db_version: String,
    pub game_date: Option<Date>,
    pub time_slot: u16,
}

/// Everything the save knows about itself before any record is decoded.
#[derive(Debug, Clone)]
pub struct SaveInfo {
    pub game: String,
    pub build: String,
    pub build_number: u32,
    /// Whether this reader carries the build's own layouts, or borrows another build's.
    pub known_build: bool,
    pub db_version: String,
    pub game_date: Option<Date>,
    pub time_slot: u16,
    pub section_schemas: Vec<(String, u16)>,
}

/// Synthetic metadata for the exact read-only registrations. No real save data.
#[cfg(test)]
pub(crate) fn fixture_2721() -> SaveInfo {
    SaveInfo {
        game: "FM27".into(),
        build: "27.2.1+2536568".into(),
        build_number: 2536568,
        known_build: false,
        db_version: "27.0.0+0".into(),
        game_date: None,
        time_slot: 0,
        section_schemas: vec![
            ("game_db".into(), 4000),
            ("training_man".into(), 32),
            ("humans".into(), 24),
        ],
    }
}

#[test]
fn the_2721_read_measurements_never_promote_the_whole_build() {
    let mut info = fixture_2721();
    assert!(!FM27_REGISTERED_BUILDS.contains(&info.build.as_str()));
    assert!(crate::officials::supported_layouts(&info).is_some());
    assert!(crate::squad_planner::supported_layouts(&info).is_some());
    info.section_schemas.pop();
    assert!(crate::squad_planner::supported_layouts(&info).is_none());
    info.section_schemas[0].1 += 1;
    assert!(!info.measured_272_read_game_db());
    assert!(crate::officials::supported_layouts(&info).is_none());
    for build in ["27.2.0+9999999", "27.2.2+9999999"] {
        let other = SaveInfo {
            build: build.into(),
            ..fixture_2721()
        };
        assert!(!other.measured_272_read_game_db());
        assert!(crate::officials::supported_layouts(&other).is_none());
        assert!(crate::squad_planner::supported_layouts(&other).is_none());
    }
}

#[test]
fn the_2720_read_measurements_never_promote_the_whole_build_or_the_planner() {
    let source = fixture_2721();
    let mut info = SaveInfo {
        build: "27.2.0+2531741".into(),
        build_number: 2531741,
        ..source.clone()
    };
    assert!(!FM27_REGISTERED_BUILDS.contains(&info.build.as_str()));
    assert!(info.measured_272_read("training_man", 32));
    assert!(crate::officials::supported_layouts(&info).is_some());
    assert!(crate::squad_planner::supported_layouts(&info).is_none());
    assert!(std::ptr::eq(
        crate::stadiums::stadium_layouts_for(&info).unwrap(),
        crate::stadiums::stadium_layouts_for(&source).unwrap(),
    ));
    assert!(std::ptr::eq(
        crate::finances::sponsor_chain_layout_for(&info).unwrap(),
        crate::finances::sponsor_chain_layout_for(&source).unwrap(),
    ));
    info.section_schemas[0].1 += 1;
    assert!(!info.measured_272_read_game_db());
    assert!(crate::officials::supported_layouts(&info).is_none());
    info.game = "FM26".into();
    assert!(!info.measured_272_read("training_man", 32));
}

impl SaveInfo {
    /// Exact 27.2 builds with shared reader layouts. Require matching section
    /// schemas; never turn a read measurement into write permission.
    pub(crate) fn measured_272_read(&self, section: &str, schema: u16) -> bool {
        self.game == "FM27"
            && matches!(self.build.as_str(), "27.2.0+2531741" | "27.2.1+2536568")
            && self
                .section_schemas
                .iter()
                .any(|(name, version)| name == section && *version == schema)
    }

    pub(crate) fn measured_272_read_game_db(&self) -> bool {
        self.measured_272_read("game_db", 4000)
    }

    /// Read the metadata sections of an open container.
    pub fn read(container: &Container) -> Result<Self> {
        check_metadata_size(container, "save_game_summary")?;
        check_metadata_size(container, "game_info")?;
        let summary = container.section("save_game_summary")?;
        let version = find_game_version(&summary)?;
        let Some(layout) = GameInfoLayout::for_major(version.major) else {
            return Err(Error::Corrupt(format!(
                "{} is an {} save, which this reader does not carry layouts for",
                container.path().display(),
                version.game()
            )));
        };
        let game_info = container.section("game_info")?;
        let facts = decode_game_info(&game_info, &layout, &version)?;
        // The summary clock is what the game displays; game_info may hold an older day.
        let summary_clock = SUMMARY_CLOCK.read(&summary, &version);
        if summary_clock.is_none() && version.major == 27 {
            return Err(Error::Corrupt(
                "the FM27 save summary does not fit its structured clock layout".into(),
            ));
        }
        let (game_date, time_slot) = match summary_clock {
            Some((date, slot)) => (Some(date), slot),
            None => (facts.game_date, facts.time_slot),
        };
        let known_build = match version.major {
            27 => FM27_REGISTERED_BUILDS.contains(&version.build.as_str()),
            26 => FM26_REGISTERED_BUILDS.contains(&version.build.as_str()),
            _ => false,
        };
        let section_schemas = container
            .sections()
            .filter_map(|entry| {
                let head = container.section_head(&entry.name, 8).ok()?;
                Some((
                    entry.name.clone(),
                    section_schema(&head, &entry.extension).ok()?,
                ))
            })
            .collect();
        Ok(SaveInfo {
            game: version.game(),
            build: version.build,
            build_number: version.build_number,
            known_build,
            db_version: facts.db_version,
            game_date,
            time_slot,
            section_schemas,
        })
    }
}

fn check_metadata_size(container: &Container, name: &str) -> Result<()> {
    let declared = container
        .entry(name)
        .map(|entry| entry.decompressed_size)
        .ok_or_else(|| Error::Corrupt(format!("no {name:?} section")))?;
    if declared > MAX_METADATA_SECTION_BYTES {
        return Err(Error::Corrupt(format!(
            "section {name:?} declares {declared} bytes, more than the \
             {MAX_METADATA_SECTION_BYTES} allowed"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_decode_from_the_day_of_the_year() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&2028u16.to_le_bytes());
        assert_eq!(
            decode_date(&buf, 0),
            Some(Date {
                year: 2028,
                month: 1,
                day: 1
            })
        );

        // Day 60 of a leap year is 29 February; of a common year, 1 March.
        let day = |year: u16, day: u16| {
            let mut buf = Vec::new();
            buf.extend_from_slice(&day.to_le_bytes());
            buf.extend_from_slice(&year.to_le_bytes());
            decode_date(&buf, 0)
        };
        assert_eq!(
            day(2028, 60),
            Some(Date {
                year: 2028,
                month: 2,
                day: 29
            })
        );
        assert_eq!(
            day(2027, 60),
            Some(Date {
                year: 2027,
                month: 3,
                day: 1
            })
        );
        assert_eq!(
            day(2028, 366),
            Some(Date {
                year: 2028,
                month: 12,
                day: 31
            })
        );
        assert_eq!(day(2027, 366), None);
        assert_eq!(day(2028, 0), None);
        assert_eq!(day(1800, 1), None);
    }

    #[test]
    fn the_time_slot_is_the_high_bits_of_the_same_word() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&((69u16 << TIME_SLOT_SHIFT) | 1).to_le_bytes());
        assert_eq!(decode_time_slot(&buf, 0), Some(69));
    }

    #[test]
    fn versions_need_their_own_length_prefix_to_count() {
        let version = b"27.0.0+2493426";
        let mut buf = Vec::new();
        buf.extend_from_slice(&(version.len() as u32).to_le_bytes());
        buf.extend_from_slice(version);
        let found = find_game_version(&buf).unwrap();
        assert_eq!(found.major, 27);
        assert_eq!(found.build, "27.0.0+2493426");
        assert_eq!(found.build_number, 2493426);
        assert_eq!(found.game(), "FM27");

        // The same text without a matching prefix is not a version.
        assert!(find_game_version(version).is_err());
        // A leading zero on the major is refused, as the game never writes one.
        let mut padded = Vec::new();
        let text = b"027.0.0+2493426";
        padded.extend_from_slice(&(text.len() as u32).to_le_bytes());
        padded.extend_from_slice(text);
        assert!(find_game_version(&padded).is_err());
    }

    #[test]
    fn a_version_must_fill_its_whole_string() {
        let mut buf = Vec::new();
        let text = b"27.0.0+2493426x";
        buf.extend_from_slice(&(text.len() as u32).to_le_bytes());
        buf.extend_from_slice(text);
        assert!(find_game_version(&buf).is_err());
    }

    #[test]
    fn section_headers_carry_the_reversed_extension_and_schema() {
        let mut head = Vec::from(SECTION_MAGIC_PREFIX);
        head.extend(b"tad."); // the extension, reversed, dot included
        head.extend_from_slice(&4000u16.to_le_bytes());
        assert_eq!(head.len(), SECTION_HEAD_BYTES);
        assert_eq!(section_schema(&head, ".dat").unwrap(), 4000);
        assert!(section_schema(&head, ".cmt").is_err());
        assert!(section_schema(&head[..6], ".dat").is_err());
    }
}
