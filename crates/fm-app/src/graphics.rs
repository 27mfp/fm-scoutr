//! Optional Football Manager artwork. Packs are mapped by their own `config.xml` files, the
//! same way the game resolves a person's portrait or a club's normal logo. No network requests,
//! downloads or guesses based on display names are involved.
//!
//! Scanning is done on a worker thread; tables receive a ready-to-use map and only look up
//! images for rows the virtualized table asks to draw.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use gpui::StyledImage;
use gpui::{AnyElement, Hsla, IntoElement, ObjectFit, div, img, prelude::*, px};

#[derive(Debug, Clone, Default)]
pub struct Graphics {
    faces: HashMap<i64, PathBuf>,
    /// The path and the pixel area of the largest crest seen for a club. A pack with a
    /// 512 px crest beats a 139 px one whatever order the folders are scanned in.
    clubs: HashMap<i64, (u64, PathBuf)>,
    roots: Vec<PathBuf>,
}

impl Graphics {
    pub fn face(&self, uid: i64) -> Option<&Path> {
        self.faces.get(&uid).map(PathBuf::as_path)
    }

    pub fn club(&self, uid: i64) -> Option<&Path> {
        self.clubs.get(&uid).map(|(_, path)| path.as_path())
    }

    pub fn summary(&self) -> String {
        if self.roots.is_empty() {
            return "No local graphics packs found".into();
        }
        if self.faces.is_empty() && self.clubs.is_empty() {
            return "No faces or club logos mapped in these folders".into();
        }
        format!(
            "{} faces · {} club logos",
            self.faces.len(),
            self.clubs.len()
        )
    }

    pub fn scan(configured: Option<&Path>) -> Self {
        let base = data_home().map(|data| fm_core::paths::data_path(&data, "base-graphics"));
        Self::from_roots_with(&roots(configured), base.as_deref())
    }

    #[cfg(test)]
    fn from_roots(roots: &[PathBuf]) -> Self {
        Self::from_roots_with(roots, None)
    }

    /// `base` is the index built from the game's own bundles. Only it may supply portraits:
    /// those files are resolved by player name, while a downloaded pack is keyed by FM's person
    /// UID, which a save's player row does not carry. A pack's portrait would land on the wrong
    /// person, so it is ignored rather than shown.
    fn from_roots_with(roots: &[PathBuf], base: Option<&Path>) -> Self {
        let mut graphics = Self::default();
        for root in roots {
            if !root.is_dir() {
                continue;
            }
            graphics.roots.push(root.to_path_buf());
            // A pack may contain hundreds of thousands of portraits. Visiting entries is done
            // once, off the UI thread, and only config.xml needs opening and parsing.
            for entry in walkdir::WalkDir::new(root)
                .follow_links(false)
                .max_depth(16)
                .into_iter()
                .filter_map(Result::ok)
            {
                if !entry.file_type().is_file()
                    || !entry.file_name().eq_ignore_ascii_case("config.xml")
                {
                    continue;
                }
                let Ok(xml) = std::fs::read_to_string(entry.path()) else {
                    continue;
                };
                let dir = entry.path().parent().unwrap_or(root);
                let portraits = base.is_none_or(|base| dir.starts_with(base));
                graphics.read_config(dir, &xml, portraits);
            }
        }
        graphics
    }

    fn read_config(&mut self, dir: &Path, xml: &str, portraits: bool) {
        let Ok(doc) = roxmltree::Document::parse(xml) else {
            return;
        };
        for record in doc.descendants().filter(|node| node.has_tag_name("record")) {
            let (Some(source), Some(destination)) =
                (record.attribute("from"), record.attribute("to"))
            else {
                continue;
            };
            let segments: Vec<&str> = destination.split('/').collect();
            let (kind, uid) = if let Some(at) = segments.iter().position(|x| *x == "person") {
                if segments.get(at + 2) != Some(&"portrait") {
                    continue;
                }
                ("person", segments.get(at + 1).copied())
            } else if let Some(at) = segments.iter().position(|x| *x == "club") {
                // Prefer full-size logos; icon and background mappings are intentionally ignored.
                if segments.get(at + 2) != Some(&"logo") {
                    continue;
                }
                ("club", segments.get(at + 1).copied())
            } else {
                continue;
            };
            let Some(uid) = uid.and_then(parse_uid) else {
                continue;
            };
            let Some(image) = image_path(dir, source) else {
                continue;
            };
            match kind {
                "person" => {
                    if !portraits {
                        continue;
                    }
                    self.faces.entry(uid).or_insert(image);
                }
                "club" => {
                    let area = pixel_area(&image);
                    match self.clubs.get(&uid) {
                        Some((known, _)) if *known >= area => {}
                        _ => {
                            self.clubs.insert(uid, (area, image));
                        }
                    }
                }
                _ => unreachable!(),
            }
        }
    }
}

/// The pixel area of an image, read from its header only. An unreadable or vector file
/// counts as zero, so it never displaces a raster crest already indexed.
fn pixel_area(path: &Path) -> u64 {
    let Ok(reader) = image::ImageReader::open(path) else {
        return 0;
    };
    let Ok(reader) = reader.with_guessed_format() else {
        return 0;
    };
    let Ok((width, height)) = reader.into_dimensions() else {
        return 0;
    };
    u64::from(width) * u64::from(height)
}

fn parse_uid(raw: &str) -> Option<i64> {
    raw.strip_prefix("r-")
        .unwrap_or(raw)
        .parse::<i64>()
        .ok()
        .filter(|uid| *uid > 0)
}

fn image_path(dir: &Path, source: &str) -> Option<PathBuf> {
    let relative = Path::new(source);
    // A user-supplied pack must never point the index outside its own config directory.
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let stem = dir.join(relative);
    if stem.is_file() && supported(&stem) {
        return Some(stem);
    }
    for ext in ["png", "jpg", "jpeg", "webp", "svg"] {
        let candidate = stem.with_extension(ext);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|extension| {
            ["png", "jpg", "jpeg", "webp", "svg"]
                .iter()
                .any(|supported| extension.eq_ignore_ascii_case(supported))
        })
}

/// The user's data directory, resolved the same way the catalog is.
fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
}

fn roots(configured: Option<&Path>) -> Vec<PathBuf> {
    let mut result = Vec::new();
    // Optional override: accepts one or more roots using the OS's path-list separator.
    if let Some(paths) = fm_core::paths::env_override("FM_SCOUTR_GRAPHICS", "FM_SCOUT_GRAPHICS") {
        result.extend(std::env::split_paths(&paths));
    }
    if let Some(path) = configured {
        result.push(path.to_path_buf());
    }
    // Artwork taken from the game's own bundles, so a reader needs no downloaded pack. It is
    // indexed before the packs, which keeps the official crest and portrait when both exist.
    if let Some(data) = data_home() {
        result.push(fm_core::paths::data_path(&data, "base-graphics"));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(home) = home {
        for game in [
            "Football Manager 27",
            "Football Manager 2027",
            "Football Manager 26",
        ] {
            result.push(
                home.join("Documents/Sports Interactive")
                    .join(game)
                    .join("graphics"),
            );
            result.push(
                home.join(".local/share/Sports Interactive")
                    .join(game)
                    .join("graphics"),
            );
            result.push(
                home.join("Library/Application Support/Sports Interactive")
                    .join(game)
                    .join("graphics"),
            );
        }
        // Proton keeps Windows' Documents inside each prefix, and app ids differ by version.
        for steam in [home.join(".local/share/Steam"), home.join(".steam/steam")] {
            let compatdata = steam.join("steamapps/compatdata");
            if let Ok(entries) = std::fs::read_dir(compatdata) {
                for entry in entries.flatten() {
                    let documents = entry
                        .path()
                        .join("pfx/drive_c/users/steamuser/Documents/Sports Interactive");
                    for game in [
                        "Football Manager 27",
                        "Football Manager 2027",
                        "Football Manager 26",
                    ] {
                        result.push(documents.join(game).join("graphics"));
                    }
                }
            }
        }
    }
    let mut seen = HashSet::new();
    result.retain(|path| seen.insert(path.clone()));
    result
}

fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    fm_core::paths::config_path(&base, "graphics-folder")
}

/// Saved selection from the native folder picker. Override is optional; automatic paths still
/// work if the folder is removed, or on another machine with the same catalog.
pub fn configured_folder() -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_path()).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

pub fn save_folder(path: &Path) -> std::io::Result<()> {
    let config = config_path();
    if let Some(parent) = config.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(config, path.to_string_lossy().as_bytes())
}

/// A fixed-size visual token. Missing or invalid files fall back to initials, and the element
/// always occupies the same space so rows do not jump when portraits finish decoding.
pub fn picture(
    path: Option<&Path>,
    name: &str,
    size: f32,
    background: Hsla,
    foreground: Hsla,
) -> AnyElement {
    artwork(path, name, size, background, foreground, ObjectFit::Cover)
}

/// A club crest in the same fixed token, but never cropped: packs are rarely square, and a shield
/// loses its top or bottom under `Cover`. It is letterboxed inside the token instead.
pub fn crest(
    path: Option<&Path>,
    name: &str,
    size: f32,
    background: Hsla,
    foreground: Hsla,
) -> AnyElement {
    artwork(path, name, size, background, foreground, ObjectFit::Contain)
}

fn artwork(
    path: Option<&Path>,
    name: &str,
    size: f32,
    background: Hsla,
    foreground: Hsla,
    fit: ObjectFit,
) -> AnyElement {
    let label = initials(name);
    match path {
        Some(path) => {
            let loading = label.clone();
            let fallback = label.clone();
            img(path.to_path_buf())
                .w(px(size))
                .h(px(size))
                .flex_shrink_0()
                .rounded_md()
                .object_fit(fit)
                .with_loading(move || placeholder(&loading, size, background, foreground))
                .with_fallback(move || placeholder(&fallback, size, background, foreground))
                .into_any_element()
        }
        None => placeholder(&label, size, background, foreground),
    }
}

fn placeholder(label: &str, size: f32, background: Hsla, foreground: Hsla) -> AnyElement {
    div()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .bg(background)
        .text_color(foreground)
        .text_xs()
        .child(label.to_owned())
        .into_any_element()
}

fn initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    let mut result = String::new();
    if parts.len() == 1 {
        for ch in parts[0].chars().filter(|ch| ch.is_alphabetic()).take(2) {
            result.extend(ch.to_uppercase());
        }
    } else {
        for word in [parts.first().copied(), parts.last().copied()] {
            if let Some(ch) = word.and_then(|part| part.chars().find(|ch| ch.is_alphabetic())) {
                result.extend(ch.to_uppercase());
            }
        }
    }
    if result.is_empty() {
        "?".into()
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_id_based_faces_and_club_logos_without_guessing_file_names() {
        let dir = std::env::temp_dir().join(format!("fm-scout-art-{}", std::process::id()));
        let _ = std::fs::create_dir_all(dir.join("my pack"));
        std::fs::write(dir.join("my pack/face_a.png"), b"fixture").unwrap();
        std::fs::write(dir.join("my pack/crest.webp"), b"fixture").unwrap();
        std::fs::write(
            dir.join("my pack/config.xml"),
            r#"<record><list id="maps">
                <record from="face_a" to="graphics/pictures/person/r-71101331/portrait"/>
                <record from="crest" to="graphics/pictures/club/1487/logo"/>
                <record from="missing" to="graphics/pictures/person/99/portrait"/>
                <record from="../unsafe" to="graphics/pictures/club/5/logo"/>
                <record from="crest" to="graphics/pictures/club/7/icon"/>
                </list></record>"#,
        )
        .unwrap();
        let index = Graphics::from_roots(&[dir.clone()]);
        assert!(index.face(71101331).unwrap().ends_with("face_a.png"));
        assert!(index.club(1487).unwrap().ends_with("crest.webp"));
        assert!(index.face(99).is_none());
        assert!(index.club(5).is_none());
        assert!(index.club(7).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_larger_crest_wins_whatever_order_the_folders_are_scanned_in() {
        let dir = std::env::temp_dir().join(format!("fm-scout-art-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("small")).unwrap();
        std::fs::create_dir_all(dir.join("large")).unwrap();
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]))
            .save(dir.join("small/crest.png"))
            .unwrap();
        image::RgbaImage::from_pixel(32, 32, image::Rgba([0, 0, 255, 255]))
            .save(dir.join("large/crest.png"))
            .unwrap();
        for pack in ["small", "large"] {
            std::fs::write(
                dir.join(pack).join("config.xml"),
                r#"<record><list id="maps">
                    <record from="crest" to="graphics/pictures/club/1487/logo"/>
                    </list></record>"#,
            )
            .unwrap();
        }
        let index = Graphics::from_roots(&[dir.clone()]);
        assert!(
            index.club(1487).unwrap().ends_with("large/crest.png"),
            "the 32 px crest must beat the 8 px one, not the first folder read"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn portraits_outside_the_base_index_are_ignored_but_crests_are_not() {
        let dir = std::env::temp_dir().join(format!("fm-scout-art-base-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let base = dir.join("base");
        let pack = dir.join("pack");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(base.join("face.png"), b"fixture").unwrap();
        std::fs::write(pack.join("face.png"), b"fixture").unwrap();
        std::fs::write(pack.join("crest.png"), b"fixture").unwrap();
        std::fs::write(
            base.join("config.xml"),
            r#"<record><list id="maps">
                <record from="face" to="graphics/pictures/person/1/portrait"/>
                </list></record>"#,
        )
        .unwrap();
        std::fs::write(
            pack.join("config.xml"),
            r#"<record><list id="maps">
                <record from="face" to="graphics/pictures/person/2/portrait"/>
                <record from="crest" to="graphics/pictures/club/1487/logo"/>
                </list></record>"#,
        )
        .unwrap();
        let index = Graphics::from_roots_with(&[base.clone(), pack.clone()], Some(&base));
        assert!(index.face(1).is_some(), "the base index supplies portraits");
        assert!(
            index.face(2).is_none(),
            "a pack keyed by person UID must not land on a player row"
        );
        assert!(index.club(1487).is_some(), "crests still come from packs");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn initials_are_stable_for_one_or_two_names() {
        assert_eq!(initials("João Silva"), "JS");
        assert_eq!(initials("Benfica"), "BE");
        assert_eq!(initials(""), "?");
    }
}
