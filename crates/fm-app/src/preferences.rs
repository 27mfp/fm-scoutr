//! Display-only preferences: date/time, currency/wage display, theme, zoom, and UI options.

use std::{
    env, fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use chrono::{DateTime, Local, NaiveDate, Utc};
use fm_core::Date;
use serde::{Deserialize, Serialize};

macro_rules! pref_enum {
    ($name:ident, $n:expr; $first:ident => $fl:expr $(, $var:ident => $l:expr)*) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { #[default] $first, $($var),* }
        #[allow(dead_code)]
        impl $name {
            pub const ALL: [Self; $n] = [Self::$first, $(Self::$var),*];
            pub fn label(self) -> &'static str {
                match self { Self::$first => $fl, $(Self::$var => $l),* }
            }
        }
    };
    ($name:ident, $n:expr; $m:ident; $first:ident => ($fl:expr, $fm:expr) $(, $var:ident => ($l:expr, $vm:expr))*) => {
        pref_enum!($name, $n; $first => $fl $(, $var => $l)*);
        impl $name {
            pub fn $m(self) -> &'static str {
                match self { Self::$first => $fm, $(Self::$var => $vm),* }
            }
        }
    };
}

pref_enum!(DateStyle, 4; pattern; European => ("DD/MM/YYYY", "%d/%m/%Y"), Iso => ("YYYY-MM-DD", "%Y-%m-%d"), American => ("MM/DD/YYYY", "%m/%d/%Y"), Long => ("D MMM YYYY", "%-d %b %Y"));
pref_enum!(TimeStyle, 2; TwentyFour => "24-hour", Twelve => "12-hour (AM/PM)");
pref_enum!(Zone, 2; Local => "Local (device)", Utc => "UTC");
pref_enum!(ImportTime, 2; Relative => "Relative", Exact => "Exact date & time");
pref_enum!(WagePeriod, 4; suffix; AsStored => ("As stored", ""), Weekly => ("Weekly", "/wk"), Monthly => ("Monthly", "/mo"), Yearly => ("Yearly", "/yr"));
pref_enum!(ThemeChoice, 3; System => "Match system", Light => "Light", Dark => "Dark");
pref_enum!(ClaudeLogin, 2; Subscription => "Subscription", ApiKey => "API key");

pub const DEFAULT_MONEY_SCALE: f64 = 1.0;
pub const DEFAULT_UI_SCALE: f64 = 1.0;
pub const MIN_UI_SCALE: f64 = 0.75;
pub const MAX_UI_SCALE: f64 = 2.0;

#[allow(dead_code)]
pub const OPTIONAL_PLAYER_COLUMNS: &[&str] = &[
    "nationality",
    "wage",
    "value",
    "est_value",
    "contract_end",
    "best_role",
];

pub fn default_player_columns() -> Vec<String> {
    ["nationality", "value", "wage"].map(String::from).into()
}

#[allow(dead_code)]
const UNAVAILABLE: &str = "unavailable";
const PREVIEW_TIMESTAMP: i64 = 1_723_903_500;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub date_style: DateStyle,
    pub time_style: TimeStyle,
    pub zone: Zone,
    pub seconds: bool,
    pub import_time: ImportTime,
    pub auto_import: bool,
    pub currency_code: String,
    pub money_scale: f64,
    pub wage_period: WagePeriod,
    pub theme: ThemeChoice,
    pub ui_scale: f64,
    pub bridge_addr: String,
    pub fog_of_war: bool,
    pub language: crate::i18n::Language,
    pub auto_poll_live: bool,
    #[serde(default = "default_player_columns")]
    pub player_columns: Vec<String>,
    pub chat: ChatPreferences,
}

/// The narrowest and widest the Chat panel may be dragged, in pixels at 100% zoom.
pub const CHAT_WIDTH: (f32, f32) = (300.0, 720.0);
pub const DEFAULT_CHAT_WIDTH: f32 = 400.0;

/// The Chat panel and its agent. Never a credential: the agent keeps its own login, and the
/// Claude API key stays in the environment Scoutr starts from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatPreferences {
    /// A preset id (`claude`, `codex`, `gemini`) or `custom`.
    pub agent: String,
    /// The ACP command for the `custom` agent, as typed.
    pub custom_command: String,
    pub open: bool,
    pub width: f32,
    /// The agent may propose writes through `chat_propose`.
    pub proposals: bool,
    pub claude_login: ClaudeLogin,
    /// Import validated Pi model metadata only. Approval is never persisted.
    pub pi_local: bool,
    /// The last model, effort and speed chosen, per agent: agent id → option id → value id.
    pub choices: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
}

impl Default for ChatPreferences {
    fn default() -> Self {
        Self {
            agent: "claude".to_owned(),
            custom_command: String::new(),
            open: false,
            width: DEFAULT_CHAT_WIDTH,
            proposals: true,
            claude_login: ClaudeLogin::default(),
            pi_local: false,
            choices: Default::default(),
        }
    }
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
            chat: ChatPreferences::default(),
        }
    }
}

impl Preferences {
    pub fn sanitized(mut self) -> Self {
        if !self.money_scale.is_finite() || self.money_scale <= 0.0 {
            self.money_scale = DEFAULT_MONEY_SCALE;
        }
        self.chat.width = if self.chat.width.is_finite() {
            self.chat.width.clamp(CHAT_WIDTH.0, CHAT_WIDTH.1)
        } else {
            DEFAULT_CHAT_WIDTH
        };
        self.ui_scale = if self.ui_scale.is_finite() {
            self.ui_scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE)
        } else {
            DEFAULT_UI_SCALE
        };
        self
    }

    #[allow(dead_code)]
    pub fn money(&self, raw: i64) -> String {
        if raw < 0 {
            return UNAVAILABLE.to_owned();
        }
        let (code, s) = (self.currency_code.trim(), self.money_scale);
        let scaled = (raw as f64 * s).round();
        if code.is_empty() || !s.is_finite() || s <= 0.0 || !scaled.is_finite() || scaled < 0.0 {
            return format!("{} raw", group_thousands(raw));
        }
        let u = group_thousands(scaled as i64);
        if code.chars().count() == 1 {
            format!("{code}{u}")
        } else {
            format!("{u} {code}")
        }
    }

    #[allow(dead_code)]
    pub fn signed_money(&self, raw: i64) -> String {
        if raw >= 0 {
            return self.money(raw);
        }
        let Some(abs) = raw.checked_neg() else {
            return UNAVAILABLE.to_owned();
        };
        let pos = self.money(abs);
        if pos == UNAVAILABLE || pos == self.money(0) {
            pos
        } else {
            format!("-{pos}")
        }
    }

    #[allow(dead_code)]
    pub fn wage(&self, weekly_raw: i64) -> String {
        if weekly_raw < 0 {
            return UNAVAILABLE.to_owned();
        }
        let raw = match self.wage_period {
            WagePeriod::AsStored | WagePeriod::Weekly => weekly_raw,
            WagePeriod::Monthly => {
                let s = (weekly_raw as f64 * 52.0 / 12.0).round();
                if s.is_finite() && s >= 0.0 && s < i64::MAX as f64 {
                    s as i64
                } else {
                    i64::MAX
                }
            }
            WagePeriod::Yearly => weekly_raw.saturating_mul(52),
        };
        format!("{}{}", self.money(raw), self.wage_period.suffix())
    }

    fn fmt_date(&self, d: NaiveDate) -> String {
        d.format(self.date_style.pattern()).to_string()
    }

    pub fn game_date(&self, date: Date) -> String {
        NaiveDate::from_ymd_opt(date.year as i32, date.month as u32, date.day as u32)
            .map_or_else(|| date.to_string(), |d| self.fmt_date(d))
    }

    pub fn game_date_text(&self, raw: &str) -> String {
        NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map_or_else(|_| raw.to_owned(), |d| self.fmt_date(d))
    }

    pub fn optional_timestamp(&self, at: Option<SystemTime>) -> String {
        at.map_or_else(|| "unknown".into(), |t| self.timestamp(t))
    }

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
        let ex = DateTime::<Utc>::from_timestamp(PREVIEW_TIMESTAMP, 0).expect("valid");
        self.timestamp(SystemTime::from(ex))
    }
}

pub(crate) fn group_thousands(value: i64) -> String {
    let d = value.unsigned_abs().to_string();
    let mut out = String::with_capacity(d.len() + d.len() / 3 + 1);
    if value < 0 {
        out.push('-');
    }
    for (i, ch) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg_attr(test, allow(dead_code))]
pub fn config_path() -> PathBuf {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    fm_core::paths::config_path(&base, "display.json")
}

pub fn load_from(path: &Path) -> Preferences {
    fs::read(path)
        .ok()
        .and_then(|c| serde_json::from_slice::<Preferences>(&c).ok())
        .unwrap_or_default()
        .sanitized()
}

pub fn save_to(path: &Path, preferences: &Preferences) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(preferences)?)?;
    fs::rename(tmp, path)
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
            chat: ChatPreferences {
                agent: String::from("codex"),
                custom_command: String::from("my-agent --acp"),
                open: true,
                width: 520.0,
                proposals: false,
                claude_login: ClaudeLogin::ApiKey,
                pi_local: true,
                choices: [(
                    String::from("codex"),
                    [(String::from("model"), String::from("gpt-5"))].into(),
                )]
                .into(),
            },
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
        assert_eq!(older.chat, ChatPreferences::default());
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
