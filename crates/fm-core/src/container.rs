//! The save container: header, trailer directory, and frame reads.
//!
//! A save is a 26-byte header, a run of Zstandard frames, and a trailer holding one frame
//! whose payload lists the named frames (the directory). This mirrors the layout documented
//! by `fmsave` so both readers can be compared on the same saves.

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};

use memmap2::Mmap;

pub const FILE_MAGIC: &[u8] = b"\x02\x01fmf.";
pub const HEADER_SIZE: u64 = 26;
pub const TRAILER_POINTER_AT: u64 = 9;
pub const TRAILER_HEADER_SIZE: u64 = 9;
pub const FRAME_BASE: u64 = 26;

const MAX_ENTRY_NAME_BYTES: u32 = 256;
const MAX_DIRECTORY_ENTRIES: usize = 100_000;
const ENTRY_FIXED_TAIL_BYTES: u64 = 40;
const MAX_TRAILER_COMPRESSED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TRAILER_DECOMPRESSED_BYTES: usize = 64 * 1024 * 1024;

/// Decompressed output is bounded relative to the compressed bytes rather than by fixed
/// sizes: no save part over 1 MiB expands more than 41 times, and none over 64 MiB more
/// than 11, while tiny parts expand far more. A part is therefore allowed 64 times its
/// compressed size, plus a flat allowance for those tiny parts.
const EXPANSION_ALLOWANCE: u64 = 64 * 1024 * 1024;
const MAX_PART_EXPANSION: u64 = 64;
const MAX_SAVE_EXPANSION: u64 = 32;

/// What can go wrong while reading a save.
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    NotASave,
    Corrupt(String),
    Zstd(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::NotASave => write!(f, "not a Football Manager save"),
            Error::Corrupt(m) => write!(f, "{m}"),
            Error::Zstd(m) => write!(f, "could not decompress: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// One named frame listed in the trailer directory.
#[derive(Debug, Clone)]
pub struct DirectoryEntry {
    pub name: String,
    pub extension: String,
    pub frame_offset: u64,
    pub compressed_size: u64,
    pub decompressed_size: u64,
    pub trailing_values: (u64, u64),
}

impl DirectoryEntry {
    /// Sections carry data the readers decode; every other entry is a per-match file.
    pub fn is_section(&self) -> bool {
        self.extension == ".dat" || self.extension == ".cmt"
    }

    pub fn frame_end(&self) -> u64 {
        self.frame_offset + self.compressed_size
    }
}

/// Header and directory of one save, with the file mapped for section reads.
pub struct Container {
    path: PathBuf,
    file_size: u64,
    map: Mmap,
    pub save_name: String,
    pub trailer_offset: u64,
    pub entries: Vec<DirectoryEntry>,
    sections: HashMap<String, usize>,
}

impl fmt::Debug for Container {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Container")
            .field("path", &self.path)
            .field("file_size", &self.file_size)
            .field("save_name", &self.save_name)
            .field("entries", &self.entries.len())
            .finish()
    }
}

fn u32_at(buf: &[u8], at: u64) -> Option<u32> {
    let at = usize::try_from(at).ok()?;
    buf.get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
}

fn u64_at(buf: &[u8], at: u64) -> Option<u64> {
    let at = usize::try_from(at).ok()?;
    buf.get(at..at + 8)
        .map(|b| u64::from_le_bytes(b.try_into().expect("8 bytes")))
}

/// A u32 length followed by that many UTF-8 bytes; returns the text and the offset after it.
fn read_length_prefixed_string(buf: &[u8], at: usize, max: u32) -> Result<(&str, usize)> {
    let length = u32_at(buf, at as u64)
        .ok_or_else(|| Error::Corrupt(format!("string length at {at} runs past the buffer")))?;
    if length > max {
        return Err(Error::Corrupt(format!(
            "string at {at} claims {length} bytes, more than the {max} allowed"
        )));
    }
    let start = at + 4;
    let end = start
        .checked_add(length as usize)
        .ok_or_else(|| Error::Corrupt(format!("string at {at} overflows")))?;
    let bytes = buf
        .get(start..end)
        .ok_or_else(|| Error::Corrupt(format!("string at {at} runs past the buffer")))?;
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Corrupt(format!("string at {at} is not valid UTF-8")))?;
    Ok((text, end))
}

fn decompress(compressed: &[u8], expected: Option<u64>, cap: u64, what: &str) -> Result<Vec<u8>> {
    let limit = match expected {
        Some(size) => size.min(cap),
        None => cap,
    };
    let capacity = usize::try_from(limit)
        .map_err(|_| Error::Corrupt(format!("{what} declares an unrepresentable size")))?;
    let data = zstd::bulk::decompress(compressed, capacity).map_err(|e| {
        if e.to_string().contains("Destination buffer is too small") {
            Error::Corrupt(format!("{what} decompresses to more than {limit} bytes"))
        } else {
            Error::Zstd(format!("{what}: {e}"))
        }
    })?;
    match expected {
        Some(size) if data.len() as u64 != size => Err(Error::Corrupt(format!(
            "{what} decompressed to {} bytes, expected {size}",
            data.len()
        ))),
        _ => Ok(data),
    }
}

/// Parse the trailer directory payload into the save name and its entries.
fn parse_directory(payload: &[u8]) -> Result<(String, Vec<DirectoryEntry>)> {
    let (save_name, mut cursor) = read_length_prefixed_string(payload, 0, 4096)
        .map_err(|e| Error::Corrupt(format!("save directory: {e}")))?;
    cursor += 4; // a u32 whose meaning is not identified
    let mut entries = Vec::new();
    while let Some((entry, next)) = parse_directory_entry(payload, cursor) {
        entries.push(entry);
        cursor = next;
        if entries.len() > MAX_DIRECTORY_ENTRIES {
            return Err(Error::Corrupt(
                "the save directory has too many directory entries".into(),
            ));
        }
    }
    if !entries.iter().any(DirectoryEntry::is_section) {
        return Err(Error::Corrupt(
            "the save directory lists no sections".into(),
        ));
    }
    entries.sort_by_key(|e| e.frame_offset);
    Ok((save_name.to_owned(), entries))
}

fn parse_directory_entry(buf: &[u8], cursor: usize) -> Option<(DirectoryEntry, usize)> {
    let name_length = u32_at(buf, cursor as u64)?;
    if !(1..=MAX_ENTRY_NAME_BYTES).contains(&name_length) {
        return None;
    }
    let extension_length_at = cursor
        .checked_add(4)?
        .checked_add(name_length as usize)?;
    let tail_at = extension_length_at.checked_add(8)?;
    let end = (tail_at as u64).checked_add(ENTRY_FIXED_TAIL_BYTES)?;
    if end > buf.len() as u64 {
        return None;
    }
    let name = buf.get(cursor + 4..extension_length_at)?;
    let extension = buf.get(extension_length_at + 4..tail_at)?;
    if !is_name(name) || u32_at(buf, extension_length_at as u64)? != 4 || !is_extension(extension)
    {
        return None;
    }
    let at = tail_at as u64;
    let entry = DirectoryEntry {
        name: std::str::from_utf8(name).ok()?.to_owned(),
        extension: std::str::from_utf8(extension).ok()?.to_owned(),
        frame_offset: FRAME_BASE.checked_add(u64_at(buf, at)?)?,
        compressed_size: u64_at(buf, at + 8)?,
        decompressed_size: u64_at(buf, at + 16)?,
        trailing_values: (u64_at(buf, at + 24)?, u64_at(buf, at + 32)?),
    };
    Some((entry, tail_at + ENTRY_FIXED_TAIL_BYTES as usize))
}

fn is_name(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

fn is_extension(bytes: &[u8]) -> bool {
    bytes.len() == 4
        && bytes[0] == b'.'
        && bytes[1..].iter().all(u8::is_ascii_alphanumeric)
}

fn part_bound(compressed: u64) -> u64 {
    EXPANSION_ALLOWANCE.max(MAX_PART_EXPANSION.saturating_mul(compressed))
}

fn validate_entries(entries: &[DirectoryEntry], trailer_offset: u64, file_size: u64) -> Result<()> {
    let mut previous_end = HEADER_SIZE;
    let mut total_decompressed = 0u64;
    for entry in entries {
        if entry.compressed_size == 0
            || entry.frame_offset < previous_end
            || entry.frame_end() > trailer_offset
        {
            return Err(Error::Corrupt(format!(
                "directory entry {}{} points outside the frame area",
                entry.name, entry.extension
            )));
        }
        if entry.decompressed_size > part_bound(entry.compressed_size) {
            return Err(Error::Corrupt(format!(
                "directory entry {}{} declares {} bytes from {} compressed, past the allowed bound",
                entry.name, entry.extension, entry.decompressed_size, entry.compressed_size
            )));
        }
        total_decompressed += entry.decompressed_size;
        previous_end = entry.frame_end();
    }
    let bound = EXPANSION_ALLOWANCE.max(MAX_SAVE_EXPANSION.saturating_mul(file_size));
    if total_decompressed > bound {
        return Err(Error::Corrupt(format!(
            "the save declares {total_decompressed} decompressed bytes, past the {bound} allowed"
        )));
    }
    Ok(())
}

impl Container {
    /// Map a save and read its header and trailer directory.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        // Later reads reopen the file, so a relative path must not follow a change of folder.
        let path = std::path::absolute(path.as_ref())?;
        let file = File::open(&path)?;
        let file_size = file.metadata()?.len();
        // SAFETY: the mapping is read-only and the game only ever replaces the whole file.
        let map = unsafe { Mmap::map(&file)? };
        if map.len() < HEADER_SIZE as usize {
            return Err(Error::NotASave);
        }
        if &map[..FILE_MAGIC.len()] != FILE_MAGIC {
            return Err(Error::NotASave);
        }
        let trailer_offset = TRAILER_POINTER_AT
            .checked_add(u64_at(&map, TRAILER_POINTER_AT).ok_or(Error::NotASave)?)
            .ok_or(Error::NotASave)?;
        if trailer_offset < HEADER_SIZE || trailer_offset >= file_size - TRAILER_HEADER_SIZE {
            return Err(Error::Corrupt("the save directory is missing".into()));
        }
        if file_size - trailer_offset - TRAILER_HEADER_SIZE > MAX_TRAILER_COMPRESSED_BYTES {
            return Err(Error::Corrupt(
                "the save directory is implausibly large".into(),
            ));
        }
        let trailer = &map[trailer_offset as usize..];
        if &trailer[..FILE_MAGIC.len()] != FILE_MAGIC {
            return Err(Error::Corrupt("the save directory is damaged".into()));
        }
        let payload = decompress(
            &trailer[TRAILER_HEADER_SIZE as usize..],
            None,
            MAX_TRAILER_DECOMPRESSED_BYTES as u64,
            "the save directory",
        )?;
        let (save_name, entries) = parse_directory(&payload)?;
        validate_entries(&entries, trailer_offset, file_size)?;
        let mut sections = HashMap::with_capacity(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            if entry.is_section() && sections.insert(entry.name.clone(), index).is_some() {
                return Err(Error::Corrupt(
                    "the save directory lists a section twice".into(),
                ));
            }
        }
        Ok(Container {
            path,
            file_size,
            map,
            save_name,
            trailer_offset,
            entries,
            sections,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn file_size(&self) -> u64 {
        self.file_size
    }

    /// Every directory entry, sections and per-match files alike, in directory order.
    pub fn entries(&self) -> impl Iterator<Item = &DirectoryEntry> {
        self.entries.iter()
    }

    /// Every directory entry that carries section data, in directory order.
    pub fn sections(&self) -> impl Iterator<Item = &DirectoryEntry> {
        self.entries.iter().filter(|e| e.is_section())
    }

    pub fn entry(&self, name: &str) -> Option<&DirectoryEntry> {
        self.sections.get(name).map(|i| &self.entries[*i])
    }

    /// The compressed bytes of one directory entry, straight from the map.
    pub fn compressed(&self, name: &str) -> Option<&[u8]> {
        let entry = self.entry(name)?;
        self.map
            .get(entry.frame_offset as usize..entry.frame_end() as usize)
    }

    /// The first `length` bytes of a section, decompressed and then truncated.
    ///
    /// Section headers sit at the start of every frame, so reading a head never needs the
    /// rest of the section.
    pub fn section_head(&self, name: &str, length: usize) -> Result<Vec<u8>> {
        let entry = self
            .entry(name)
            .ok_or_else(|| Error::Corrupt(format!("no {name:?} section")))?;
        let compressed = self
            .compressed(name)
            .ok_or_else(|| Error::Corrupt(format!("section {name:?} points outside the file")))?;
        if compressed.is_empty() {
            return Err(Error::Corrupt(format!("section {name:?} is empty")));
        }
        let wanted = length.min(entry.decompressed_size.min(usize::MAX as u64) as usize);
        let mut decoder = zstd::stream::read::Decoder::new(compressed)
            .map_err(|e| Error::Zstd(format!("section {name:?}: {e}")))?;
        let mut head = vec![0u8; wanted];
        let mut filled = 0;
        while filled < wanted {
            match std::io::Read::read(&mut decoder, &mut head[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(e) => return Err(Error::Zstd(format!("section {name:?}: {e}"))),
            }
        }
        head.truncate(filled);
        Ok(head)
    }

    /// Decompress one section, refusing anything past its declared size.
    pub fn section(&self, name: &str) -> Result<Vec<u8>> {
        let entry = self
            .entry(name)
            .ok_or_else(|| Error::Corrupt(format!("no {name:?} section")))?;
        let compressed = self
            .compressed(name)
            .ok_or_else(|| Error::Corrupt(format!("section {name:?} points outside the file")))?;
        decompress(
            compressed,
            Some(entry.decompressed_size),
            part_bound(entry.compressed_size),
            &format!("section {name:?}"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_extensions_are_checked() {
        assert!(is_name(b"game_info"));
        assert!(is_name(b"a1"));
        assert!(!is_name(b""));
        assert!(!is_name(b"game-info"));
        assert!(is_extension(b".dat"));
        assert!(is_extension(b".cmt"));
        assert!(!is_extension(b".da"));
        assert!(!is_extension(b".datx"));
        assert!(!is_extension(b"dat."));
    }

    #[test]
    fn part_bound_scales_with_the_compressed_size() {
        assert_eq!(part_bound(0), EXPANSION_ALLOWANCE);
        assert_eq!(part_bound(64 * 1024 * 1024), 4 * 1024 * 1024 * 1024);
    }

    #[test]
    fn length_prefixed_strings_report_the_offset_after_them() {
        let mut buf = Vec::from(3u32.to_le_bytes());
        buf.extend_from_slice(b"abc");
        assert_eq!(read_length_prefixed_string(&buf, 0, 16).unwrap(), ("abc", 7));
        assert!(read_length_prefixed_string(&buf, 0, 2).is_err());
        assert!(read_length_prefixed_string(&buf[..5], 0, 16).is_err());
    }
}
