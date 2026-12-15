//! Deliberately narrow candidate detection for an unmodified flat NewGen pack.
//! Finding one does not authenticate its images, identify any person, or authorise a write.
use super::{Result, files};
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

const MAX_ROOTS: usize = 256;
const MAX_ENTRIES: usize = 60_000;
// TCM and other graphics packs can have more individual files than the
// entire discovery budget. Bound those directory entries separately; never
// open them or let their count widen the budget for directories or candidates.
const MAX_UNRELATED_FILES: usize = 1_000_000;
const MAX_DEPTH: usize = 6;
const MAX_TEMPLATE: u64 = 64 * 1024;
const MAX_PNG_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiscoveredPack {
    pub path: PathBuf,
    pub images: usize,
}

fn compact(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn forbidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            let n = compact(name);
            [
                "df11",
                "realplayers",
                "realphotos",
                "licensedphotos",
                "cutout",
                "sortitoutsi",
            ]
            .iter()
            .any(|label| n.contains(label))
        })
}

/// Check every component of the host-selected path, not only its final entry.
pub(super) fn no_link_path(path: &Path) -> Result<bool> {
    if !path.is_absolute()
        || path.components().any(|p| matches!(p, Component::ParentDir))
        || path.ancestors().any(forbidden)
    {
        return Ok(false);
    }
    let parts: Vec<_> = path.ancestors().collect();
    for ancestor in parts.into_iter().rev() {
        match ancestor.symlink_metadata() {
            Ok(meta) if !meta.file_type().is_dir() => return Ok(false),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
    }
    Ok(true)
}

fn clearly_named(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            let n = compact(name);
            ["newgen", "newgan", "ngregens", "regens", "scoutrnewgen"]
                .iter()
                .any(|prefix| n.starts_with(prefix))
        })
}

fn image_name(name: &str) -> bool {
    let digits = name.strip_prefix('a').and_then(|s| s.strip_suffix(".png"));
    digits.is_some_and(|s| {
        (3..=6).contains(&s.len())
            && s.bytes().all(|b| b.is_ascii_digit())
            && s.bytes().any(|b| b != b'0')
    })
}

/// Only an empty file or an empty standard FM maps document. Comments and
/// whitespace carry no mappings; unknown attributes, nodes and DTDs are refused.
pub(super) fn empty_template(bytes: &[u8]) -> bool {
    if bytes.len() as u64 > MAX_TEMPLATE {
        return false;
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.trim().is_empty() {
        return true;
    }
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return false;
    };
    let root = doc.root_element();
    if root.tag_name().namespace().is_some()
        || root.tag_name().name() != "record"
        || root.attributes().len() != 0
        || root.namespaces().len() != 0
    {
        return false;
    }
    let inert = |n: roxmltree::Node<'_, '_>| {
        n.is_comment() || (n.is_text() && n.text().is_none_or(|s| s.trim().is_empty()))
    };
    if doc.root().children().any(|n| n != root && !inert(n)) {
        return false;
    }
    let mut seen = BTreeSet::new();
    for child in root.children().filter(|n| !inert(*n)) {
        if !child.is_element()
            || child.tag_name().namespace().is_some()
            || child.namespaces().len() != 0
            || !child.children().all(inert)
        {
            return false;
        }
        let Some(id) = child.attribute("id") else {
            return false;
        };
        if !seen.insert(id) {
            return false;
        }
        let accepted = match (child.tag_name().name(), id) {
            ("list", "maps") => child.attributes().len() == 1,
            ("boolean", "preload" | "amap") => {
                child.attributes().len() == 2 && child.attribute("value") == Some("false")
            }
            _ => false,
        };
        if !accepted {
            return false;
        }
    }
    seen.contains("maps")
}

// Only opt in where the link count can be checked without opening the file.
#[cfg(unix)]
const INERT_EXTRAS: [&str; 3] = [
    "NEWGEN FACEPACK INSTRUCTIONS.txt",
    "COMO-ATIVAR.txt",
    "config.xml.disabled",
];

/// Check names before opening even the PNGs or active XML: in arbitrary
/// read_dir order a hard link could otherwise be read through its other name.
#[cfg(unix)]
pub(super) fn extras_are_inert(root: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;

    for name in INERT_EXTRAS {
        match root.join(name).symlink_metadata() {
            Ok(meta) if !meta.is_file() || meta.nlink() != 1 => return Ok(false),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
    }
    Ok(true)
}

fn candidate(path: &Path, budget: &mut usize) -> Result<Option<usize>> {
    if !clearly_named(path) || !no_link_path(path)? {
        return Ok(None);
    }
    #[cfg(unix)]
    if !extras_are_inert(path)? {
        return Ok(None);
    }
    let mut images = 0;
    for entry in fs::read_dir(path)? {
        spend(budget)?;
        let entry = entry?;
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            return Ok(None);
        };
        let ty = entry.file_type()?;
        if !ty.is_file() {
            return Ok(None);
        }
        #[cfg(unix)]
        if INERT_EXTRAS.contains(&name) {
            continue;
        }
        if name == "config.xml" {
            if !files::small_file(&entry.path(), MAX_TEMPLATE).is_ok_and(|b| empty_template(&b)) {
                return Ok(None);
            }
        } else if image_name(name) {
            let size = entry.metadata()?.len();
            if !(1..=MAX_PNG_BYTES).contains(&size) {
                return Ok(None);
            }
            // Inspect only the bounded PNG signature/IHDR here; inventory later decodes
            // the complete image and catches corruption and duplicate pixels.
            let mut prefix = [0; 24];
            if fs::File::open(entry.path())?
                .read_exact(&mut prefix)
                .is_err()
                || &prefix[..8] != b"\x89PNG\r\n\x1a\n"
                || &prefix[8..16] != b"\0\0\0\rIHDR"
                || (16..=20).step_by(4).any(|at| {
                    let dimension = u32::from_be_bytes(prefix[at..at + 4].try_into().unwrap());
                    !(1..=2048).contains(&dimension)
                })
            {
                return Ok(None);
            }
            images += 1;
        } else {
            // Including real/numeric filenames, uppercase aliases, extra file types,
            // packed subfolders, native XML mappings, and any mixed payloads.
            return Ok(None);
        }
    }
    Ok((images > 0).then_some(images))
}

pub(super) fn adoptable(path: &Path) -> Result<bool> {
    let mut budget = MAX_ENTRIES;
    candidate(path, &mut budget).map(|x| x.is_some())
}

fn spend(budget: &mut usize) -> Result<()> {
    *budget = budget
        .checked_sub(1)
        .ok_or("NewGen discovery scan limit reached; choose a dedicated pack explicitly")?;
    Ok(())
}

/// Search the host's configured graphics roots, without following links.
/// No safe match is not an error. Ambiguity or an incomplete scan never picks a winner.
pub fn discover(graphics_roots: &[PathBuf]) -> Result<Option<DiscoveredPack>> {
    discover_with_limits(graphics_roots, MAX_ENTRIES, MAX_UNRELATED_FILES)
}

pub(super) fn discover_with_limits(
    graphics_roots: &[PathBuf],
    mut budget: usize,
    mut unrelated: usize,
) -> Result<Option<DiscoveredPack>> {
    if graphics_roots.len() > MAX_ROOTS {
        return Err("too many graphics roots; choose a dedicated pack explicitly".into());
    }
    let mut pending = VecDeque::new();
    let mut visited = BTreeSet::new();
    let mut found = None;
    for root in graphics_roots {
        if no_link_path(root)? {
            pending.push_back((root.canonicalize()?, 0));
        }
    }
    while let Some((path, depth)) = pending.pop_front() {
        spend(&mut budget)?;
        if !visited.insert(path.clone()) {
            continue;
        }
        if clearly_named(&path) {
            if let Some(images) = candidate(&path, &mut budget)? {
                if found.is_some() {
                    return Err(
                        "multiple eligible NewGen packs; choose the intended folder explicitly"
                            .into(),
                    );
                }
                found = Some(DiscoveredPack { path, images });
            }
            // A labeled mixed/foreign pack cannot produce a winner in a hidden child.
            continue;
        }
        if depth == MAX_DEPTH {
            continue;
        }
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                spend(&mut unrelated)?;
                continue;
            }
            spend(&mut budget)?;
            let sub = entry.path();
            if !forbidden(&sub) && no_link_path(&sub)? {
                let sub = sub.canonicalize()?;
                if sub.starts_with(&path) && sub != path {
                    pending.push_back((sub, depth + 1));
                }
            }
        }
    }
    Ok(found)
}
