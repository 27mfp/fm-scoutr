//! Zero-copy `scoutr-art://` custom URI protocol and local FM graphics-pack indexer.
//!
//! Supported URIs (both Linux `scoutr-art://...` and Windows WebView2 `http://scoutr-art.localhost/...`):
//! - `scoutr-art://portrait/{unique_id}` (optional `?size=160`)
//! - `scoutr-art://club/{database_id}` (optional `?size=128`)
//! - `scoutr-art://comp/{database_id}`
//! - `scoutr-art://save-club/{club_uid}` (resolved via active snapshot/save `ArtworkIds`)

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};
use std::{env, fs, time::UNIX_EPOCH};

use tauri::Manager;
use tauri::http::{Request, Response, StatusCode, header};

use crate::domain::preferences::group_thousands;
use crate::state::AppState;

const EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "svg"];
const FM_GAMES: [&str; 3] = [
    "Football Manager 27",
    "Football Manager 2027",
    "Football Manager 26",
];

#[derive(Debug, Default)]
pub struct IdIndex(HashMap<i64, i64>);

impl IdIndex {
    pub fn new(rows: impl IntoIterator<Item = (i64, Option<i64>)>) -> Self {
        let mut forward = HashMap::new();
        let mut reverse = HashMap::new();
        let mut bad_uids = HashSet::new();
        let mut bad_ids = HashSet::new();
        for (uid, art) in rows {
            if !(0..i64::from(u32::MAX)).contains(&uid) {
                continue;
            }
            let Some(id) = art.filter(|&id| valid_art_id(id)) else {
                if forward.contains_key(&uid) {
                    bad_uids.insert(uid);
                }
                forward.entry(uid).or_insert(None);
                continue;
            };
            if let Some(old) = forward.insert(uid, Some(id))
                && old != Some(id)
            {
                bad_uids.insert(uid);
            }
            if reverse.insert(id, uid).is_some_and(|other| other != uid) {
                bad_ids.insert(id);
            }
        }
        Self(
            forward
                .into_iter()
                .filter_map(|(uid, id)| {
                    let id = id?;
                    (!bad_uids.contains(&uid) && !bad_ids.contains(&id)).then_some((uid, id))
                })
                .collect(),
        )
    }

    pub fn get(&self, uid: i64) -> Option<i64> {
        self.0.get(&uid).copied()
    }
}

fn valid_art_id(id: i64) -> bool {
    (1..i64::from(u32::MAX)).contains(&id)
}

#[derive(Debug, Default)]
pub struct ArtworkIds {
    pub clubs: IdIndex,
    pub competitions: IdIndex,
}

impl ArtworkIds {
    pub fn for_catalog(rows: &[fm_store::CatalogRow]) -> Self {
        Self {
            clubs: IdIndex::new(rows.iter().map(|row| (row.uid, row.unique_id))),
            competitions: IdIndex::default(),
        }
    }

    pub fn for_save(clubs: &[String], competitions: &[String]) -> Self {
        fn from_rows(rows: &[String], uid: &str, artwork_id: &str) -> IdIndex {
            IdIndex::new(rows.iter().filter_map(|row| {
                let v: serde_json::Value = serde_json::from_str(row).ok()?;
                Some((v[uid].as_i64()?, v[artwork_id].as_i64()))
            }))
        }
        Self {
            clubs: from_rows(clubs, "uid", "unique_id"),
            competitions: from_rows(competitions, "id", "database_id"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Extracted,
    Explicit,
    Generated,
}

#[derive(Debug)]
struct Portrait {
    source: Source,
    path: Option<PathBuf>,
}

impl Portrait {
    fn merge(&mut self, source: Source, path: PathBuf) {
        use Source::*;
        match (self.source, source) {
            (Extracted, Explicit) => {
                *self = Self {
                    source,
                    path: Some(path),
                }
            }
            (Explicit, Extracted) => (),
            (Generated, Extracted | Explicit) | (Extracted | Explicit, Generated) => {
                self.source = Generated;
                self.path = None;
            }
            _ => {
                if let Some(known) = &self.path
                    && known != &path
                    && fs::canonicalize(known)
                        .ok()
                        .zip(fs::canonicalize(path).ok())
                        .is_none_or(|(a, b)| a != b)
                {
                    self.path = None;
                }
            }
        }
    }
}

#[derive(Debug, Default)]
struct Pack {
    faces: HashMap<i64, Portrait>,
    clubs: HashMap<i64, (Option<u64>, PathBuf)>,
    club_icons: HashMap<i64, PathBuf>,
    competitions: HashMap<i64, (Option<u64>, PathBuf)>,
    flags: HashMap<i64, PathBuf>,
    roots: Vec<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct GraphicsIndex {
    pack: Arc<Pack>,
    catalog_ids: Arc<ArtworkIds>,
    save_ids: Arc<ArtworkIds>,
}

impl GraphicsIndex {
    pub fn scan(configured: Option<&Path>) -> Self {
        let mut gfx = Pack::default();
        let generated_base = xdg_dir("XDG_DATA_HOME", ".local/share")
            .map(|dir| fm_core::paths::data_path(&dir, "base-graphics"))
            .and_then(|path| path.canonicalize().ok());
        let mut scanned = HashSet::new();
        let mut configs = HashSet::new();
        for root in roots(configured).into_iter().filter(|r| r.is_dir()) {
            let root_real = root.canonicalize().ok();
            if !scanned.insert(root_real.as_deref().unwrap_or(&root).to_path_buf()) {
                continue;
            }
            gfx.roots.push(root.clone());
            let walk = walkdir::WalkDir::new(&root)
                .follow_links(false)
                .sort_by_file_name()
                .max_depth(16);
            for e in walk.into_iter().flatten() {
                if e.file_type().is_file()
                    && e.file_name().eq_ignore_ascii_case("config.xml")
                    && configs.insert(
                        e.path()
                            .canonicalize()
                            .unwrap_or_else(|_| e.path().to_path_buf()),
                    )
                    && let Ok(xml) = fs::read_to_string(e.path())
                {
                    let legacy_base = generated_base.as_ref().is_some_and(|base| {
                        root_real
                            .as_ref()
                            .zip(e.path().strip_prefix(&root).ok())
                            .is_some_and(|(real, sub)| real.join(sub).starts_with(base))
                    });
                    gfx.read_config(e.path().parent().unwrap_or(&root), &xml, legacy_base);
                }
            }
        }
        Self {
            pack: Arc::new(gfx),
            ..Self::default()
        }
    }

    pub fn set_catalog_ids(&mut self, ids: Arc<ArtworkIds>) {
        self.catalog_ids = ids;
    }

    pub fn set_save_ids(&mut self, ids: Arc<ArtworkIds>) {
        self.save_ids = ids;
    }

    pub fn face(&self, person_public_id: i64) -> Option<&Path> {
        self.pack.faces.get(&person_public_id)?.path.as_deref()
    }

    pub fn club_by_database_id(&self, db_id: i64) -> Option<&Path> {
        self.pack
            .clubs
            .get(&db_id)
            .map(|(_, p)| p.as_path())
            .or_else(|| self.pack.club_icons.get(&db_id).map(PathBuf::as_path))
    }

    pub fn competition_by_database_id(&self, db_id: i64) -> Option<&Path> {
        self.pack.competitions.get(&db_id).map(|(_, p)| p.as_path())
    }

    pub fn club_unique_id(&self, club_uid: i64) -> Option<i64> {
        self.save_ids
            .clubs
            .get(club_uid)
            .or_else(|| self.catalog_ids.clubs.get(club_uid))
    }

    pub fn has_face(&self, person_public_id: i64) -> bool {
        self.pack
            .faces
            .get(&person_public_id)
            .is_some_and(|p| p.path.is_some())
    }

    pub fn save_club(&self, club_uid: i64) -> Option<&Path> {
        let db_id = self.club_unique_id(club_uid)?;
        self.club_by_database_id(db_id)
    }

    pub fn counts(&self) -> (usize, usize, usize, usize) {
        let faces = self
            .pack
            .faces
            .values()
            .filter(|f| f.path.is_some())
            .count();
        let icons_only = self
            .pack
            .club_icons
            .keys()
            .filter(|id| !self.pack.clubs.contains_key(id))
            .count();
        (
            faces,
            self.pack.clubs.len() + icons_only,
            self.pack.competitions.len(),
            self.pack.flags.len(),
        )
    }

    pub fn root_paths(&self) -> Vec<String> {
        self.pack
            .roots
            .iter()
            .map(|p| p.display().to_string())
            .collect()
    }

    pub fn summary(&self) -> String {
        if self.pack.roots.is_empty() {
            return "No local graphics packs found".into();
        }
        let (f, c, comp, flags) = self.counts();
        if f == 0 && c == 0 && comp == 0 && flags == 0 {
            return "No faces or club logos mapped in these folders".into();
        }
        format!(
            "{} faces · {} club logos · {} competition logos · {} flags",
            group_thousands(f as i64),
            group_thousands(c as i64),
            group_thousands(comp as i64),
            group_thousands(flags as i64),
        )
    }
}

impl Pack {
    fn read_config(&mut self, dir: &Path, xml: &str, legacy_base: bool) {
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
            if legacy_base && matches!(k, MappingKind::Club | MappingKind::ClubIcon) {
                continue;
            }
            match k {
                MappingKind::Person | MappingKind::GeneratedPerson => {
                    let source = if matches!(k, MappingKind::GeneratedPerson) {
                        Source::Generated
                    } else if legacy_base {
                        Source::Extracted
                    } else {
                        Source::Explicit
                    };
                    match self.faces.entry(uid) {
                        Entry::Vacant(slot) => {
                            slot.insert(Portrait {
                                source,
                                path: Some(img),
                            });
                        }
                        Entry::Occupied(mut slot) => slot.get_mut().merge(source, img),
                    }
                }
                MappingKind::ClubIcon => {
                    self.club_icons.entry(uid).or_insert(img);
                }
                MappingKind::NationFlag => {
                    self.flags.entry(uid).or_insert(img);
                }
                MappingKind::Club | MappingKind::Competition => {
                    let logos = if matches!(k, MappingKind::Club) {
                        &mut self.clubs
                    } else {
                        &mut self.competitions
                    };
                    match logos.entry(uid) {
                        Entry::Vacant(s) => {
                            s.insert((None, img));
                        }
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
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum MappingKind {
    Person,
    GeneratedPerson,
    Club,
    ClubIcon,
    Competition,
    NationFlag,
}

fn parse_record(
    dir: &Path,
    rec: roxmltree::Node<'_, '_>,
    files: Option<&HashSet<OsString>>,
) -> Option<(MappingKind, i64, PathBuf)> {
    let (k, u) = parse_destination(rec.attribute("to")?)?;
    let uid = u.parse::<i64>().ok().filter(|&n| valid_art_id(n))?;
    let img = image_path_cached(dir, rec.attribute("from")?, files)?;
    Some((k, uid, img))
}

fn parse_destination(dst: &str) -> Option<(MappingKind, &str)> {
    let path = dst
        .trim_start_matches('/')
        .strip_prefix("graphics/pictures/")?;
    let mut parts = path.split('/');
    let (kind, id, art) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    match (kind, art) {
        ("person", "portrait") => Some(match id.strip_prefix("r-") {
            Some(person) => (MappingKind::GeneratedPerson, person),
            None => (MappingKind::Person, id),
        }),
        ("club", "logo") => Some((MappingKind::Club, id)),
        ("club", "icon") => Some((MappingKind::ClubIcon, id)),
        ("comp", "logo" | "icon") => Some((MappingKind::Competition, id)),
        ("nation", "flag" | "icon") => Some((MappingKind::NationFlag, id)),
        _ => None,
    }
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

pub fn clear_thumb_mem_cache() {
    if let Some(cache) = THUMB_CACHE.get()
        && let Ok(mut guard) = cache.lock()
    {
        guard.clear();
    }
}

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
    xdg_dir("XDG_CACHE_HOME", ".cache")
        .unwrap_or_else(env::temp_dir)
        .join("fm-scoutr/thumbs")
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
        && (p == path || p.is_file())
    {
        return p.clone();
    }
    let hash = thumb_hash_hex(path, size, mtime, target_px);
    let pid = std::process::id();
    let dir = thumb_cache_dir();
    let dst = dir.join(format!("{hash}.png"));
    if dst.is_file() && open_img(&dst).is_some_and(|reader| reader.decode().is_ok()) {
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
    if single && let Some(fs_set) = files {
        if sup(rel) && fs_set.contains(first) {
            return Some(dir.join(first));
        }
        let stem = Path::new(first);
        return EXTS
            .iter()
            .map(|e| stem.with_extension(e))
            .find(|c| fs_set.contains(c.as_os_str()))
            .map(|c| dir.join(c));
    }
    let stem = dir.join(rel);
    if sup(&stem) && stem.is_file() {
        return Some(stem);
    }
    EXTS.iter()
        .map(|e| stem.with_extension(e))
        .find(|c| c.is_file())
}

pub fn roots(configured: Option<&Path>) -> Vec<PathBuf> {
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

fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn not_found() -> Response<Vec<u8>> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CACHE_CONTROL, "public, max-age=60")
        .body(Vec::new())
        .expect("404 response")
}

/// Parse `(kind, id, size)` across:
/// - Linux `scoutr-art://portrait/123`, `scoutr-art://localhost/person/123`
/// - Windows WebView2 `http://scoutr-art.localhost/portrait/123`
fn parse_art_uri(uri: &tauri::http::Uri) -> Option<(String, i64, u32)> {
    let host = uri.host().unwrap_or("");
    let path = uri.path().trim_matches('/');
    let (kind, id_str) = if host.is_empty()
        || host.eq_ignore_ascii_case("localhost")
        || host.eq_ignore_ascii_case("scoutr-art.localhost")
    {
        let mut segs = path.split('/').filter(|s| !s.is_empty());
        (segs.next()?.to_ascii_lowercase(), segs.next()?)
    } else {
        (host.to_ascii_lowercase(), path.split('/').next()?)
    };
    let id = id_str.parse::<i64>().ok()?;
    let default_px = match kind.as_str() {
        "portrait" | "person" => 160,
        _ => 128,
    };
    let size = uri
        .query()
        .and_then(|q| {
            q.split('&')
                .filter_map(|kv| kv.split_once('='))
                .find(|&(k, _)| k == "size")
                .and_then(|(_, v)| v.parse::<u32>().ok())
        })
        .unwrap_or(default_px)
        .clamp(0, 512);
    Some((kind, id, size))
}

/// Tauri v2 custom URI scheme handler for `scoutr-art://`.
pub fn handle_uri_scheme(
    ctx: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let Some((kind, id, target_px)) = parse_art_uri(request.uri()) else {
        return not_found();
    };
    let state = ctx.app_handle().state::<AppState>();
    let source_path = {
        let gfx = state.graphics.read().unwrap_or_else(|e| e.into_inner());
        match kind.as_str() {
            "portrait" | "person" => gfx.face(id).map(Path::to_path_buf),
            "club" => gfx.club_by_database_id(id).map(Path::to_path_buf),
            "comp" | "competition" => gfx.competition_by_database_id(id).map(Path::to_path_buf),
            "save-club" => gfx.save_club(id).map(Path::to_path_buf),
            _ => None,
        }
    };
    let Some(path) = source_path else {
        return not_found();
    };
    let served = thumb_for(&path, target_px);
    let Ok(bytes) = fs::read(&served) else {
        return not_found();
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime_for(&served))
        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
        .header("Access-Control-Allow-Origin", "*")
        .body(bytes)
        .unwrap_or_else(|_| not_found())
}
