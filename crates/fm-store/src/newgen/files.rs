//! Only config.xml in the host-selected dedicated NewGen pack is managed.
//! Unknown XML, external edits and symlinks are refused, not 'fixed'.
use super::*;
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::PathBuf;

pub(super) fn root(path: &Path) -> Result<PathBuf> {
    if !super::discovery::no_link_path(path)? {
        return Err("select an absolute, non-symlink dedicated NewGen folder".into());
    }
    let path = path.canonicalize()?;
    if path.parent().is_none()
        || path.file_name().and_then(|n| n.to_str()).is_none_or(|s| {
            let name = s.to_ascii_lowercase();
            name == "graphics" || name.contains("df11")
        })
    {
        return Err("select only a dedicated NewGen subfolder; never graphics or DF11".into());
    }
    Ok(path)
}

pub(super) fn small_file(path: &Path, max: u64) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    if !meta.file_type().is_file() || meta.len() > max {
        return Err("not a bounded regular file".into());
    }
    let mut data = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut data)?;
    if data.len() as u64 > max {
        return Err("file grew during read".into());
    }
    Ok(data)
}

fn safe_relative(s: &str) -> bool {
    !s.is_empty()
        && s.split('/').all(|c| {
            !c.is_empty()
                && c != "."
                && c != ".."
                && !c.starts_with('.')
                && !c.ends_with(['.', ' '])
                && !c
                    .chars()
                    .any(|b| b.is_control() || "<>:&\"'\\|?*".contains(b))
        })
}

fn png_digest(root: &Path, rel: &str) -> Result<String> {
    if !safe_relative(rel) || !rel.ends_with(".png") {
        return Err("invalid PNG reference".into());
    }
    let mut p = root.to_owned();
    for piece in rel.split('/') {
        p.push(piece);
        if p.symlink_metadata()?.file_type().is_symlink() {
            return Err("symlink in graphics pack".into());
        }
    }
    let bytes = small_file(&p, 16 * 1024 * 1024)?;
    let mut decoder = png::Decoder::new(BufReader::new(std::io::Cursor::new(&bytes)));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    if info.width > 2048 || info.height > 2048 || info.animation_control.is_some() {
        return Err("unsupported image size or animated PNG".into());
    }
    let mut buffer = vec![0; reader.output_buffer_size().ok_or("PNG too large")?];
    let frame = reader.next_frame(&mut buffer)?;
    reader.finish()?;
    // Hash the decoded picture, not the filename or compression metadata.
    let mut sha = Sha256::new();
    sha.update(frame.width.to_be_bytes());
    sha.update(frame.height.to_be_bytes());
    for px in buffer[..frame.buffer_size()].chunks_exact(frame.color_type.samples()) {
        match px {
            [v] => sha.update([*v, *v, *v, 255]),
            [v, a] => sha.update([*v, *v, *v, *a]),
            [r, g, b] => sha.update([*r, *g, *b, 255]),
            [_, _, _, _] => sha.update(px),
            _ => return Err("unsupported PNG colour".into()),
        }
    }
    Ok(format!("{:x}", sha.finalize()))
}

pub(super) fn inventory(root: &Path, flat: Option<&str>) -> Result<BTreeMap<String, Image>> {
    // An apparent PNG may also have an excluded sidecar's name via a hard link.
    #[cfg(unix)]
    if !super::discovery::extras_are_inert(root)? {
        return Err("linked or non-regular NewGen pack extra; pack preserved".into());
    }
    let mut paths = vec![(root.to_owned(), 0)];
    let mut faces = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut names = BTreeSet::new();
    while let Some((dir, depth)) = paths.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let ty = entry.file_type()?;
            if ty.is_symlink() {
                return Err("symlink in graphics pack".into());
            }
            let path = entry.path();
            let rel = path
                .strip_prefix(root)?
                .to_str()
                .ok_or("non-UTF8 PNG path")?
                .replace(std::path::MAIN_SEPARATOR, "/");
            if ty.is_dir() {
                if depth >= 12 {
                    return Err("pack nested too deeply".into());
                }
                paths.push((path, depth + 1));
                continue;
            }
            if entry.file_name().eq_ignore_ascii_case("config.xml") && rel != "config.xml" {
                return Err("nested or case-conflicting graphics configuration".into());
            }
            if !rel.to_ascii_lowercase().ends_with(".png") {
                continue;
            }
            if !names.insert(rel.to_lowercase()) {
                return Err("duplicate path ignoring case".into());
            }
            let pool = match rel.split_once('/') {
                Some((s, _)) if ["male", "female"].contains(&s) => Some(s),
                _ => flat,
            }
            .filter(|s| matches!(*s, "male" | "female"))
            .ok_or("declare pack_sex or separate male/ and female/ pools")?;
            let digest = png_digest(root, &rel)?;
            if !seen.insert(digest.clone()) {
                return Err(format!("duplicate portrait: {rel}").into());
            }
            faces.insert(
                rel.clone(),
                Image {
                    sex: pool.into(),
                    digest,
                },
            );
        }
    }
    if faces.is_empty() {
        return Err("no .png files in this pack".into());
    }
    Ok(faces)
}

fn document(
    root: &Path,
    records: &BTreeMap<u32, &Assignment>,
    players: &Players,
) -> Result<Vec<u8>> {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<record>\n<boolean id=\"preload\" value=\"false\"/>\n<boolean id=\"amap\" value=\"false\"/>\n<list id=\"maps\">\n",
    );
    for (&id, a) in records {
        if png_digest(root, &a.face)? != a.digest {
            return Err("PNG changed since import".into());
        }
        let stem = a.face.strip_suffix(".png").ok_or("invalid file name")?;
        // A digest, not a player's private personal fields. Prevent restoring a
        // former person's portrait onto a recycled ID.
        xml.push_str(&format!("<!-- {} {} -->\n<record from=\"{}\" to=\"graphics/pictures/person/r-{id}/portrait\"/>\n",players[&id].identity,a.digest,stem));
    }
    xml.push_str("</list>\n</record>\n");
    if xml.len() > 64 * 1024 * 1024 {
        return Err("generated XML too large".into());
    }
    Ok(xml.into_bytes())
}

fn validate_restore(old: &[u8], root: &Path, players: &Players) -> Result<()> {
    let doc = roxmltree::Document::parse(std::str::from_utf8(old)?)?;
    let mut seen = BTreeSet::new();
    for node in doc
        .descendants()
        .filter(|n| n.has_tag_name("record") && n != &doc.root_element())
    {
        let id: u32 = node
            .attribute("to")
            .and_then(|s| s.strip_prefix("graphics/pictures/person/r-"))
            .and_then(|s| s.strip_suffix("/portrait"))
            .ok_or("foreign target")?
            .parse()?;
        let person = players
            .get(&id)
            .ok_or("backup contains person not in this roster")?;
        let face = format!("{}.png", node.attribute("from").ok_or("missing source")?);
        let digest = png_digest(root, &face)?;
        let marker = format!(" {} {} ", person.identity, digest);
        if !seen.insert(id)
            || node
                .prev_siblings()
                .skip(1)
                .find(|n| !n.is_text())
                .filter(|n| n.is_comment())
                .and_then(|n| n.text())
                != Some(marker.as_str())
        {
            return Err("backup person or image no longer matches".into());
        }
    }
    if seen.is_empty() {
        return Err("empty backup".into());
    }
    Ok(())
}

pub(super) fn atomic(root: &Path, dest: &Path, bytes: &[u8], create: bool) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(root)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    if create {
        file.persist_noclobber(dest)?;
    } else {
        file.persist(dest)?;
    }
    #[cfg(unix)]
    File::open(root)?.sync_all()?;
    Ok(())
}

pub(super) fn existing(path: &Path) -> Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Ok(_) => Ok(Some(small_file(path, 64 * 1024 * 1024)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn publish(
    tx: &rusqlite::Connection,
    root: &Path,
    owner: &str,
    records: &BTreeMap<u32, &Assignment>,
    players: &Players,
    action: Action<'_>,
    apply: bool,
) -> Result<Value> {
    let dest = root.join("config.xml");
    let key = root.to_str().ok_or("invalid root")?;
    let active: Option<(String, String, Option<String>)> = tx
        .query_row(
            "SELECT owner,digest,backup FROM scoutr_active_config WHERE root=?",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    // Check before reading any active XML, backup or assigned PNG, even
    // after first sync: a sidecar might alias any one of these files.
    #[cfg(unix)]
    if !super::discovery::extras_are_inert(root)? {
        return Err("linked or non-regular NewGen pack extra; config.xml preserved".into());
    }
    let current = existing(&dest)?;
    let current_hash = current.as_deref().map(hash);
    let adopt_empty = active.is_none()
        && matches!(action, Action::Sync { .. } | Action::Preview)
        && current
            .as_deref()
            .is_some_and(super::discovery::empty_template)
        && super::discovery::adoptable(root)?;
    if !adopt_empty && active.as_ref().map(|(_, digest, _)| digest) != current_hash.as_ref() {
        return Err("config.xml is unmanaged, missing or externally edited; preserved".into());
    }
    let switch = active.as_ref().is_some_and(|(o, _, _)| o != owner);
    if switch && !matches!(action, Action::Sync { activate: true } | Action::Preview) {
        return Err("a different career is active; confirm activate=true to switch".into());
    }
    let path_for = |digest: &str| -> Result<PathBuf> {
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid backup hash".into());
        }
        Ok(root.join(format!("scoutr-{digest}.bak")))
    };
    let next = if action == Action::Restore {
        let wanted = active
            .as_ref()
            .and_then(|(_, _, b)| b.as_deref())
            .ok_or("no same-career backup")?;
        let bytes = small_file(&path_for(wanted)?, 64 * 1024 * 1024)?;
        if hash(&bytes) != wanted {
            return Err("backup changed".into());
        }
        if !super::discovery::empty_template(&bytes) {
            validate_restore(&bytes, root, players)?;
        }
        bytes
    } else {
        document(root, records, players)?
    };
    let digest = hash(&next);
    let changed = current.as_ref() != Some(&next) || switch;
    if apply && changed {
        if let (Some(bytes), Some(old)) = (&current, &current_hash) {
            let path = path_for(old)?;
            match existing(&path)? {
                None => atomic(root, &path, bytes, true)?,
                Some(b) if b == *bytes => {}
                _ => return Err("backup changed".into()),
            }
        }
        let backup = if switch { None } else { current_hash.as_ref() };
        tx.execute("INSERT INTO scoutr_active_config(root,owner,digest,backup) VALUES(?,?,?,?) ON CONFLICT(root) DO UPDATE SET owner=excluded.owner,digest=excluded.digest,backup=excluded.backup",params![key,owner,digest,backup])?;
        if existing(&dest)? != current {
            return Err("config.xml changed while planning".into());
        }
        atomic(root, &dest, &next, current.is_none())?;
    }
    Ok(
        json!({"would_change":changed,"switch_career":switch,"sha256":digest,
        "backup":current_hash,"adopt_empty_template":adopt_empty}),
    )
}

/// Optional one-time import from an offline copy, never directly from the
/// active config. Every target must already be in this snapshot's verified set.
pub(super) fn seed_overrides(root: &Path, state: &mut State, players: &Players) -> Result<usize> {
    let source = small_file(&root.join("manual-config.xml.txt"), 16 * 1024 * 1024)?;
    let doc = roxmltree::Document::parse(std::str::from_utf8(&source)?)?;
    let mut ids = BTreeSet::new();
    let mut portraits = BTreeSet::new();
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && (n.has_attribute("from") || n.has_attribute("to")))
    {
        if !n.has_tag_name("record") {
            return Err("unknown legacy entry".into());
        }
        let uid: u32 = n
            .attribute("to")
            .and_then(|v| v.strip_prefix("graphics/pictures/person/r-"))
            .and_then(|v| v.strip_suffix("/portrait"))
            .ok_or("not a NewGen portrait target")?
            .parse()?;
        let p = players.get(&uid).ok_or("unverified legacy target")?;
        let file = format!("{}.png", n.attribute("from").ok_or("missing legacy face")?);
        let img = state.images.get(&file).ok_or("legacy image missing")?;
        if img.sex != p.sex || !ids.insert(uid) || !portraits.insert(img.digest.clone()) {
            return Err("duplicate or mismatched legacy reference".into());
        }
        state.bindings.insert(
            p.identity.clone(),
            Assignment {
                face: file,
                digest: img.digest.clone(),
                manual: true,
            },
        );
    }
    if ids.is_empty() {
        return Err("no legacy records".into());
    }
    Ok(ids.len())
}
