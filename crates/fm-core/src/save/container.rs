//! The save container: header, trailer directory, and frame reads.
//!
//! A save is a 26-byte header, a run of Zstandard frames, and a trailer holding one frame
//! whose payload lists the named frames (the directory). This mirrors the layout documented
//! by `fmsave` so both readers can be compared on the same saves.
//!
//! The directory does not name every frame. Some data sits in unnamed runs between the frames
//! it does name — the fixture calendar is one such run — so a region is either a section's
//! own frame or a gap the directory leaves, and a gap is named after the entry before it,
//! which is the only thing in the save that says what those bytes are.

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

/// The prefix `fmsave` gives a run of frames the directory does not name, so both readers call
/// the same bytes by the same name and a difference between them is never just a label.
pub const UNLISTED_REGION_PREFIX: &str = "unlisted_after_";

/// A region holds at most this many frames. Frame shapes are read from headers alone, so a
/// crafted run of empty frames would otherwise cost one entry each for free.
const MAX_FRAMES_PER_REGION: usize = 1_000_000;
/// The frame magic word, and the range the skippable variants occupy.
const ZSTD_FRAME_MAGIC: u32 = 0xFD2F_B528;
const SKIPPABLE_MAGIC_FIRST: u32 = 0x184D_2A50;
const SKIPPABLE_MAGIC_LAST: u32 = 0x184D_2A5F;
/// A block header is 3 bytes: a bit for the last block, two for its type, and the rest a size.
const ZSTD_MAX_BLOCK_BYTES: u64 = 128 * 1024;
const BLOCK_TYPE_RLE: u8 = 1;
const BLOCK_TYPE_RESERVED: u8 = 3;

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
    /// A backup or restore the save bytes cannot explain: a retention count of zero, an
    /// existing file that is not a save, or a copy that did not come out whole.
    Backup(String),
    /// The backup and the file it would overwrite name different careers.
    SaveNameMismatch {
        backup: String,
        target: String,
    },
    /// Restoring would take a save back before its own progress.
    TargetIsNewer {
        target: String,
        backup: String,
    },
    /// A patch names something the save cannot hold: an unknown record, an unknown field, or a
    /// value that does not fit the field's own range.
    Patch(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::NotASave => write!(f, "not a Football Manager save"),
            Error::Corrupt(m) => write!(f, "{m}"),
            Error::Zstd(m) => write!(f, "could not decompress: {m}"),
            Error::Backup(m) => write!(f, "{m}"),
            Error::SaveNameMismatch { backup, target } => write!(
                f,
                "the backup holds {backup:?} and the target holds {target:?}, so that is a \
                 different career, not a restore"
            ),
            Error::TargetIsNewer { target, backup } => write!(
                f,
                "the target save is at {target}, later than the backup's {backup}; restoring \
                 would lose that progress, so pass --force to do it anyway"
            ),
            Error::Patch(message) => write!(f, "{message}"),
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

/// A byte range of the save: one section's frame, or an unlisted run of frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub name: String,
    pub start: u64,
    pub end: u64,
}

impl Region {
    pub fn len(&self) -> u64 {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// One frame of a region, located from its frame and block headers without decompressing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSpan {
    pub offset: u64,
    pub size: u64,
    pub skippable: bool,
}

/// A caller's tighter bounds on one region read, on top of the container's own.
///
/// The container always bounds a frame by what its compressed size may expand to and the
/// whole read by what the file may expand to. These bounds are what a reader adds when it
/// knows how much it means to read: a frame count, one frame's output, and the output of the
/// read as a whole.
#[derive(Debug, Clone, Copy)]
pub struct RegionBounds {
    pub max_frames: usize,
    pub max_frame_output: Option<u64>,
    pub max_total_output: Option<u64>,
}

impl Default for RegionBounds {
    fn default() -> Self {
        RegionBounds {
            max_frames: MAX_FRAMES_PER_REGION,
            max_frame_output: None,
            max_total_output: None,
        }
    }
}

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
///
/// The word after the save name is how many root entries follow, and the writer's own directory
/// parser reads it the same way (`rewrite::parse_directory`). Searching for the end instead would
/// make a damaged entry indistinguishable from the end of the list, and a save would open with a
/// silent prefix of its sections rather than an error.
fn parse_directory(payload: &[u8]) -> Result<(String, Vec<DirectoryEntry>)> {
    let (save_name, mut cursor) = read_length_prefixed_string(payload, 0, 4096)
        .map_err(|e| Error::Corrupt(format!("save directory: {e}")))?;
    let root = u32_at(payload, cursor as u64)
        .ok_or_else(|| Error::Corrupt("the save directory ends before its entry count".into()))?
        as usize;
    cursor += 4;
    if root > MAX_DIRECTORY_ENTRIES {
        return Err(Error::Corrupt(format!(
            "the save directory claims {root} entries, more than the {MAX_DIRECTORY_ENTRIES} \
             allowed"
        )));
    }
    // A count is a claim, not an allocation: a save that claims a hundred thousand entries is
    // refused above, but one that claims ten thousand must not cost ten thousand entries of
    // memory before the first of them fails to parse.
    let mut entries = Vec::with_capacity(root.min(1024));
    for index in 0..root {
        let (entry, next) = parse_directory_entry(payload, cursor).ok_or_else(|| {
            Error::Corrupt(format!(
                "the save directory's entry {index} of {root} at offset {cursor} does not parse"
            ))
        })?;
        entries.push(entry);
        cursor = next;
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
    let extension_length_at = cursor.checked_add(4)?.checked_add(name_length as usize)?;
    let tail_at = extension_length_at.checked_add(8)?;
    let end = (tail_at as u64).checked_add(ENTRY_FIXED_TAIL_BYTES)?;
    if end > buf.len() as u64 {
        return None;
    }
    let name = buf.get(cursor + 4..extension_length_at)?;
    let extension = buf.get(extension_length_at + 4..tail_at)?;
    if !is_name(name) || u32_at(buf, extension_length_at as u64)? != 4 || !is_extension(extension) {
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
    !bytes.is_empty()
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

fn is_extension(bytes: &[u8]) -> bool {
    bytes.len() == 4 && bytes[0] == b'.' && bytes[1..].iter().all(u8::is_ascii_alphanumeric)
}

fn part_bound(compressed: u64) -> u64 {
    EXPANSION_ALLOWANCE.max(MAX_PART_EXPANSION.saturating_mul(compressed))
}

fn save_bound(file_size: u64) -> u64 {
    EXPANSION_ALLOWANCE.max(MAX_SAVE_EXPANSION.saturating_mul(file_size))
}

/// The unlisted regions the directory implies, in file order.
///
/// The gap before each entry is named for the entry before it, and the gap before the trailer
/// for the last entry, which is how a reader names a run of frames the save never labelled.
/// A directory of contiguous frames leaves no gap and therefore no region.
fn build_regions(entries: &[DirectoryEntry], trailer_offset: u64) -> Vec<Region> {
    let mut regions = Vec::new();
    let mut cursor = HEADER_SIZE;
    let mut previous = String::from("header");
    for entry in entries {
        if entry.frame_offset > cursor {
            regions.push(Region {
                name: format!("{UNLISTED_REGION_PREFIX}{previous}"),
                start: cursor,
                end: entry.frame_offset,
            });
        }
        previous = if entry.is_section() {
            entry.name.clone()
        } else {
            format!("{}{}", entry.name, entry.extension)
        };
        cursor = entry.frame_end();
    }
    if trailer_offset > cursor {
        regions.push(Region {
            name: format!("{UNLISTED_REGION_PREFIX}{previous}"),
            start: cursor,
            end: trailer_offset,
        });
    }
    regions
}

/// Locate every frame in `[start, end)` from frame and block headers, without decompressing.
///
/// A frame header states its own length (which is how a skippable frame is stepped over) and a
/// compressed frame then states the length of each block, so the end of every frame is known
/// from a few bytes of it. Anything that does not read as a frame is an error rather than a
/// skipped byte: a gap here is a save that was cut short, and guessing its way past one would
/// silently read the wrong frames.
fn walk_frame_headers(
    map: &[u8],
    start: u64,
    end: u64,
    max_frames: usize,
    what: &str,
) -> Result<Vec<FrameSpan>> {
    let limit = max_frames.min(MAX_FRAMES_PER_REGION);
    if limit == 0 {
        return Err(Error::Corrupt(format!(
            "{what} may not be read with a frame limit of zero"
        )));
    }
    let mut spans = Vec::new();
    let mut position = start;
    while position < end {
        if spans.len() >= limit {
            return Err(Error::Corrupt(format!(
                "{what} holds more than {limit} frames starting at offset {start}"
            )));
        }
        if position + 4 > end {
            return Err(Error::Corrupt(format!(
                "{what} has stray bytes at offset {position}"
            )));
        }
        let magic = u32_at(map, position)
            .ok_or_else(|| Error::Corrupt(format!("{what} runs past the file at {position}")))?;
        if (SKIPPABLE_MAGIC_FIRST..=SKIPPABLE_MAGIC_LAST).contains(&magic) {
            if position + 8 > end {
                return Err(Error::Corrupt(format!(
                    "{what} holds a truncated skippable frame at offset {position}"
                )));
            }
            let size = 8 + u64::from(u32_at(map, position + 4).unwrap_or(0));
            if position + size > end {
                return Err(Error::Corrupt(format!(
                    "{what} holds a skippable frame at offset {position} that runs past its region"
                )));
            }
            spans.push(FrameSpan {
                offset: position,
                size,
                skippable: true,
            });
            position += size;
            continue;
        }
        if magic != ZSTD_FRAME_MAGIC {
            return Err(Error::Corrupt(format!(
                "{what} expects a compressed frame at offset {position}"
            )));
        }
        let frame_end = compressed_frame_end(map, position, end, what)?;
        spans.push(FrameSpan {
            offset: position,
            size: frame_end - position,
            skippable: false,
        });
        position = frame_end;
    }
    Ok(spans)
}

/// The offset one compressed frame ends at, read from its frame header and block headers.
fn compressed_frame_end(map: &[u8], frame_start: u64, region_end: u64, what: &str) -> Result<u64> {
    if frame_start + 5 > region_end {
        return Err(Error::Corrupt(format!(
            "{what} holds a frame at offset {frame_start} that runs past its region"
        )));
    }
    let descriptor = map[frame_start as usize + 4];
    if descriptor & 0x08 != 0 {
        return Err(Error::Corrupt(format!(
            "{what} holds an invalid frame header at offset {frame_start}"
        )));
    }
    let single_segment = descriptor & 0x20 != 0;
    let content_size_bytes = match descriptor >> 6 {
        0 => u64::from(single_segment),
        1 => 2,
        2 => 4,
        _ => 8,
    };
    let window_descriptor_bytes = u64::from(!single_segment);
    let dictionary_id_bytes = match descriptor & 0x03 {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 4,
    };
    let mut block_position =
        frame_start + 5 + window_descriptor_bytes + dictionary_id_bytes + content_size_bytes;
    loop {
        if block_position + 3 > region_end {
            return Err(Error::Corrupt(format!(
                "{what} holds a frame at offset {frame_start} that runs past its region"
            )));
        }
        let header = u32::from(map[block_position as usize])
            | u32::from(map[block_position as usize + 1]) << 8
            | u32::from(map[block_position as usize + 2]) << 16;
        let block_type = ((header >> 1) & 0x03) as u8;
        let block_size = u64::from(header >> 3);
        if block_type == BLOCK_TYPE_RESERVED || block_size > ZSTD_MAX_BLOCK_BYTES {
            return Err(Error::Corrupt(format!(
                "{what} holds an invalid block in the frame at offset {frame_start}"
            )));
        }
        block_position += 3 + if block_type == BLOCK_TYPE_RLE {
            1
        } else {
            block_size
        };
        if header & 0x01 != 0 {
            break;
        }
    }
    if descriptor & 0x04 != 0 {
        block_position += 4;
    }
    if block_position > region_end {
        return Err(Error::Corrupt(format!(
            "{what} holds a frame at offset {frame_start} that runs past its region"
        )));
    }
    Ok(block_position)
}

/// Decompress one frame of a region, which declares no size, never past `cap` bytes.
fn decompress_region_frame(compressed: &[u8], cap: u64, what: &str) -> Result<Vec<u8>> {
    let capacity = usize::try_from(cap).map_err(|_| {
        Error::Corrupt(format!("{what} may expand past what this machine can hold"))
    })?;
    let data = zstd::bulk::decompress(compressed, capacity).map_err(|e| {
        if e.to_string().contains("Destination buffer is too small") {
            Error::Corrupt(format!("{what} decompresses to more than {cap} bytes"))
        } else {
            Error::Zstd(format!("{what}: {e}"))
        }
    })?;
    Ok(data)
}

/// A region's frames, decompressed one at a time.
///
/// An unnamed region can hold hundreds of megabytes decompressed and no reader needs it whole,
/// so only the frame spans are held and each frame is decompressed when it is asked for. Every
/// frame counts against the bounds as it is produced, which is what stops the read as a whole
/// from expanding past what the file could hold.
pub struct RegionFrames<'a> {
    map: &'a [u8],
    spans: Vec<FrameSpan>,
    next: usize,
    produced: u64,
    counted: u64,
    save_bound: u64,
    bounds: RegionBounds,
    name: String,
}

impl RegionFrames<'_> {
    /// Decompress `span`, which the iterator has already vouched ends inside the file.
    fn frame(&mut self, span: FrameSpan) -> Result<Vec<u8>> {
        let compressed = self
            .map
            .get(span.offset as usize..(span.offset + span.size) as usize)
            .ok_or_else(|| Error::Corrupt(format!("{} points outside the file", self.name)))?;
        let mut cap = part_bound(span.size);
        if let Some(limit) = self.bounds.max_frame_output {
            cap = cap.min(limit);
        }
        if let Some(limit) = self.bounds.max_total_output {
            cap = cap.min(limit.saturating_sub(self.produced));
        }
        cap = cap.min(self.save_bound.saturating_sub(self.counted + self.produced));
        let data = decompress_region_frame(compressed, cap, &format!("a frame of {}", self.name))?;
        self.produced += data.len() as u64;
        Ok(data)
    }
}

impl Iterator for RegionFrames<'_> {
    type Item = Result<Vec<u8>>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let span = *self.spans.get(self.next)?;
            self.next += 1;
            if span.skippable {
                continue;
            }
            return Some(self.frame(span));
        }
    }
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
    let bound = save_bound(file_size);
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
        self.decompress_entry(entry, &format!("section {name:?}"))
    }

    pub(crate) fn decompress_entry(&self, entry: &DirectoryEntry, label: &str) -> Result<Vec<u8>> {
        let compressed = self
            .map
            .get(entry.frame_offset as usize..entry.frame_end() as usize)
            .ok_or_else(|| Error::Corrupt(format!("{label} points outside the file")))?;
        decompress(
            compressed,
            Some(entry.decompressed_size),
            part_bound(entry.compressed_size),
            label,
        )
    }

    /// Every unnamed run of frames the directory implies, in file order.
    ///
    /// These are the regions `fmsave` calls `unlisted_after_<entry>`; a save with no gap
    /// between two directory entries has no region there, so this list is usually a handful.
    pub fn unnamed_regions(&self) -> Vec<Region> {
        build_regions(&self.entries, self.trailer_offset)
    }

    /// The region with this name: a section's own frame, or an unnamed run of frames.
    pub fn region(&self, name: &str) -> Option<Region> {
        if let Some(entry) = self.entry(name) {
            return Some(Region {
                name: name.to_owned(),
                start: entry.frame_offset,
                end: entry.frame_end(),
            });
        }
        self.unnamed_regions()
            .into_iter()
            .find(|region| region.name == name)
    }

    /// Decompress every frame of a named region, one at a time.
    ///
    /// A region read is bounded the way a section read is: each frame may expand only as far
    /// as a part of its compressed size may, and the frames read so far are counted against
    /// what the whole file may expand to. `bounds` adds what the caller knows about its own
    /// read on top of that, never in place of it.
    pub fn region_frames(&self, name: &str, bounds: RegionBounds) -> Result<RegionFrames<'_>> {
        let region = self
            .region(name)
            .ok_or_else(|| Error::Corrupt(format!("no {name:?} region")))?;
        if region.is_empty() {
            return Err(Error::Corrupt(format!("region {name:?} is empty")));
        }
        let spans = walk_frame_headers(
            &self.map,
            region.start,
            region.end,
            bounds.max_frames,
            &format!("region {name:?}"),
        )?;
        let counted = self.entries.iter().map(|e| e.decompressed_size).sum();
        Ok(RegionFrames {
            map: &self.map,
            spans,
            next: 0,
            produced: 0,
            counted,
            save_bound: save_bound(self.file_size),
            bounds,
            name: name.to_owned(),
        })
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
        assert_eq!(
            read_length_prefixed_string(&buf, 0, 16).unwrap(),
            ("abc", 7)
        );
        assert!(read_length_prefixed_string(&buf, 0, 2).is_err());
        assert!(read_length_prefixed_string(&buf[..5], 0, 16).is_err());
    }

    /// A directory payload: the save name, the declared entry count, and the entries as bytes.
    fn directory_payload(name: &str, declared: u32, entries: &[(&str, &str)]) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&(name.len() as u32).to_le_bytes());
        payload.extend_from_slice(name.as_bytes());
        payload.extend_from_slice(&declared.to_le_bytes());
        for (entry_name, extension) in entries {
            payload.extend_from_slice(&(entry_name.len() as u32).to_le_bytes());
            payload.extend_from_slice(entry_name.as_bytes());
            payload.extend_from_slice(&4u32.to_le_bytes());
            payload.extend_from_slice(extension.as_bytes());
            payload.extend_from_slice(&0u64.to_le_bytes()); // frame offset
            payload.extend_from_slice(&16u64.to_le_bytes()); // compressed size
            payload.extend_from_slice(&32u64.to_le_bytes()); // decompressed size
            payload.extend_from_slice(&0u64.to_le_bytes()); // trailing value
            payload.extend_from_slice(&0u64.to_le_bytes()); // trailing value
        }
        payload
    }

    #[test]
    fn the_directory_reads_the_entry_count_rather_than_searching_for_its_end() {
        let payload = directory_payload(
            "Miguel Paulo - Benfica",
            1,
            &[("game_info", ".dat"), ("game_db", ".dat")],
        );
        let (_, entries) = parse_directory(&payload).expect("the directory parses");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "game_info");
    }

    #[test]
    fn a_directory_entry_that_does_not_parse_is_an_error() {
        let mut payload = directory_payload("Miguel Paulo - Benfica", 2, &[("game_info", ".dat")]);
        payload.extend_from_slice(&u32::MAX.to_le_bytes());
        let err = parse_directory(&payload).expect_err("the second entry does not parse");
        assert!(err.to_string().contains("entry 1 of 2"), "{err}");
    }

    #[test]
    fn a_directory_that_ends_before_its_entry_count_is_an_error() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&(4u32).to_le_bytes());
        payload.extend_from_slice(b"name");
        let err = parse_directory(&payload).expect_err("there is no entry count");
        assert!(err.to_string().contains("entry count"), "{err}");
    }

    #[test]
    fn a_directory_that_claims_too_many_entries_is_an_error() {
        let payload = directory_payload("Miguel Paulo - Benfica", 100_001, &[]);
        let err = parse_directory(&payload).expect_err("the count is past the limit");
        assert!(err.to_string().contains("100001"), "{err}");
    }

    fn entry(
        name: &str,
        extension: &str,
        frame_offset: u64,
        compressed_size: u64,
    ) -> DirectoryEntry {
        DirectoryEntry {
            name: name.to_owned(),
            extension: extension.to_owned(),
            frame_offset,
            compressed_size,
            decompressed_size: 0,
            trailing_values: (0, 0),
        }
    }

    #[test]
    fn regions_are_named_for_the_entry_before_them() {
        let entries = [
            entry("game_info", ".dat", 100, 20),
            entry("game_db", ".dat", 200, 50),
            entry("match", ".apm", 400, 10),
        ];
        let regions = build_regions(&entries, 500);
        let names: Vec<(&str, u64, u64)> = regions
            .iter()
            .map(|region| (region.name.as_str(), region.start, region.end))
            .collect();
        assert_eq!(
            names,
            vec![
                // The header is not an entry, so the first gap is named for it.
                ("unlisted_after_header", HEADER_SIZE, 100),
                ("unlisted_after_game_info", 120, 200),
                ("unlisted_after_game_db", 250, 400),
                // A per-match file is named with its extension, as its section name alone
                // would repeat the name of a section that is not there.
                ("unlisted_after_match.apm", 410, 500),
            ]
        );
    }

    #[test]
    fn contiguous_frames_leave_no_region() {
        let entries = [
            entry("game_info", ".dat", HEADER_SIZE, 20),
            entry("game_db", ".dat", HEADER_SIZE + 20, 50),
        ];
        assert_eq!(build_regions(&entries, HEADER_SIZE + 70), Vec::new());
    }

    /// A real compressed frame, so the header walk reads the bytes a save holds.
    fn compressed_frame() -> Vec<u8> {
        zstd::bulk::compress(b"a fixture calendar record", 1).expect("zstd compresses")
    }

    #[test]
    fn one_frame_spans_exactly_its_own_bytes() {
        let frame = compressed_frame();
        let mut buf = vec![0u8; 8];
        buf.extend_from_slice(&frame);
        buf.extend_from_slice(b"tail");
        let spans =
            walk_frame_headers(&buf, 8, (8 + frame.len()) as u64, 16, "test").expect("one frame");
        assert_eq!(
            spans,
            vec![FrameSpan {
                offset: 8,
                size: frame.len() as u64,
                skippable: false,
            }]
        );
        // Two bytes left over are stray bytes rather than a frame too short to hold a header.
        let err =
            walk_frame_headers(&buf, 8, (8 + frame.len() + 2) as u64, 16, "test").unwrap_err();
        assert!(err.to_string().contains("stray bytes"), "{err}");
    }

    #[test]
    fn skippable_frames_are_stepped_over_by_their_own_length() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&SKIPPABLE_MAGIC_FIRST.to_le_bytes());
        buf.extend_from_slice(&4u32.to_le_bytes());
        buf.extend_from_slice(b"skip");
        let skip_size = buf.len() as u64;
        let frame = compressed_frame();
        buf.extend_from_slice(&frame);
        let spans = walk_frame_headers(&buf, 0, buf.len() as u64, 16, "test").expect("two frames");
        assert_eq!(spans.len(), 2);
        assert!(spans[0].skippable);
        assert_eq!(spans[0].size, skip_size);
        assert_eq!(spans[1].offset, skip_size);
        assert!(!spans[1].skippable);
        // A skippable frame whose body runs past the region is an error, not a short frame.
        assert!(walk_frame_headers(&buf, 0, skip_size - 1, 16, "test").is_err());
    }

    #[test]
    fn the_frame_limit_stops_a_run_of_frames() {
        let frame = compressed_frame();
        let mut buf = frame.clone();
        buf.extend_from_slice(&frame);
        let end = buf.len() as u64;
        assert_eq!(
            walk_frame_headers(&buf, 0, end, 2, "test")
                .expect("two")
                .len(),
            2
        );
        let err = walk_frame_headers(&buf, 0, end, 1, "test").unwrap_err();
        assert!(err.to_string().contains("more than 1 frames"), "{err}");
    }

    #[test]
    fn a_region_frame_may_not_expand_past_its_cap() {
        let frame = compressed_frame();
        let whole = decompress_region_frame(&frame, 1024, "frame").expect("under the cap");
        assert_eq!(whole, b"a fixture calendar record");
        let err = decompress_region_frame(&frame, 4, "frame").unwrap_err();
        assert!(err.to_string().contains("more than 4 bytes"), "{err}");
    }
}
