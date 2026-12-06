//! Optional Football Manager artwork. Packs are mapped by their own `config.xml` files, the
//! same way the game resolves a person's portrait or a club's normal logo. No network requests,
//! downloads or guesses based on display names are involved.
//!
//! Scanning is done on a worker thread; tables receive a ready-to-use map and only look up
//! images for rows the virtualized table asks to draw.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use gpui::StyledImage;
use gpui::{AnyElement, Hsla, IntoElement, ObjectFit, div, img, prelude::*, px};

#[derive(Debug, Clone, Default)]
pub struct Graphics {
    faces: HashMap<i64, PathBuf>,
    /// The path and the pixel area of the largest crest seen for a club. A pack with a
    /// 512 px crest beats a 139 px one whatever order the folders are scanned in.
    clubs: HashMap<i64, (u64, PathBuf)>,
    /// Dedicated small club icons (`club/{uid}/icon`) from packs, used for compact table rows.
    club_icons: HashMap<i64, PathBuf>,
    roots: Vec<PathBuf>,
}

impl Graphics {
    pub fn face(&self, uid: i64) -> Option<&Path> {
        self.faces.get(&uid).map(PathBuf::as_path)
    }

    pub fn club(&self, uid: i64) -> Option<&Path> {
        self.clubs.get(&uid).map(|(_, path)| path.as_path())
    }

    #[allow(dead_code)]
    pub fn club_icon(&self, uid: i64) -> Option<&Path> {
        self.club_icons
            .get(&uid)
            .map(PathBuf::as_path)
            .or_else(|| self.club(uid))
    }

    pub fn summary(&self) -> String {
        if self.roots.is_empty() {
            return "No local graphics packs found".into();
        }
        if self.faces.is_empty() && self.clubs.is_empty() && self.club_icons.is_empty() {
            return "No faces or club logos mapped in these folders".into();
        }
        format!(
            "{} faces · {} club logos",
            crate::preferences::group_thousands(self.faces.len() as i64),
            crate::preferences::group_thousands(self.clubs.len() as i64)
        )
    }

    pub fn scan(configured: Option<&Path>) -> Self {
        Self::from_roots(&roots(configured))
    }

    fn from_roots(roots: &[PathBuf]) -> Self {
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
                graphics.read_config(entry.path().parent().unwrap_or(root), &xml);
            }
        }
        graphics
    }

    fn read_config(&mut self, dir: &Path, xml: &str) {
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
                match segments.get(at + 2).copied() {
                    Some("logo") => ("club", segments.get(at + 1).copied()),
                    Some("icon") => ("club_icon", segments.get(at + 1).copied()),
                    _ => continue,
                }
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
                "club_icon" => {
                    self.club_icons.entry(uid).or_insert(image);
                }
                _ => unreachable!(),
            }
        }
    }
}

/// Header-only dimensions of an image file, using magic-byte format detection.
fn image_dimensions(path: &Path) -> Option<(u32, u32)> {
    let reader = image::ImageReader::open(path).ok()?;
    let reader = reader.with_guessed_format().ok()?;
    reader.into_dimensions().ok()
}

/// The pixel area of an image, read from its header only. An unreadable or vector file
/// counts as zero, so it never displaces a raster crest already indexed.
fn pixel_area(path: &Path) -> u64 {
    let Some((width, height)) = image_dimensions(path) else {
        return 0;
    };
    u64::from(width) * u64::from(height)
}

fn is_svg(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}

type ThumbKey = (PathBuf, u64, u64, u32);

static THUMB_CACHE: OnceLock<Mutex<HashMap<ThumbKey, PathBuf>>> = OnceLock::new();
static THUMB_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn thumb_cache() -> &'static Mutex<HashMap<ThumbKey, PathBuf>> {
    THUMB_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn thumb_cache_dir() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("fm-scoutr-test-thumbs-{}", std::process::id()))
    }
    #[cfg(not(test))]
    {
        if let Some(cache) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(cache).join("fm-scoutr/thumbs");
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home).join(".cache/fm-scoutr/thumbs");
        }
        std::env::temp_dir().join("fm-scoutr/thumbs")
    }
}

/// Deterministic 128-bit FNV-1a hash so on-disk thumbnails stay valid across app restarts.
fn thumb_hash_hex(path: &Path, file_size: u64, mtime_secs: u64, target_px: u32) -> String {
    const OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let mut hash = OFFSET_BASIS;
    let mut feed = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u128::from(byte);
            hash = hash.wrapping_mul(PRIME);
        }
    };
    feed(path.as_os_str().as_encoded_bytes());
    feed(&[0xff]);
    feed(&file_size.to_le_bytes());
    feed(&mtime_secs.to_le_bytes());
    feed(&target_px.to_le_bytes());
    format!("{hash:032x}")
}

/// Return a Lanczos3-downscaled PNG thumbnail for `path` when the source image is substantially
/// larger than `target_px`. GPUI 0.2.2's Blade renderer samples textures without mipmaps
/// (`mip_level_count: 1`), so downscaling a 512 px crest or 250 px portrait directly on the GPU
/// produces severe aliasing; pre-filtering once on the CPU keeps table icons crisp.
pub fn thumb_for(path: &Path, target_px: u32) -> PathBuf {
    if target_px == 0 || is_svg(path) {
        return path.to_path_buf();
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return path.to_path_buf();
    };
    let file_size = meta.len();
    let mtime_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let key: ThumbKey = (path.to_path_buf(), file_size, mtime_secs, target_px);

    if let Ok(cache) = thumb_cache().lock()
        && let Some(cached) = cache.get(&key)
    {
        return cached.clone();
    }

    let hash = thumb_hash_hex(path, file_size, mtime_secs, target_px);
    let dir = thumb_cache_dir();
    let thumb_path = dir.join(format!("{hash}.png"));
    if thumb_path.is_file() {
        if let Ok(mut cache) = thumb_cache().lock() {
            cache.insert(key, thumb_path.clone());
        }
        return thumb_path;
    }

    let Some((width, height)) = image_dimensions(path) else {
        if let Ok(mut cache) = thumb_cache().lock() {
            cache.insert(key, path.to_path_buf());
        }
        return path.to_path_buf();
    };
    let max_dim = width.max(height);
    let min_source = if target_px == 160 {
        240
    } else {
        target_px.saturating_add(16)
    };
    if max_dim <= min_source {
        if let Ok(mut cache) = thumb_cache().lock() {
            cache.insert(key, path.to_path_buf());
        }
        return path.to_path_buf();
    }

    let decoded = image::ImageReader::open(path)
        .ok()
        .and_then(|reader| reader.with_guessed_format().ok())
        .and_then(|reader| reader.decode().ok());
    let Some(decoded) = decoded else {
        if let Ok(mut cache) = thumb_cache().lock() {
            cache.insert(key, path.to_path_buf());
        }
        return path.to_path_buf();
    };

    let resized = decoded.resize(target_px, target_px, image::imageops::FilterType::Lanczos3);
    if std::fs::create_dir_all(&dir).is_err() {
        return path.to_path_buf();
    }
    let seq = THUMB_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = dir.join(format!("{hash}.{}.{seq}.tmp", std::process::id()));
    if resized
        .save_with_format(&tmp_path, image::ImageFormat::Png)
        .is_err()
    {
        let _ = std::fs::remove_file(&tmp_path);
        return path.to_path_buf();
    }
    if std::fs::rename(&tmp_path, &thumb_path).is_err() {
        let _ = std::fs::remove_file(&tmp_path);
        if !thumb_path.is_file() {
            return path.to_path_buf();
        }
    }
    if let Ok(mut cache) = thumb_cache().lock() {
        cache.insert(key, thumb_path.clone());
    }
    thumb_path
}

fn target_px_for_size(size: f32) -> Option<u32> {
    if size <= 44.0 {
        Some(72)
    } else if size <= 96.0 {
        Some(160)
    } else {
        None
    }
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
    artwork(
        path,
        name,
        size,
        background,
        foreground,
        ObjectFit::Cover,
        true,
    )
}

/// A club crest in the same fixed token, but never cropped: packs are rarely square, and a shield
/// loses its top or bottom under `Cover`. It is letterboxed inside the token instead, without
/// corner clipping so shield outlines stay intact.
pub fn crest(
    path: Option<&Path>,
    name: &str,
    size: f32,
    background: Hsla,
    foreground: Hsla,
) -> AnyElement {
    artwork(
        path,
        name,
        size,
        background,
        foreground,
        ObjectFit::Contain,
        false,
    )
}

fn artwork(
    path: Option<&Path>,
    name: &str,
    size: f32,
    background: Hsla,
    foreground: Hsla,
    fit: ObjectFit,
    rounded: bool,
) -> AnyElement {
    let label = initials(name);
    match path {
        Some(path) => {
            let loading = label.clone();
            let fallback = label.clone();
            let source = match target_px_for_size(size) {
                Some(target_px) => thumb_for(path, target_px),
                None => path.to_path_buf(),
            };
            let mut element = img(source)
                .w(px(size))
                .h(px(size))
                .flex_shrink_0()
                .object_fit(fit);
            if rounded {
                element = element.rounded_md();
            }
            element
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

/// Two characters for a badge without art: the first and last words' leading letters, or the
/// first two of a single word. Digits count, so `1860 München` is `1M` and `Schalke 04` is `S0`
/// rather than a lone letter or `?`.
fn initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    let lead = |part: &str| part.chars().find(|ch| ch.is_alphanumeric());
    let mut result = String::new();
    let words: Vec<char> = parts.iter().filter_map(|part| lead(part)).collect();
    if words.len() >= 2 {
        for ch in [words[0], words[words.len() - 1]] {
            result.extend(ch.to_uppercase());
        }
    } else {
        for ch in name.chars().filter(|ch| ch.is_alphanumeric()).take(2) {
            result.extend(ch.to_uppercase());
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
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join("my pack"));
        std::fs::write(dir.join("my pack/face_a.png"), b"fixture").unwrap();
        std::fs::write(dir.join("my pack/crest.webp"), b"fixture").unwrap();
        std::fs::write(dir.join("my pack/small_icon.png"), b"fixture").unwrap();
        std::fs::write(
            dir.join("my pack/config.xml"),
            r#"<record><list id="maps">
                <record from="face_a" to="graphics/pictures/person/r-71101331/portrait"/>
                <record from="crest" to="graphics/pictures/club/1487/logo"/>
                <record from="missing" to="graphics/pictures/person/99/portrait"/>
                <record from="../unsafe" to="graphics/pictures/club/5/logo"/>
                <record from="small_icon" to="graphics/pictures/club/7/icon"/>
                </list></record>"#,
        )
        .unwrap();
        let index = Graphics::from_roots(&[dir.clone()]);
        assert!(index.face(71101331).unwrap().ends_with("face_a.png"));
        assert!(index.club(1487).unwrap().ends_with("crest.webp"));
        assert!(index.club_icon(1487).unwrap().ends_with("crest.webp"));
        assert!(index.face(99).is_none());
        assert!(index.club(5).is_none());
        assert!(index.club(7).is_none());
        assert!(index.club_icon(7).unwrap().ends_with("small_icon.png"));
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
    fn thumb_for_downscales_large_images_and_skips_small_svg_or_corrupt_files() {
        let dir = std::env::temp_dir().join(format!("fm-scout-thumbs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let large = dir.join("crest_large.png");
        image::RgbaImage::from_pixel(256, 128, image::Rgba([20, 120, 220, 255]))
            .save(&large)
            .unwrap();
        let thumb = thumb_for(&large, 72);
        assert_ne!(thumb, large, "large PNG should be downscaled into cache");
        assert_eq!(image_dimensions(&thumb), Some((72, 36)));
        assert_eq!(thumb_for(&large, 72), thumb, "second call hits cache");

        let small = dir.join("icon_small.png");
        image::RgbaImage::from_pixel(48, 48, image::Rgba([200, 40, 40, 255]))
            .save(&small)
            .unwrap();
        assert_eq!(thumb_for(&small, 72), small);

        let svg = dir.join("vector.svg");
        std::fs::write(&svg, b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        assert_eq!(thumb_for(&svg, 72), svg);

        let corrupt = dir.join("broken.png");
        std::fs::write(&corrupt, b"not a valid png").unwrap();
        assert_eq!(thumb_for(&corrupt, 72), corrupt);

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(thumb_cache_dir());
    }

    #[test]
    fn initials_are_stable_for_one_or_two_names() {
        assert_eq!(initials("João Silva"), "JS");
        assert_eq!(initials("Benfica"), "BE");
        assert_eq!(initials(""), "?");
        assert_eq!(initials("Schalke 04"), "S0");
        assert_eq!(initials("1860 München"), "1M");
        assert_eq!(initials("1. FC Köln"), "1K");
        assert_eq!(initials("PSV"), "PS");
        assert_eq!(initials("04"), "04");
        assert_eq!(initials("- -"), "?");
    }
}
