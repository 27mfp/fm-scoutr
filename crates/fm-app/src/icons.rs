//! Small, embedded icon set for the desktop app (Lucide 1.81.0, ISC license at `assets/icons/LICENSE`;
//! the `brand-*` agent logos are Simple Icons 15.22.0, CC0).

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};
use gpui_component::IconNamed;

pub struct ScoutrAssets;

macro_rules! define_icons {
    ($( $variant:ident => $file:literal ),+ $(,)?) => {
        const SVG_PATHS: &[&str] = &[ $( concat!("icons/", $file, ".svg") ),+ ];

        impl AssetSource for ScoutrAssets {
            fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
                let bytes: Option<&'static [u8]> = match path {
                    $( concat!("icons/", $file, ".svg") => Some(include_bytes!(concat!("../assets/icons/", $file, ".svg"))), )+
                    _ => None,
                };
                Ok(bytes.map(Cow::Borrowed))
            }

            fn list(&self, path: &str) -> Result<Vec<SharedString>> {
                Ok(if path.trim_end_matches('/') == "icons" {
                    SVG_PATHS.iter().map(|p| (*p).into()).collect()
                } else {
                    Vec::new()
                })
            }
        }

        #[allow(dead_code)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Glyph { $( $variant ),+ }

        impl IconNamed for Glyph {
            fn path(self) -> SharedString {
                match self {
                    $( Self::$variant => concat!("icons/", $file, ".svg").into(), )+
                }
            }
        }
    };
}

define_icons! {
    Activity => "activity",
    Archive => "archive",
    ArrowLeft => "arrow-left",
    ArrowUp => "arrow-up",
    AtSign => "at-sign",
    Award => "award",
    Ban => "ban",
    Money => "banknote",
    Bookmark => "bookmark",
    Brain => "brain",
    BrandClaude => "brand-claude",
    BrandGemini => "brand-googlegemini",
    BrandOpenAi => "brand-openai",
    Building => "building",
    Calendar => "calendar",
    CalendarClock => "calendar-clock",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    Circle => "circle",
    CircleCheck => "circle-check",
    CircleDashed => "circle-dashed",
    CircleX => "circle-x",
    Clock => "clock",
    Columns => "columns-3",
    Copy => "copy",
    Crosshair => "crosshair",
    Database => "database",
    Download => "download",
    Ellipsis => "ellipsis",
    Eye => "eye",
    EyeOff => "eye-off",
    FileCheck => "file-check",
    FileDown => "file-down",
    FileText => "file-text",
    FolderOpen => "folder-open",
    FolderSearch => "folder-search",
    Gamepad => "gamepad-2",
    Compare => "git-compare-arrows",
    Globe => "globe",
    HardDrive => "hard-drive",
    HeartPulse => "heart-pulse",
    Highlighter => "highlighter",
    House => "house",
    Images => "images",
    Info => "info",
    Lightbulb => "lightbulb",
    Filter => "list-filter",
    LoaderCircle => "loader-circle",
    Lock => "lock",
    Messages => "messages-square",
    PanelLeftClose => "panel-left-close",
    PanelLeftOpen => "panel-left-open",
    Refresh => "refresh-cw",
    Save => "save",
    Search => "search",
    Settings => "settings",
    Shield => "shield-check",
    Slash => "slash",
    SlidersHorizontal => "sliders-horizontal",
    Sparkles => "sparkles",
    Square => "square",
    OpenExternal => "square-arrow-out-up-right",
    SquarePen => "square-pen",
    Star => "star",
    Table => "table-2",
    Terminal => "terminal",
    Trash => "trash",
    TriangleAlert => "triangle-alert",
    Trophy => "trophy",
    Person => "user-round",
    Players => "users",
    Squad => "users-round",
    X => "x",
    Zap => "zap",
    ZapOff => "zap-off",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_pack_is_complete_and_embedded_in_the_release_binary() {
        let assets = ScoutrAssets;
        assert_eq!(assets.list("icons").unwrap().len(), 76);
        for path in assets.list("icons").unwrap() {
            let svg = assets.load(&path).unwrap().expect("missing icon file");
            assert!(svg.starts_with(b"<svg"), "invalid SVG at {path}");
        }
        assert!(assets.load("icons/not-an-icon.svg").unwrap().is_none());
        for glyph in [
            Glyph::Activity,
            Glyph::Award,
            Glyph::Clock,
            Glyph::Columns,
            Glyph::FileCheck,
            Glyph::Globe,
            Glyph::HeartPulse,
            Glyph::Search,
            Glyph::SlidersHorizontal,
            Glyph::Sparkles,
            Glyph::Star,
            Glyph::Trophy,
        ] {
            let path = glyph.path();
            assert!(
                assets.load(&path).unwrap().is_some(),
                "missing glyph asset {path}"
            );
        }
    }
}
