//! Display-only preferences. None of these settings changes the game date, the save on disk,
//! the catalog's UTC timestamps, backups, or comparisons. Only rendered text changes.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Local, NaiveDate, Utc};
use fm_core::Date;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateStyle {
    #[default]
    European,
    Iso,
    American,
    Long,
}

impl DateStyle {
    pub const ALL: [Self; 4] = [Self::European, Self::Iso, Self::American, Self::Long];

    pub fn label(self) -> &'static str {
        match self {
            Self::European => "DD/MM/YYYY",
            Self::Iso => "YYYY-MM-DD",
            Self::American => "MM/DD/YYYY",
            Self::Long => "D MMM YYYY",
        }
    }

    fn pattern(self) -> &'static str {
        match self {
            Self::European => "%d/%m/%Y",
            Self::Iso => "%Y-%m-%d",
            Self::American => "%m/%d/%Y",
            Self::Long => "%-d %b %Y",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeStyle {
    #[default]
    TwentyFour,
    Twelve,
}

impl TimeStyle {
    pub const ALL: [Self; 2] = [Self::TwentyFour, Self::Twelve];

    pub fn label(self) -> &'static str {
        match self {
            Self::TwentyFour => "24-hour",
            Self::Twelve => "12-hour (AM/PM)",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zone {
    #[default]
    Local,
    Utc,
}

impl Zone {
    pub const ALL: [Self; 2] = [Self::Local, Self::Utc];

    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "Local (device)",
            Self::Utc => "UTC",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportTime {
    #[default]
    Relative,
    Exact,
}

impl ImportTime {
    pub const ALL: [Self; 2] = [Self::Relative, Self::Exact];

    pub fn label(self) -> &'static str {
        match self {
            Self::Relative => "Relative",
            Self::Exact => "Exact date & time",
        }
    }
}

/// Defaults favor everyday use in Europe while preserving UTC internally for correctness.
/// `serde(default)` also lets older files survive newly added settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub date_style: DateStyle,
    pub time_style: TimeStyle,
    pub zone: Zone,
    pub seconds: bool,
    pub import_time: ImportTime,
}

impl Preferences {
    pub fn game_date(&self, date: Date) -> String {
        NaiveDate::from_ymd_opt(date.year as i32, date.month as u32, date.day as u32)
            .map(|date| date.format(self.date_style.pattern()).to_string())
            .unwrap_or_else(|| date.to_string())
    }

    /// Game dates in the SQLite catalog arrive as ISO strings, not `fm_core::Date`.
    /// Only known, complete calendar dates are reformatted; unknown raw values stay intact.
    pub fn game_date_text(&self, raw: &str) -> String {
        NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map(|date| date.format(self.date_style.pattern()).to_string())
            .unwrap_or_else(|_| raw.to_owned())
    }

    pub fn optional_timestamp(&self, at: Option<SystemTime>) -> String {
        at.map(|time| self.timestamp(time))
            .unwrap_or_else(|| "unknown".into())
    }

    /// File timestamps are instants and must be converted using the selected zone; FM's
    /// in-game date is a calendar date and must never be shifted by a timezone offset.
    pub fn timestamp(&self, at: SystemTime) -> String {
        let utc = DateTime::<Utc>::from(at);
        match self.zone {
            Zone::Local => self.format_timestamp(utc.with_timezone(&Local)),
            Zone::Utc => self.format_timestamp(utc),
        }
    }

    fn format_timestamp<Tz: chrono::TimeZone>(&self, at: DateTime<Tz>) -> String
    where
        Tz::Offset: std::fmt::Display,
    {
        let clock = match (self.time_style, self.seconds) {
            (TimeStyle::TwentyFour, false) => "%H:%M",
            (TimeStyle::TwentyFour, true) => "%H:%M:%S",
            (TimeStyle::Twelve, false) => "%I:%M %p",
            (TimeStyle::Twelve, true) => "%I:%M:%S %p",
        };
        format!(
            "{} {}",
            at.format(self.date_style.pattern()),
            at.format(clock)
        )
    }

    pub fn preview(&self) -> String {
        // A fixed example is stable, so changing settings immediately shows what changes.
        let example = DateTime::<Utc>::from_timestamp(1_796_210_400, 0)
            .expect("the preview timestamp is valid");
        self.timestamp(SystemTime::from(example))
    }
}

#[cfg_attr(test, allow(dead_code))]
pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    fm_core::paths::config_path(&base, "display.json")
}

pub fn load_from(path: &Path) -> Preferences {
    std::fs::read(path)
        .ok()
        .and_then(|contents| serde_json::from_slice(&contents).ok())
        .unwrap_or_default()
}

pub fn save_to(path: &Path, preferences: &Preferences) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let serialized = serde_json::to_vec_pretty(preferences)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serialized)?;
    std::fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn utc() -> Preferences {
        Preferences {
            date_style: DateStyle::Iso,
            zone: Zone::Utc,
            ..Preferences::default()
        }
    }

    #[test]
    fn all_date_formats_apply_to_game_dates_without_timezone_conversion() {
        let date = Date {
            year: 2028,
            month: 7,
            day: 25,
        };
        let mut prefs = utc();
        let values = ["25/07/2028", "2028-07-25", "07/25/2028", "25 Jul 2028"];
        for (style, expected) in DateStyle::ALL.into_iter().zip(values) {
            prefs.date_style = style;
            assert_eq!(prefs.game_date(date), expected);
            assert_eq!(prefs.game_date_text("2028-07-25"), expected);
        }
        assert_eq!(prefs.game_date_text("unreadable"), "unreadable");
        assert_eq!(prefs.game_date_text("2028-02-30"), "2028-02-30");
    }

    #[test]
    fn time_style_seconds_and_utc_are_correct_at_midnight() {
        let time = UNIX_EPOCH + Duration::from_secs(3_661);
        let mut prefs = utc();
        assert_eq!(prefs.timestamp(time), "1970-01-01 01:01");
        prefs.seconds = true;
        assert_eq!(prefs.timestamp(time), "1970-01-01 01:01:01");
        prefs.time_style = TimeStyle::Twelve;
        assert_eq!(prefs.timestamp(time), "1970-01-01 01:01:01 AM");
        let afternoon = UNIX_EPOCH + Duration::from_secs(13 * 3_600 + 5 * 60);
        assert_eq!(prefs.timestamp(afternoon), "1970-01-01 01:05:00 PM");
        prefs.seconds = false;
        assert_eq!(prefs.timestamp(afternoon), "1970-01-01 01:05 PM");
    }

    #[test]
    fn preference_file_roundtrips_and_older_versions_get_defaults() {
        let folder = std::env::temp_dir().join(format!("scoutr-display-{}", std::process::id()));
        let path = folder.join("prefs.json");
        let prefs = Preferences {
            date_style: DateStyle::American,
            time_style: TimeStyle::Twelve,
            zone: Zone::Utc,
            seconds: true,
            import_time: ImportTime::Exact,
        };
        save_to(&path, &prefs).unwrap();
        assert_eq!(load_from(&path), prefs);
        std::fs::write(&path, br#"{"date_style":"iso"}"#).unwrap();
        assert_eq!(load_from(&path).date_style, DateStyle::Iso);
        assert_eq!(load_from(&path).zone, Zone::Local);
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(load_from(&path), Preferences::default());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
