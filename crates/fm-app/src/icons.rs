//! Small, embedded icon set for the desktop app (Lucide 1.81.0, ISC license at `assets/icons/LICENSE`).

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
    Award => "award",
    Money => "banknote",
    Building => "building",
    CalendarClock => "calendar-clock",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    Clock => "clock",
    Columns => "columns-3",
    Database => "database",
    Download => "download",
    FileCheck => "file-check",
    FileText => "file-text",
    FolderOpen => "folder-open",
    FolderSearch => "folder-search",
    Compare => "git-compare-arrows",
    Globe => "globe",
    HeartPulse => "heart-pulse",
    Images => "images",
    Info => "info",
    Filter => "list-filter",
    PanelLeftClose => "panel-left-close",
    PanelLeftOpen => "panel-left-open",
    Refresh => "refresh-cw",
    Search => "search",
    Settings => "settings",
    Shield => "shield-check",
    SlidersHorizontal => "sliders-horizontal",
    Sparkles => "sparkles",
    Star => "star",
    Table => "table-2",
    Trash => "trash",
    Trophy => "trophy",
    Person => "user-round",
    Squad => "users-round",
    Players => "users",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_pack_is_complete_and_embedded_in_the_release_binary() {
        let assets = ScoutrAssets;
        assert_eq!(assets.list("icons").unwrap().len(), 38);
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
