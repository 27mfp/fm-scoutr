//! Small, embedded icon set for the desktop app.
//!
//! Only the Lucide icons Scoutr actually uses are bundled. They are included in the binary so
//! an installed release does not depend on a checked-out repository or a network connection.
//! The separate ISC license is at `assets/icons/LICENSE`; the pinned upstream tag is 1.81.0.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};
use gpui_component::IconNamed;

pub struct ScoutrAssets;

/// The same source is used by the SVG renderer and the icon list tests.
const SVG_PATHS: &[&str] = &[
    "icons/activity.svg",
    "icons/archive.svg",
    "icons/arrow-left.svg",
    "icons/award.svg",
    "icons/banknote.svg",
    "icons/building.svg",
    "icons/calendar-clock.svg",
    "icons/chevron-down.svg",
    "icons/chevron-right.svg",
    "icons/clock.svg",
    "icons/columns-3.svg",
    "icons/database.svg",
    "icons/download.svg",
    "icons/file-check.svg",
    "icons/file-text.svg",
    "icons/folder-open.svg",
    "icons/folder-search.svg",
    "icons/git-compare-arrows.svg",
    "icons/globe.svg",
    "icons/heart-pulse.svg",
    "icons/images.svg",
    "icons/info.svg",
    "icons/list-filter.svg",
    "icons/panel-left-close.svg",
    "icons/panel-left-open.svg",
    "icons/refresh-cw.svg",
    "icons/search.svg",
    "icons/settings.svg",
    "icons/shield-check.svg",
    "icons/sliders-horizontal.svg",
    "icons/sparkles.svg",
    "icons/star.svg",
    "icons/table-2.svg",
    "icons/trash.svg",
    "icons/trophy.svg",
    "icons/user-round.svg",
    "icons/users-round.svg",
    "icons/users.svg",
];

impl AssetSource for ScoutrAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        // No runtime filesystem lookup: icons are part of the compiled executable.
        let bytes: Option<&'static [u8]> = match path {
            "icons/activity.svg" => Some(include_bytes!("../assets/icons/activity.svg")),
            "icons/archive.svg" => Some(include_bytes!("../assets/icons/archive.svg")),
            "icons/arrow-left.svg" => Some(include_bytes!("../assets/icons/arrow-left.svg")),
            "icons/award.svg" => Some(include_bytes!("../assets/icons/award.svg")),
            "icons/banknote.svg" => Some(include_bytes!("../assets/icons/banknote.svg")),
            "icons/building.svg" => Some(include_bytes!("../assets/icons/building.svg")),
            "icons/calendar-clock.svg" => {
                Some(include_bytes!("../assets/icons/calendar-clock.svg"))
            }
            "icons/chevron-down.svg" => Some(include_bytes!("../assets/icons/chevron-down.svg")),
            "icons/chevron-right.svg" => Some(include_bytes!("../assets/icons/chevron-right.svg")),
            "icons/clock.svg" => Some(include_bytes!("../assets/icons/clock.svg")),
            "icons/columns-3.svg" => Some(include_bytes!("../assets/icons/columns-3.svg")),
            "icons/database.svg" => Some(include_bytes!("../assets/icons/database.svg")),
            "icons/download.svg" => Some(include_bytes!("../assets/icons/download.svg")),
            "icons/file-check.svg" => Some(include_bytes!("../assets/icons/file-check.svg")),
            "icons/file-text.svg" => Some(include_bytes!("../assets/icons/file-text.svg")),
            "icons/folder-open.svg" => Some(include_bytes!("../assets/icons/folder-open.svg")),
            "icons/folder-search.svg" => Some(include_bytes!("../assets/icons/folder-search.svg")),
            "icons/git-compare-arrows.svg" => {
                Some(include_bytes!("../assets/icons/git-compare-arrows.svg"))
            }
            "icons/globe.svg" => Some(include_bytes!("../assets/icons/globe.svg")),
            "icons/heart-pulse.svg" => Some(include_bytes!("../assets/icons/heart-pulse.svg")),
            "icons/images.svg" => Some(include_bytes!("../assets/icons/images.svg")),
            "icons/info.svg" => Some(include_bytes!("../assets/icons/info.svg")),
            "icons/list-filter.svg" => Some(include_bytes!("../assets/icons/list-filter.svg")),
            "icons/panel-left-close.svg" => {
                Some(include_bytes!("../assets/icons/panel-left-close.svg"))
            }
            "icons/panel-left-open.svg" => {
                Some(include_bytes!("../assets/icons/panel-left-open.svg"))
            }
            "icons/refresh-cw.svg" => Some(include_bytes!("../assets/icons/refresh-cw.svg")),
            "icons/search.svg" => Some(include_bytes!("../assets/icons/search.svg")),
            "icons/settings.svg" => Some(include_bytes!("../assets/icons/settings.svg")),
            "icons/shield-check.svg" => Some(include_bytes!("../assets/icons/shield-check.svg")),
            "icons/sliders-horizontal.svg" => {
                Some(include_bytes!("../assets/icons/sliders-horizontal.svg"))
            }
            "icons/sparkles.svg" => Some(include_bytes!("../assets/icons/sparkles.svg")),
            "icons/star.svg" => Some(include_bytes!("../assets/icons/star.svg")),
            "icons/table-2.svg" => Some(include_bytes!("../assets/icons/table-2.svg")),
            "icons/trash.svg" => Some(include_bytes!("../assets/icons/trash.svg")),
            "icons/trophy.svg" => Some(include_bytes!("../assets/icons/trophy.svg")),
            "icons/user-round.svg" => Some(include_bytes!("../assets/icons/user-round.svg")),
            "icons/users-round.svg" => Some(include_bytes!("../assets/icons/users-round.svg")),
            "icons/users.svg" => Some(include_bytes!("../assets/icons/users.svg")),
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(if path.trim_end_matches('/') == "icons" {
            SVG_PATHS.iter().map(|path| (*path).into()).collect()
        } else {
            Vec::new()
        })
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Activity,
    Archive,
    ArrowLeft,
    Award,
    Money,
    Building,
    CalendarClock,
    ChevronDown,
    ChevronRight,
    Clock,
    Columns,
    Database,
    Download,
    FileCheck,
    FileText,
    FolderOpen,
    FolderSearch,
    Compare,
    Globe,
    HeartPulse,
    Images,
    Info,
    Filter,
    PanelLeftClose,
    PanelLeftOpen,
    Refresh,
    Search,
    Settings,
    Shield,
    SlidersHorizontal,
    Sparkles,
    Star,
    Table,
    Trash,
    Trophy,
    Person,
    Squad,
    Players,
}

impl IconNamed for Glyph {
    fn path(self) -> SharedString {
        let filename = match self {
            Self::Activity => "activity",
            Self::Archive => "archive",
            Self::ArrowLeft => "arrow-left",
            Self::Award => "award",
            Self::Money => "banknote",
            Self::Building => "building",
            Self::CalendarClock => "calendar-clock",
            Self::ChevronDown => "chevron-down",
            Self::ChevronRight => "chevron-right",
            Self::Clock => "clock",
            Self::Columns => "columns-3",
            Self::Database => "database",
            Self::Download => "download",
            Self::FileCheck => "file-check",
            Self::FileText => "file-text",
            Self::FolderOpen => "folder-open",
            Self::FolderSearch => "folder-search",
            Self::Compare => "git-compare-arrows",
            Self::Globe => "globe",
            Self::HeartPulse => "heart-pulse",
            Self::Images => "images",
            Self::Info => "info",
            Self::Filter => "list-filter",
            Self::PanelLeftClose => "panel-left-close",
            Self::PanelLeftOpen => "panel-left-open",
            Self::Refresh => "refresh-cw",
            Self::Search => "search",
            Self::Settings => "settings",
            Self::Shield => "shield-check",
            Self::SlidersHorizontal => "sliders-horizontal",
            Self::Sparkles => "sparkles",
            Self::Star => "star",
            Self::Table => "table-2",
            Self::Trash => "trash",
            Self::Trophy => "trophy",
            Self::Person => "user-round",
            Self::Squad => "users-round",
            Self::Players => "users",
        };
        format!("icons/{filename}.svg").into()
    }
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
