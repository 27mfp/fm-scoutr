//! Optional local Football Manager artwork indexed by `config.xml`, with cached thumbnails.

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};
use std::{env, fs, time::UNIX_EPOCH};

use fm_store::PlayerRow;
use gpui::{AnyElement, Hsla, IntoElement, ObjectFit, StyledImage, div, img, prelude::*, px};

const EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "svg"];
const FM_GAMES: [&str; 3] = [
    "Football Manager 27",
    "Football Manager 2027",
    "Football Manager 26",
];

#[derive(Debug, Clone, Default)]
pub struct Graphics {
    faces: HashMap<i64, PathBuf>,
    clubs: HashMap<i64, (Option<u64>, PathBuf)>,
    club_icons: HashMap<i64, PathBuf>,
    roots: Vec<PathBuf>,
}

impl Graphics {
    pub fn face(&self, uid: i64) -> Option<&Path> {
        self.faces.get(&uid).map(PathBuf::as_path)
    }
    pub fn player_portrait(&self, player: &PlayerRow) -> Option<&Path> {
        self.face(player.unique_id?)
    }
    pub fn club(&self, uid: i64) -> Option<&Path> {
        self.clubs.get(&uid).map(|(_, p)| p.as_path())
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
        let g = crate::preferences::group_thousands;
        let (f, c) = (g(self.faces.len() as i64), g(self.clubs.len() as i64));
        format!("{f} faces · {c} club logos")
    }
    pub fn scan(configured: Option<&Path>) -> Self {
        Self::from_roots(&roots(configured))
    }
    pub(crate) fn from_roots(roots: &[PathBuf]) -> Self {
        let mut gfx = Self::default();
        for root in roots.iter().filter(|r| r.is_dir()) {
            gfx.roots.push(root.to_path_buf());
            let walk = walkdir::WalkDir::new(root)
                .follow_links(false)
                .max_depth(16);
            for e in walk.into_iter().flatten() {
                if e.file_type().is_file()
                    && e.file_name().eq_ignore_ascii_case("config.xml")
                    && let Ok(xml) = fs::read_to_string(e.path())
                {
                    gfx.read_config(e.path().parent().unwrap_or(root), &xml);
                }
            }
        }
        gfx
    }
    fn read_config(&mut self, dir: &Path, xml: &str) {
        let Ok(doc) = roxmltree::Document::parse(xml) else {
            return;
        };
        let files: Option<HashSet<OsString>> = fs::read_dir(dir).ok().map(|es| {
            let ok = |e: &fs::DirEntry| {
                e.file_type()
                    .is_ok_and(|t| t.is_file() || (t.is_symlink() && e.path().is_file()))
            };
            es.flatten().filter(ok).map(|e| e.file_name()).collect()
        });
        let area = |p: &Path| image_dimensions(p).map_or(0, |(w, h)| u64::from(w) * u64::from(h));
        for rec in doc.descendants().filter(|n| n.has_tag_name("record")) {
            let Some((k, uid, img)) = parse_record(dir, rec, files.as_ref()) else {
                continue;
            };
            match k {
                MappingKind::Person => drop(self.faces.entry(uid).or_insert(img)),
                MappingKind::ClubIcon => drop(self.club_icons.entry(uid).or_insert(img)),
                MappingKind::Club => match self.clubs.entry(uid) {
                    Entry::Vacant(s) => drop(s.insert((None, img))),
                    Entry::Occupied(mut s) => {
                        let known = s.get().0.unwrap_or_else(|| {
                            let a = area(&s.get().1);
                            s.get_mut().0 = Some(a);
                            a
                        });
                        let a = area(&img);
                        if a > known {
                            s.insert((Some(a), img));
                        }
                    }
                },
            }
        }
    }
}

#[derive(Clone, Copy)]
enum MappingKind {
    Person,
    Club,
    ClubIcon,
}

fn parse_record(
    dir: &Path,
    rec: roxmltree::Node<'_, '_>,
    files: Option<&HashSet<OsString>>,
) -> Option<(MappingKind, i64, PathBuf)> {
    let (k, u) = parse_destination(rec.attribute("to")?)?;
    let u = u.strip_prefix("r-").unwrap_or(u);
    let uid = u.parse::<i64>().ok().filter(|&n| n > 0)?;
    let img = image_path_cached(dir, rec.attribute("from")?, files)?;
    Some((k, uid, img))
}
fn parse_destination(dst: &str) -> Option<(MappingKind, &str)> {
    let mut parts = dst.split('/');
    while let Some(seg) = parts.next() {
        if seg == "person" {
            let uid = parts.next()?;
            return (parts.next() == Some("portrait")).then_some((MappingKind::Person, uid));
        } else if seg == "club" {
            let uid = parts.next()?;
            return match parts.next() {
                Some("logo") => Some((MappingKind::Club, uid)),
                Some("icon") => Some((MappingKind::ClubIcon, uid)),
                _ => None,
            };
        }
    }
    None
}
fn open_img(p: &Path) -> Option<image::ImageReader<std::io::BufReader<fs::File>>> {
    image::ImageReader::open(p).ok()?.with_guessed_format().ok()
}
fn image_dimensions(path: &Path) -> Option<(u32, u32)> {
    open_img(path)?.into_dimensions().ok()
}

type ThumbKey = (PathBuf, u64, u128, u32);
static THUMB_CACHE: OnceLock<Mutex<HashMap<ThumbKey, PathBuf>>> = OnceLock::new();
static THUMB_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn cache_thumb(key: ThumbKey, val: PathBuf) -> PathBuf {
    if let Ok(mut c) = THUMB_CACHE.get_or_init(Default::default).lock() {
        c.insert(key, val.clone());
    }
    val
}
fn xdg_dir(var: &str, sub: &str) -> Option<PathBuf> {
    let get = |k| env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    get(var).or_else(|| get("HOME").map(|h| h.join(sub)))
}
fn thumb_hash_hex(path: &Path, size: u64, mtime: u128, px: u32) -> String {
    let mut h: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    let parts: [&[u8]; 5] = [
        path.as_os_str().as_encoded_bytes(),
        &[0xff],
        &size.to_le_bytes(),
        &mtime.to_le_bytes(),
        &px.to_le_bytes(),
    ];
    for b in parts.into_iter().flatten().copied() {
        h = (h ^ u128::from(b)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    format!("{h:032x}")
}
fn thumb_cache_dir() -> PathBuf {
    if cfg!(test) {
        env::temp_dir().join(format!("fm-scoutr-test-thumbs-{}", std::process::id()))
    } else {
        xdg_dir("XDG_CACHE_HOME", ".cache")
            .unwrap_or_else(env::temp_dir)
            .join("fm-scoutr/thumbs")
    }
}

pub fn thumb_for(path: &Path, target_px: u32) -> PathBuf {
    let svg = path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    if target_px == 0 || svg {
        return path.to_path_buf();
    }
    let Ok(meta) = fs::metadata(path) else {
        return path.to_path_buf();
    };
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let key: ThumbKey = (path.to_path_buf(), size, mtime, target_px);
    if let Ok(c) = THUMB_CACHE.get_or_init(Default::default).lock()
        && let Some(p) = c.get(&key)
    {
        return p.clone();
    }
    let hash = thumb_hash_hex(path, size, mtime, target_px);
    let pid = std::process::id();
    let dir = thumb_cache_dir();
    let dst = dir.join(format!("{hash}.png"));
    if dst.is_file() {
        return cache_thumb(key, dst);
    }
    let min_src = if target_px == 160 {
        240
    } else {
        target_px.saturating_add(16)
    };
    if image_dimensions(path).is_none_or(|(w, h)| w.max(h) <= min_src) {
        return cache_thumb(key, path.to_path_buf());
    }
    let Some(dec) = open_img(path).and_then(|r| r.decode().ok()) else {
        return cache_thumb(key, path.to_path_buf());
    };
    if fs::create_dir_all(&dir).is_err() {
        return path.to_path_buf();
    }
    let seq = THUMB_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!("{hash}.{pid}.{seq}.tmp"));
    let rsz = dec.resize(target_px, target_px, image::imageops::FilterType::Lanczos3);
    let bad = rsz.save_with_format(&tmp, image::ImageFormat::Png).is_err()
        || (fs::rename(&tmp, &dst).is_err() && !dst.is_file());
    if bad {
        let _ = fs::remove_file(&tmp);
        return path.to_path_buf();
    }
    cache_thumb(key, dst)
}
fn image_path_cached(dir: &Path, src: &str, files: Option<&HashSet<OsString>>) -> Option<PathBuf> {
    let rel = Path::new(src);
    let mut comps = rel.components();
    let Component::Normal(first) = comps.next()? else {
        return None;
    };
    let single = comps.next().is_none();
    if !single && !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let sup = |p: &Path| {
        let ext = p.extension().and_then(|s| s.to_str());
        ext.is_some_and(|e| EXTS.iter().any(|s| e.eq_ignore_ascii_case(s)))
    };
    if single && let Some(fs) = files {
        if sup(rel) && fs.contains(first) {
            return Some(dir.join(first));
        }
        let stem = Path::new(first);
        let hit = EXTS
            .iter()
            .map(|e| stem.with_extension(e))
            .find(|c| fs.contains(c.as_os_str()));
        return hit.map(|c| dir.join(c));
    }
    let stem = dir.join(rel);
    if sup(&stem) && stem.is_file() {
        return Some(stem);
    }
    EXTS.iter()
        .map(|e| stem.with_extension(e))
        .find(|c| c.is_file())
}
pub(crate) fn roots(configured: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = fm_core::paths::env_override("FM_SCOUTR_GRAPHICS", "FM_SCOUT_GRAPHICS") {
        out.extend(env::split_paths(&p));
    }
    out.extend(configured.map(Path::to_path_buf));
    if let Some(d) = xdg_dir("XDG_DATA_HOME", ".local/share") {
        out.push(fm_core::paths::data_path(&d, "base-graphics"));
    }
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        let dirs = [
            "Documents/Sports Interactive",
            ".local/share/Sports Interactive",
            "Library/Application Support/Sports Interactive",
        ];
        for game in FM_GAMES {
            out.extend(dirs.map(|base| home.join(base).join(game).join("graphics")));
        }
        let tail = "pfx/drive_c/users/steamuser/Documents/Sports Interactive";
        for steam in [".local/share/Steam", ".steam/steam"] {
            if let Ok(es) = fs::read_dir(home.join(steam).join("steamapps/compatdata")) {
                for entry in es.flatten() {
                    let base = entry.path().join(tail);
                    out.extend(FM_GAMES.map(|game| base.join(game).join("graphics")));
                }
            }
        }
    }
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}
fn config_path() -> PathBuf {
    let base = xdg_dir("XDG_CONFIG_HOME", ".config").unwrap_or_else(|| PathBuf::from(".config"));
    fm_core::paths::config_path(&base, "graphics-folder")
}
pub fn configured_folder() -> Option<PathBuf> {
    let s = fs::read_to_string(config_path()).ok()?;
    (!s.trim().is_empty()).then(|| PathBuf::from(s.trim()))
}
pub fn save_folder(path: &Path) -> std::io::Result<()> {
    let cfg = config_path();
    if let Some(p) = cfg.parent() {
        fs::create_dir_all(p)?;
    }
    fs::write(cfg, path.to_string_lossy().as_bytes())
}
pub fn picture(path: Option<&Path>, name: &str, sz: f32, bg: Hsla, fg: Hsla) -> AnyElement {
    artwork(path, name, sz, bg, fg, ObjectFit::Cover, true)
}
pub fn crest(path: Option<&Path>, name: &str, sz: f32, bg: Hsla, fg: Hsla) -> AnyElement {
    artwork(path, name, sz, bg, fg, ObjectFit::Contain, false)
}
fn artwork(
    path: Option<&Path>,
    name: &str,
    sz: f32,
    bg: Hsla,
    fg: Hsla,
    fit: ObjectFit,
    round: bool,
) -> AnyElement {
    let lbl = initials(name);
    let Some(path) = path else {
        return placeholder(&lbl, sz, bg, fg);
    };
    let (l1, l2) = (lbl.clone(), lbl);
    let src = match sz {
        s if s <= 44.0 => thumb_for(path, 72),
        s if s <= 96.0 => thumb_for(path, 160),
        _ => path.to_path_buf(),
    };
    let el = img(src).w(px(sz)).h(px(sz)).flex_shrink_0();
    let el = el.object_fit(fit).when(round, |e| e.rounded_md());
    let el = el.with_loading(move || placeholder(&l1, sz, bg, fg));
    el.with_fallback(move || placeholder(&l2, sz, bg, fg))
        .into_any_element()
}
fn placeholder(label: &str, sz: f32, bg: Hsla, fg: Hsla) -> AnyElement {
    let a = div().w(px(sz)).h(px(sz)).flex_shrink_0().rounded_md();
    let b = a.flex().items_center().justify_center().bg(bg);
    b.text_color(fg)
        .text_xs()
        .child(label.to_owned())
        .into_any_element()
}
pub(crate) fn initials(name: &str) -> String {
    let mut it = name
        .split_whitespace()
        .filter_map(|p| p.chars().find(|c| c.is_alphanumeric()));
    let picks: Vec<char> = match (it.next(), it.last()) {
        (Some(a), Some(b)) => vec![a, b],
        _ => name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect(),
    };
    let out: String = picks
        .into_iter()
        .flat_map(char::to_uppercase)
        .take(2)
        .collect();
    if out.is_empty() { "?".into() } else { out }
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

    #[cfg(unix)]
    #[test]
    fn maps_linked_portraits_by_person_uid_with_or_without_an_extension() {
        let dir = env::temp_dir().join(format!("fm-scout-linked-art-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("real.png"), b"fixture").unwrap();
        std::os::unix::fs::symlink("real.png", dir.join("portrait.png")).unwrap();
        std::os::unix::fs::symlink("missing.png", dir.join("broken.png")).unwrap();
        fs::write(
            dir.join("config.xml"),
            r#"<list>
                <record from="portrait" to="graphics/pictures/person/17/portrait"/>
                <record from="portrait.png" to="graphics/pictures/person/18/portrait"/>
                <record from="broken" to="graphics/pictures/person/19/portrait"/>
            </list>"#,
        )
        .unwrap();
        let index = Graphics::from_roots(std::slice::from_ref(&dir));
        let portrait = dir.join("portrait.png");
        for uid in [17, 18] {
            assert_eq!(index.face(uid), Some(portrait.as_path()));
        }
        assert!(index.face(19).is_none());
        fs::remove_dir_all(dir).unwrap();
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
        image::RgbaImage::from_pixel(128, 256, image::Rgba([200, 40, 40, 255]))
            .save(&large)
            .unwrap();
        let replaced_thumb = thumb_for(&large, 72);
        assert_eq!(image_dimensions(&replaced_thumb), Some((36, 72)));
        fs::remove_file(&large).unwrap();
        assert_eq!(thumb_for(&large, 72), large);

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
