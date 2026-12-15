//! Optional local Football Manager artwork indexed by `config.xml`, with cached thumbnails.

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Arc, Mutex, OnceLock,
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

/// A save or snapshot's one-to-one join from its record IDs to public artwork IDs.
/// The layers must never be swapped: another club can have the same number as this
/// snapshot's record UID. Missing/conflicting forward and reverse claims stay blank.
#[derive(Debug, Default)]
pub(crate) struct ArtworkIds {
    clubs: IdIndex,
    competitions: IdIndex,
}

#[derive(Debug, Default)]
pub(crate) struct IdIndex(HashMap<i64, i64>);

impl IdIndex {
    pub(crate) fn new(rows: impl IntoIterator<Item = (i64, Option<i64>)>) -> Self {
        let mut forward = HashMap::new();
        let mut reverse = HashMap::new();
        let mut bad_uids = HashSet::new();
        let mut bad_ids = HashSet::new();
        for (uid, art) in rows {
            if !(0..i64::from(u32::MAX)).contains(&uid) {
                continue;
            }
            let Some(id) = art.filter(|&id| valid_art_id(id)) else {
                // A missing second claim cannot turn a duplicated record into the same row.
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

    pub(crate) fn get(&self, uid: i64) -> Option<i64> {
        self.0.get(&uid).copied()
    }
}

fn valid_art_id(id: i64) -> bool {
    (1..i64::from(u32::MAX)).contains(&id)
}

impl ArtworkIds {
    pub(crate) fn for_catalog(rows: &[fm_store::CatalogRow]) -> Self {
        Self {
            clubs: IdIndex::new(rows.iter().map(|row| (row.uid, row.unique_id))),
            competitions: IdIndex::default(),
        }
    }

    pub(crate) fn for_save(clubs: &[String], competitions: &[String]) -> Self {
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

#[derive(Debug, Clone, Default)]
pub struct Graphics {
    pack: Arc<Pack>,
    catalog: Arc<ArtworkIds>,
}

// Only the app's own name-matched legacy exports are a fallback. An explicit
// portrait may supersede them, but two equal-authority sources stay ambiguous.
// Never let an r- mapping supersede a real-person claim with the same digits.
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

impl Graphics {
    pub(super) fn with_catalog(&self, ids: Arc<ArtworkIds>) -> Self {
        Self {
            pack: self.pack.clone(),
            catalog: ids,
        }
    }

    pub(super) fn catalog(&self) -> Arc<ArtworkIds> {
        self.catalog.clone()
    }

    pub fn face(&self, person_public_id: i64) -> Option<&Path> {
        self.pack.faces.get(&person_public_id)?.path.as_deref()
    }

    pub fn player_portrait(&self, player: &PlayerRow) -> Option<&Path> {
        self.face(player.unique_id?)
    }

    pub(crate) fn club_by_database_id(&self, database_id: i64) -> Option<&Path> {
        self.pack
            .clubs
            .get(&database_id)
            .map(|(_, p)| p.as_path())
            .or_else(|| self.pack.club_icons.get(&database_id).map(PathBuf::as_path))
    }

    pub fn club(&self, club_uid: i64) -> Option<&Path> {
        self.save_club(&self.catalog, club_uid)
    }

    pub fn club_icon(&self, club_uid: i64) -> Option<&Path> {
        let id = self.catalog.clubs.get(club_uid)?;
        self.pack
            .club_icons
            .get(&id)
            .map(PathBuf::as_path)
            .or_else(|| self.club_by_database_id(id))
    }

    /// Prefer the small icon, but if GPUI cannot decode it, try only the
    /// same public club's full-size logo. Never guess from the raw row UID.
    pub(crate) fn table_crest(
        &self,
        uid: Option<i64>,
        name: &str,
        sz: f32,
        bg: Hsla,
        fg: Hsla,
    ) -> AnyElement {
        let icon = uid.and_then(|id| self.club_icon(id));
        let logo = uid
            .and_then(|id| self.club(id))
            .filter(|&p| Some(p) != icon);
        artwork(icon, name, sz, bg, fg, logo, false)
    }

    pub(crate) fn save_club(&self, ids: &ArtworkIds, club_uid: i64) -> Option<&Path> {
        self.club_by_database_id(ids.clubs.get(club_uid)?)
    }

    pub(crate) fn save_competition(&self, ids: &ArtworkIds, competition_id: i64) -> Option<&Path> {
        self.pack
            .competitions
            .get(&ids.competitions.get(competition_id)?)
            .map(|(_, p)| p.as_path())
    }

    #[cfg(test)]
    fn nation_flag(&self, nation_database_id: i64) -> Option<&Path> {
        self.pack
            .flags
            .get(&nation_database_id)
            .map(PathBuf::as_path)
    }

    /// An opt-in probe for an exact snapshot join; never log people or paths.
    pub(crate) fn audit_clubs(&self) {
        let Ok(input) = env::var("FM_SCOUTR_GRAPHICS_AUDIT") else {
            return;
        };
        for uid in input
            .split(',')
            .filter_map(|s| s.trim().parse::<u32>().ok())
            .take(10)
        {
            let id = self.catalog.clubs.get(i64::from(uid));
            let icon = id.is_some_and(|id| self.pack.club_icons.contains_key(&id));
            let logo = id.is_some_and(|id| self.pack.clubs.contains_key(&id));
            println!(
                "fm-scoutr: graphics audit club uid={uid} public={id:?} icon={icon} logo={logo}"
            );
        }
    }

    pub fn summary(&self) -> String {
        if self.pack.roots.is_empty() {
            return "No local graphics packs found".into();
        }
        if self.pack.faces.is_empty()
            && self.pack.clubs.is_empty()
            && self.pack.club_icons.is_empty()
            && self.pack.competitions.is_empty()
            && self.pack.flags.is_empty()
        {
            return "No faces or club logos mapped in these folders".into();
        }
        let g = crate::preferences::group_thousands;
        let n_faces = self
            .pack
            .faces
            .values()
            .filter(|face| face.path.is_some())
            .count();
        let icons_only = self
            .pack
            .club_icons
            .keys()
            .filter(|id| !self.pack.clubs.contains_key(id))
            .count();
        let (f, c, comp, flags) = (
            g(n_faces as i64),
            g((self.pack.clubs.len() + icons_only) as i64),
            g(self.pack.competitions.len() as i64),
            g(self.pack.flags.len() as i64),
        );
        format!("{f} faces · {c} club logos · {comp} competition logos · {flags} flags")
    }
    pub fn scan(configured: Option<&Path>) -> Self {
        Self::from_roots(&roots(configured))
    }
    pub(crate) fn from_roots(roots: &[PathBuf]) -> Self {
        let mut gfx = Pack::default();
        let generated_base = xdg_dir("XDG_DATA_HOME", ".local/share")
            .map(|dir| fm_core::paths::data_path(&dir, "base-graphics"))
            .and_then(|path| path.canonicalize().ok());
        // Steam's two Linux roots commonly alias the same Proton prefix. A
        // configured child plus an auto-discovered parent can also overlap.
        let mut scanned = HashSet::new();
        let mut configs = HashSet::new();
        for root in roots.iter().filter(|r| r.is_dir()) {
            let root_real = root.canonicalize().ok();
            if !scanned.insert(root_real.as_deref().unwrap_or(root).to_path_buf()) {
                continue;
            }
            gfx.roots.push(root.to_path_buf());
            // The old Scoutr extractor wrote club *row UIDs* into config.xml.
            // Those cannot be joined to a database ID, even when the integers agree.
            let walk = walkdir::WalkDir::new(root)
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
                            .zip(e.path().strip_prefix(root).ok())
                            .is_some_and(|(real, sub)| real.join(sub).starts_with(base))
                    });
                    gfx.read_config(e.path().parent().unwrap_or(root), &xml, legacy_base);
                }
            }
        }
        Self {
            pack: Arc::new(gfx),
            ..Self::default()
        }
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
        && (p == path || p.is_file())
    {
        return p.clone();
    }
    let hash = thumb_hash_hex(path, size, mtime, target_px);
    let pid = std::process::id();
    let dir = thumb_cache_dir();
    let dst = dir.join(format!("{hash}.png"));
    // A previous run or external cache cleanup may have truncated a file.
    // Validate only on a cold lookup, not on every row redraw.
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
// GPUI retains failed loads, too. Invalidate only the paths this UI actually
// requested, not hundreds of thousands of pack entries, on a fresh scan.
thread_local! {
    static DRAWN: std::cell::RefCell<HashSet<PathBuf>> = Default::default();
}

pub(crate) fn release_drawn(cx: &mut gpui::App) {
    for path in DRAWN.take() {
        gpui::ImageSource::from(path).remove_asset(cx);
    }
    if let Some(cache) = THUMB_CACHE.get()
        && let Ok(mut cache) = cache.lock()
    {
        cache.clear();
    }
}

pub fn picture(path: Option<&Path>, name: &str, sz: f32, bg: Hsla, fg: Hsla) -> AnyElement {
    artwork(path, name, sz, bg, fg, None, true)
}
pub fn crest(path: Option<&Path>, name: &str, sz: f32, bg: Hsla, fg: Hsla) -> AnyElement {
    artwork(path, name, sz, bg, fg, None, false)
}
fn artwork(
    path: Option<&Path>,
    name: &str,
    sz: f32,
    bg: Hsla,
    fg: Hsla,
    alternate: Option<&Path>,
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
    DRAWN.with_borrow_mut(|paths| {
        if !paths.contains(&src) {
            paths.insert(src.clone());
        }
    });
    let el = img(src).w(px(sz)).h(px(sz)).flex_shrink_0();
    let fit = if round {
        ObjectFit::Cover
    } else {
        ObjectFit::Contain
    };
    let alternate = alternate.map(Path::to_path_buf);
    let el = el.object_fit(fit).when(round, |e| e.rounded_md());
    let el = el.with_loading(move || placeholder(&l1, sz, bg, fg));
    el.with_fallback(move || {
        if let Some(path) = alternate.as_deref() {
            crest(Some(path), &l2, sz, bg, fg)
        } else {
            placeholder(&l2, sz, bg, fg)
        }
    })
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
        assert!(
            index
                .club_by_database_id(1487)
                .unwrap()
                .ends_with("crest.webp")
        );
        assert!(index.club_icon(1487).is_none());
        assert!(index.face(99).is_none());
        assert!(index.club(5).is_none());
        assert!(index.club(7).is_none());
        assert!(
            index
                .club_by_database_id(7)
                .unwrap()
                .ends_with("small_icon.png")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resolves_only_exact_one_to_one_save_and_editor_ids() {
        let clubs = [
            r#"{"uid":40,"unique_id":400}"#.into(),
            r#"{"uid":0,"unique_id":20}"#.into(),
            r#"{"uid":4,"unique_id":null}"#.into(),
            r#"{"uid":7,"unique_id":70}"#.into(),
            r#"{"uid":8,"unique_id":70}"#.into(),
            r#"{"uid":7,"unique_id":71}"#.into(),
            r#"{"uid":9,"unique_id":4294967295}"#.into(),
        ];
        let comp = [r#"{"id":40,"database_id":140}"#.into()];
        let ids = ArtworkIds::for_save(&clubs, &comp);
        assert_eq!(ids.clubs.get(40), Some(400));
        assert_eq!(ids.clubs.get(0), Some(20));
        assert_eq!(ids.competitions.get(40), Some(140));
        for id in [4, 7, 8, 9, 400] {
            assert_eq!(ids.clubs.get(id), None);
        }
    }

    #[test]
    fn keeps_paths_separate_and_does_not_guess_a_crest_or_ambiguous_face() {
        let dir = env::temp_dir().join(format!("fm-scout-identity-art-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for p in [
            "placeholder.png",
            "left.png",
            "right.png",
            "correct.png",
            "cup.png",
            "flag.png",
        ] {
            fs::write(dir.join(p), b"synthetic mapping fixture").unwrap();
        }
        fs::write(
            dir.join("config.xml"),
            r#"<list>
            <record from="left" to="graphics/pictures/person/60/portrait"/>
            <record from="right" to="graphics/pictures/person/r-60/portrait"/>
            <record from="placeholder" to="graphics/pictures/club/40/logo"/>
            <record from="correct" to="graphics/pictures/club/400/icon"/>
            <record from="cup" to="graphics/pictures/comp/400/logo"/>
            <record from="flag" to="graphics/pictures/nation/400/flag"/>
        </list>"#,
        )
        .unwrap();
        let index = Graphics::from_roots(std::slice::from_ref(&dir));
        let ids = ArtworkIds::for_save(
            &[r#"{"uid":40,"unique_id":400}"#.into()],
            &[r#"{"id":40,"database_id":400}"#.into()],
        );
        let index = index.with_catalog(Arc::new(ids));
        assert!(index.face(60).is_none());
        assert!(index.club(40).unwrap().ends_with("correct.png"));
        assert!(index.club(400).is_none());
        assert!(
            index
                .save_competition(&index.catalog, 40)
                .unwrap()
                .ends_with("cup.png")
        );
        assert!(index.nation_flag(400).unwrap().ends_with("flag.png"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_builtin_exports_cannot_masquerade_row_uids_as_database_ids() {
        let dir = env::temp_dir().join(format!("fm-scout-legacy-art-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("fixture.png"), b"synthetic mapping fixture").unwrap();
        let xml = r#"<list>
            <record from="fixture" to="graphics/pictures/club/7/logo"/>
            <record from="fixture" to="graphics/pictures/person/17/portrait"/>
        </list>"#;
        let mut pack = Pack::default();
        pack.read_config(&dir, xml, true);
        assert!(pack.clubs.is_empty());
        assert!(pack.faces[&17].path.is_some());
        fs::remove_dir_all(dir).unwrap();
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
            index
                .club_by_database_id(1487)
                .unwrap()
                .ends_with("large/crest.png"),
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
        fs::remove_file(&replaced_thumb).unwrap();
        assert!(thumb_for(&large, 72).is_file());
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

    #[cfg(unix)]
    #[test]
    fn aliased_steam_roots_are_scanned_once() {
        let dir = env::temp_dir().join(format!("fm-scout-graphics-alias-{}", std::process::id()));
        fs::create_dir_all(dir.join("real")).unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("alias")).unwrap();
        let g = Graphics::from_roots(&[dir.join("real"), dir.join("alias")]);
        assert_eq!(g.pack.roots.len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn explicit_portrait_beats_extracted_fallback_but_not_another_explicit_portrait() {
        let dir =
            env::temp_dir().join(format!("fm-scout-graphics-priority-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for path in ["legacy.png", "df11.png", "different.png"] {
            fs::write(dir.join(path), b"mapping fixture").unwrap();
        }
        let xml = |from: &str| {
            format!(
                r#"<list><record from="{from}" to="graphics/pictures/person/17/portrait"/></list>"#
            )
        };
        for first in [true, false] {
            let mut pack = Pack::default();
            for legacy in [first, !first] {
                pack.read_config(&dir, &xml(if legacy { "legacy" } else { "df11" }), legacy);
            }
            assert_eq!(pack.faces[&17].path, Some(dir.join("df11.png")));
            pack.read_config(&dir, &xml("different"), false);
            pack.read_config(&dir, &xml("legacy"), true);
            assert!(pack.faces[&17].path.is_none());
        }
        fs::remove_dir_all(dir).unwrap();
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
