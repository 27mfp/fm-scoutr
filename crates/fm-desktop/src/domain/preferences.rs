//! Display-only preferences shared with `display.json`.

use std::{
    env, fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use chrono::{DateTime, Local, NaiveDate, Utc};
use fm_core::Date;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Portuguese,
}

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
pub const CHAT_WIDTH: (f32, f32) = (300.0, 720.0);
pub const DEFAULT_CHAT_WIDTH: f32 = 400.0;
const UNAVAILABLE: &str = "unavailable";

pub fn default_player_columns() -> Vec<String> {
    ["nationality", "value", "wage"].map(String::from).into()
}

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
    pub language: Language,
    pub auto_poll_live: bool,
    #[serde(default = "default_player_columns")]
    pub player_columns: Vec<String>,
    pub chat: ChatPreferences,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatPreferences {
    pub agent: String,
    pub custom_command: String,
    pub open: bool,
    pub width: f32,
    pub proposals: bool,
    pub claude_login: ClaudeLogin,
    pub pi_local: bool,
    pub choices: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
}

impl Default for ChatPreferences {
    fn default() -> Self {
        Self {
            agent: "opencode".to_owned(),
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
            theme: ThemeChoice::Dark,
            ui_scale: DEFAULT_UI_SCALE,
            bridge_addr: String::new(),
            fog_of_war: false,
            language: Language::default(),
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

    #[allow(dead_code)]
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
}

pub fn group_thousands(value: i64) -> String {
    let d = value.unsigned_abs().to_string();
    let mut out = String::with_capacity(d.len() + d.len() / 3 + 1);
    if value < 0 {
        out.push('-');
    }
    for (i, ch) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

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
