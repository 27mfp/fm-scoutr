//! Display-only preferences. None of these settings changes the game date, the save on disk,
//! the catalog's UTC timestamps, backups, or comparisons. Only rendered text changes.
//!
//! Money is stored in raw save units and is never rewritten. [`Preferences::money`] converts it
//! for display only: an empty `currency_code` keeps those raw units and labels them (`12,345 raw`),
//! while a configured code multiplies by `money_scale` and rounds to whole units. A one-character
//! code is treated as a symbol and prefixed (`€1,234`); a longer code is suffixed (`1,234 EUR`).
//! [`Preferences::wage`] shows the stored figure with no period until one is chosen; a chosen
//! period reads the stored figure as weekly, converts it and appends `/wk`, `/mo` or `/yr`. Negative amounts are shown as `unavailable` rather than guessed at. CSV exports,
//! backups, catalog timestamps and game dates keep their raw or UTC values unchanged.
//!
//! [`ThemeChoice`] intentionally has no `gpui_component::ThemeMode` mapping in this module:
//! `System` must follow the operating system appearance, which `ThemeMode` cannot express, so the
//! window layer resolves it when it applies the theme.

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WagePeriod {
    /// The figure the save stores, with no period named and nothing converted: the default,
    /// because a reader who has not chosen a period has not said what the raw figure is.
    #[default]
    AsStored,
    Weekly,
    Monthly,
    Yearly,
}

// The settings integration consumes these labels and formatters; until it lands, the binary has
// no caller outside the tests.
#[allow(dead_code)]
impl WagePeriod {
    pub const ALL: [Self; 4] = [Self::AsStored, Self::Weekly, Self::Monthly, Self::Yearly];

    pub fn label(self) -> &'static str {
        match self {
            Self::AsStored => "As stored",
            Self::Weekly => "Weekly",
            Self::Monthly => "Monthly",
            Self::Yearly => "Yearly",
        }
    }

    /// Suffix used after a formatted wage, e.g. `€1,234/wk`.
    pub fn suffix(self) -> &'static str {
        match self {
            Self::AsStored => "",
            Self::Weekly => "/wk",
            Self::Monthly => "/mo",
            Self::Yearly => "/yr",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

#[allow(dead_code)]
impl ThemeChoice {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Match system",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// Raw save units per displayed unit; `1.0` means the save's own numbers.
pub const DEFAULT_MONEY_SCALE: f64 = 1.0;
pub const DEFAULT_UI_SCALE: f64 = 1.0;
pub const MIN_UI_SCALE: f64 = 0.75;
pub const MAX_UI_SCALE: f64 = 2.0;

/// Available optional column keys for the Players table.
#[allow(dead_code)]
pub const OPTIONAL_PLAYER_COLUMNS: &[&str] = &[
    "nationality",
    "wage",
    "value",
    "est_value",
    "contract_end",
    "best_role",
];

/// Default optional columns shown in the Players table alongside the fixed core columns.
pub fn default_player_columns() -> Vec<String> {
    vec![
        String::from("nationality"),
        String::from("value"),
        String::from("wage"),
    ]
}

#[allow(dead_code)]
const UNAVAILABLE: &str = "unavailable";

/// Defaults favor everyday use in Europe while preserving UTC internally for correctness.
/// `serde(default)` also lets older files survive newly added settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub date_style: DateStyle,
    pub time_style: TimeStyle,
    pub zone: Zone,
    pub seconds: bool,
    pub import_time: ImportTime,
    /// Opt-in: import a save automatically when the game writes it. Off unless chosen.
    pub auto_import: bool,
    /// Empty keeps raw save units; otherwise a single character is a symbol (`€1,234`) and a
    /// longer code is a suffix (`1,234 EUR`).
    pub currency_code: String,
    /// Displayed units per raw save unit. Non-finite or non-positive values fall back to `1.0`.
    pub money_scale: f64,
    pub wage_period: WagePeriod,
    pub theme: ThemeChoice,
    /// UI zoom factor, clamped to [`MIN_UI_SCALE`]..=[`MAX_UI_SCALE`] when loaded.
    pub ui_scale: f64,
    /// Optional host:port override for the live game bridge; blank uses `FM_BRIDGE_ADDR` or
    /// `127.0.0.1:27127`.
    pub bridge_addr: String,
    /// When true, full-truth save actions in Manage follow FM's fog of war (no hidden CA/PA).
    pub fog_of_war: bool,
    /// Display language for UI chrome (English or Portuguese).
    pub language: crate::i18n::Language,
    /// When true, Manage and Home periodically poll `game_state` every 5 seconds.
    pub auto_poll_live: bool,
    /// Optional extra columns shown in the Players table.
    #[serde(default = "default_player_columns")]
    pub player_columns: Vec<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            date_style: DateStyle::default(),
            time_style: TimeStyle::default(),
            zone: Zone::default(),
            seconds: false,
            import_time: ImportTime::default(),
            auto_import: false,
            currency_code: String::new(),
            money_scale: DEFAULT_MONEY_SCALE,
            wage_period: WagePeriod::default(),
            theme: ThemeChoice::default(),
            ui_scale: DEFAULT_UI_SCALE,
            bridge_addr: String::new(),
            fog_of_war: false,
            language: crate::i18n::Language::default(),
            auto_poll_live: false,
            player_columns: default_player_columns(),
        }
    }
}

impl Preferences {
    /// Replace values that cannot be rendered with their safe defaults. File loading applies
    /// this, so a hand-edited `display.json` can never produce a zero scale or an unreadable zoom.
    pub fn sanitized(mut self) -> Self {
        if !self.money_scale.is_finite() || self.money_scale <= 0.0 {
            self.money_scale = DEFAULT_MONEY_SCALE;
        }
        self.ui_scale = if self.ui_scale.is_finite() {
            self.ui_scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE)
        } else {
            DEFAULT_UI_SCALE
        };
        self
    }

    /// Format raw save units for display. This never changes the stored value.
    #[allow(dead_code)]
    pub fn money(&self, raw: i64) -> String {
        if raw < 0 {
            return UNAVAILABLE.to_owned();
        }
        let code = self.currency_code.trim();
        if code.is_empty() || !self.money_scale.is_finite() || self.money_scale <= 0.0 {
            return format!("{} raw", group_thousands(raw));
        }
        let scaled = (raw as f64 * self.money_scale).round();
        if !scaled.is_finite() || scaled < 0.0 {
            return format!("{} raw", group_thousands(raw));
        }
        let units = group_thousands(scaled as i64);
        if code.chars().count() == 1 {
            format!("{code}{units}")
        } else {
            format!("{units} {code}")
        }
    }

    /// Format a signed raw save amount for display, preserving negative amounts (e.g. a club's
    /// debt or net transfer spend) instead of rendering `"unavailable"`.
    #[allow(dead_code)]
    pub fn signed_money(&self, raw: i64) -> String {
        if raw >= 0 {
            return self.money(raw);
        }
        let Some(abs) = raw.checked_neg() else {
            return UNAVAILABLE.to_owned();
        };
        let positive = self.money(abs);
        if positive == UNAVAILABLE || positive == self.money(0) {
            positive
        } else {
            format!("-{positive}")
        }
    }

    /// Format a weekly raw amount as the preferred wage period. This is display-only; the raw
    /// weekly figure in the save and catalog is never converted.
    #[allow(dead_code)]
    pub fn wage(&self, weekly_raw: i64) -> String {
        if weekly_raw < 0 {
            return UNAVAILABLE.to_owned();
        }
        let raw = match self.wage_period {
            WagePeriod::AsStored | WagePeriod::Weekly => weekly_raw,
            WagePeriod::Monthly => (weekly_raw as f64 * 52.0 / 12.0).round() as i64,
            WagePeriod::Yearly => weekly_raw.saturating_mul(52),
        };
        format!("{}{}", self.money(raw), self.wage_period.suffix())
    }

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
        // A fixed example is stable, so changing settings immediately shows what changes. It is
        // in the past, as every file time is, and its day is past the 12th so the European and
        // American orders differ visibly: 17 August 2024, 14:05 UTC.
        let example = DateTime::<Utc>::from_timestamp(PREVIEW_TIMESTAMP, 0)
            .expect("the preview timestamp is valid");
        self.timestamp(SystemTime::from(example))
    }
}

/// The instant the date and time preview formats: 17 August 2024, 14:05 UTC.
const PREVIEW_TIMESTAMP: i64 = 1_723_903_500;

/// A whole number with its thousands separated by commas: `34,246`.
pub(crate) fn group_thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if value < 0 {
        grouped.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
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
        .and_then(|contents| serde_json::from_slice::<Preferences>(&contents).ok())
        .unwrap_or_default()
        .sanitized()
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
        let (folder, path) = temp_file("roundtrip");
        let prefs = Preferences {
            date_style: DateStyle::American,
            time_style: TimeStyle::Twelve,
            zone: Zone::Utc,
            seconds: true,
            import_time: ImportTime::Exact,
            auto_import: true,
            currency_code: String::from("€"),
            money_scale: 0.5,
            wage_period: WagePeriod::Monthly,
            theme: ThemeChoice::Dark,
            ui_scale: 1.25,
            bridge_addr: String::from("127.0.0.1:27128"),
            fog_of_war: true,
            language: crate::i18n::Language::Portuguese,
            auto_poll_live: true,
            player_columns: vec![
                String::from("nationality"),
                String::from("est_value"),
                String::from("best_role"),
            ],
        };
        save_to(&path, &prefs).unwrap();
        assert_eq!(load_from(&path), prefs);
        std::fs::write(&path, br#"{"date_style":"iso"}"#).unwrap();
        let older = load_from(&path);
        assert_eq!(older.date_style, DateStyle::Iso);
        assert_eq!(older.zone, Zone::Local);
        assert!(!older.auto_import);
        assert_eq!(older.currency_code, "");
        assert_eq!(older.money_scale, DEFAULT_MONEY_SCALE);
        assert_eq!(older.wage_period, WagePeriod::AsStored);
        assert_eq!(older.theme, ThemeChoice::System);
        assert_eq!(older.ui_scale, DEFAULT_UI_SCALE);
        assert_eq!(older.bridge_addr, "");
        assert!(!older.fog_of_war);
        assert_eq!(older.language, crate::i18n::Language::English);
        assert!(!older.auto_poll_live);
        assert_eq!(older.player_columns, default_player_columns());
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(load_from(&path), Preferences::default());
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn temp_file(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let folder =
            std::env::temp_dir().join(format!("scoutr-display-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("temporary preferences folder");
        (folder.clone(), folder.join("prefs.json"))
    }

    #[test]
    fn display_defaults_keep_raw_units_and_follow_the_system_theme() {
        let prefs = Preferences::default();
        assert!(!prefs.auto_import);
        assert_eq!(prefs.currency_code, "");
        assert_eq!(prefs.money_scale, 1.0);
        assert_eq!(prefs.wage_period, WagePeriod::AsStored);
        assert_eq!(prefs.theme, ThemeChoice::System);
        assert_eq!(prefs.ui_scale, 1.0);
        assert_eq!(
            WagePeriod::ALL.map(WagePeriod::label),
            ["As stored", "Weekly", "Monthly", "Yearly"]
        );
        // No period is assumed until one is chosen.
        assert_eq!(prefs.wage(95_000), "95,000 raw");
        assert_eq!(
            ThemeChoice::ALL.map(ThemeChoice::label),
            ["Match system", "Light", "Dark"]
        );
    }

    #[test]
    fn money_applies_scale_and_rounds_to_whole_units() {
        let mut prefs = Preferences {
            currency_code: String::from("€"),
            money_scale: 0.5,
            ..Preferences::default()
        };
        // 2,469 raw × 0.5 = 1,234.5, rounded away from zero.
        assert_eq!(prefs.money(2_469), "€1,235");
        assert_eq!(prefs.money(0), "€0");
        prefs.money_scale = 0.01;
        assert_eq!(prefs.money(123_400), "€1,234");
        prefs.currency_code = String::from("EUR");
        prefs.money_scale = 1.0;
        assert_eq!(prefs.money(1_234_567), "1,234,567 EUR");
        prefs.currency_code = String::from("  £  ");
        assert_eq!(prefs.money(999), "£999");
    }

    #[test]
    fn signed_money_preserves_negative_club_balances() {
        let mut prefs = Preferences {
            currency_code: String::from("€"),
            ..Preferences::default()
        };
        assert_eq!(prefs.signed_money(250_000), "€250,000");
        assert_eq!(prefs.signed_money(-250_000), "-€250,000");
        assert_eq!(prefs.signed_money(0), "€0");
        prefs.currency_code.clear();
        assert_eq!(prefs.signed_money(-12_345), "-12,345 raw");
        assert_eq!(prefs.signed_money(i64::MIN), "unavailable");
    }

    #[test]
    fn wages_convert_from_weekly_and_label_the_period() {
        // Raw values stay weekly in the save; only the rendered figure changes.
        let mut prefs = Preferences {
            currency_code: String::from("€"),
            ..Preferences::default()
        };
        assert_eq!(prefs.wage(1_000), "€1,000");
        prefs.wage_period = WagePeriod::Weekly;
        assert_eq!(prefs.wage(1_000), "€1,000/wk");
        prefs.wage_period = WagePeriod::Monthly;
        assert_eq!(prefs.wage(1_000), "€4,333/mo");
        prefs.wage_period = WagePeriod::Yearly;
        assert_eq!(prefs.wage(1_000), "€52,000/yr");
        prefs.currency_code.clear();
        assert_eq!(prefs.wage(1_000), "52,000 raw/yr");
    }

    #[test]
    fn empty_currency_keeps_raw_units_with_an_explicit_label() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.money(12_345), "12,345 raw");
        assert_eq!(prefs.money(0), "0 raw");
        prefs.wage_period = WagePeriod::Monthly;
        assert_eq!(prefs.wage(1_000), "4,333 raw/mo");
    }

    #[test]
    fn invalid_and_negative_values_are_unavailable_without_panicking() {
        let prefs = Preferences {
            currency_code: String::from("€"),
            ..Preferences::default()
        };
        assert_eq!(prefs.money(-1), "unavailable");
        assert_eq!(prefs.money(i64::MIN), "unavailable");
        assert_eq!(prefs.wage(-1_000), "unavailable");
        // Extremely large positive values saturate instead of panicking.
        let huge = prefs.money(i64::MAX);
        assert!(huge.starts_with('€'));
        assert!(huge.contains(','));
    }

    #[test]
    fn non_positive_or_non_finite_scales_fall_back_to_one() {
        for scale in [0.0, -2.0, f64::NAN, f64::INFINITY] {
            let prefs = Preferences {
                currency_code: String::from("€"),
                money_scale: scale,
                ..Preferences::default()
            };
            assert_eq!(prefs.clone().sanitized().money_scale, 1.0);
        }
        let invalid = Preferences {
            money_scale: f64::NAN,
            ..Preferences::default()
        };
        // Even an unsanitized struct formats safely.
        assert_eq!(invalid.money(100), "100 raw");
        assert_eq!(
            Preferences {
                currency_code: String::from("€"),
                money_scale: 0.0,
                ..Preferences::default()
            }
            .money(100),
            "100 raw"
        );
    }

    #[test]
    fn ui_scale_is_clamped_and_file_values_are_sanitized_on_load() {
        assert_eq!(
            Preferences {
                ui_scale: 0.1,
                ..Preferences::default()
            }
            .sanitized()
            .ui_scale,
            MIN_UI_SCALE
        );
        assert_eq!(
            Preferences {
                ui_scale: 9.0,
                ..Preferences::default()
            }
            .sanitized()
            .ui_scale,
            MAX_UI_SCALE
        );
        assert_eq!(
            Preferences {
                ui_scale: f64::NEG_INFINITY,
                ..Preferences::default()
            }
            .sanitized()
            .ui_scale,
            DEFAULT_UI_SCALE
        );

        let (folder, path) = temp_file("sanitize");
        std::fs::write(&path, br#"{"ui_scale":0.2,"money_scale":0.0}"#).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.ui_scale, MIN_UI_SCALE);
        assert_eq!(loaded.money_scale, DEFAULT_MONEY_SCALE);
        std::fs::write(&path, br#"{"ui_scale":5.0,"money_scale":0.01}"#).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.ui_scale, MAX_UI_SCALE);
        assert_eq!(loaded.money_scale, 0.01);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_preview_is_a_past_time_whose_day_and_month_cannot_be_confused() {
        let prefs = Preferences {
            zone: Zone::Utc,
            ..Preferences::default()
        };
        let preview = prefs.preview();
        assert!(preview.starts_with("17/08/2024"), "{preview}");
        assert!(preview.ends_with("14:05"), "{preview}");
        let example =
            SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(PREVIEW_TIMESTAMP as u64);
        assert!(example < SystemTime::now());
    }
}
