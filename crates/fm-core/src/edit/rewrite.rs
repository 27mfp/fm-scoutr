//! Writing a save: replacing whole sections and putting the container back together.
//!
//! A rewrite copies the source's frame area byte for byte and replaces only the frames the
//! caller asked for, so a section nobody edited cannot drift. The directory is patched where
//! it lies rather than re-serialized: a save's directory holds named blocks after the entries
//! the reader lists (the per-match archives, grouped), and the reader stops at the first block
//! because it wants only the sections. Re-emitting just what the reader models would drop
//! those blocks and the frame pointers they carry, so the writer reads the whole directory,
//! finds every entry in it, and patches only the three numbers a rewrite changes.
//!
//! That is what makes the output trustworthy: every byte the caller did not ask to change is
//! the source's own byte, and `verify` can say so section by section.

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::container::{
    self, Container, FRAME_BASE, HEADER_SIZE, TRAILER_HEADER_SIZE, TRAILER_POINTER_AT,
};
use crate::info;

/// The level the catalog compresses rows with, so a rewritten save is compressed the way the
/// rest of the tool compresses. It is also what keeps a rewrite of an unchanged save close to
/// the source's own size: the game writes its frames the same way.
const LEVEL: i32 = 1;

/// What starts the name of the staging file a write goes to before it is renamed into place, so
/// a failure part-way never leaves a half-written save under the target name. It is a constant
/// rather than the output's own name so that a long but valid output name cannot make the
/// staging name too long for the filesystem.
const STAGING_PREFIX: &str = ".fm-scoutr-";

/// What ends the name of the staging file.
const WRITING_SUFFIX: &str = ".writing";

/// The reader's own bounds, repeated because this module decompresses the directory on its own
/// path: the reader keeps the payload to itself, and reading it twice must not become a way to
/// expand past what the file could hold.
const MAX_TRAILER_BYTES: usize = 64 * 1024 * 1024;
const MAX_SAVE_NAME_BYTES: u32 = 4096;
const MAX_ENTRY_NAME_BYTES: u32 = 256;
const MAX_BLOCK_NAME_BYTES: u32 = 4096;
const MAX_ENTRIES: usize = 1_000_000;

/// Every number the directory holds is a u64, written little-endian.
const U64_BYTES: usize = 8;
/// A directory entry is a name, an extension and five of those numbers, of which the last two
/// are kept without being explained.
const ENTRY_TAIL_BYTES: usize = 40;

/// Files are copied a chunk at a time, so rewriting a 160 MB save does not need 160 MB.
const COPY_CHUNK_BYTES: usize = 1 << 20;

/// What can go wrong while writing a save, or checking one that was written.
#[derive(Debug)]
pub enum Error {
    /// The save could not be read, or the new file could not be written.
    Container(container::Error),
    /// The caller asked for something this save cannot do: an edit of a section it does not
    /// list, an empty replacement, one section edited twice, or an output that is the source.
    /// Nothing was written.
    Refused(String),
    /// A written save differs from its source somewhere it must not.
    Mismatch(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Container(error) => error.fmt(f),
            Error::Refused(message) | Error::Mismatch(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Container(error) => Some(error),
            Error::Refused(_) | Error::Mismatch(_) => None,
        }
    }
}

impl From<container::Error> for Error {
    fn from(error: container::Error) -> Self {
        Error::Container(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Container(container::Error::Io(error))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// One section's new decompressed bytes, replacing the section whole.
#[derive(Debug, Clone)]
pub struct SectionEdit {
    pub name: String,
    pub decompressed: Vec<u8>,
}

/// What a rewrite changes: one save, one output file, and the sections to replace.
///
/// Constructing this writes nothing; [`Rewrite::run`] is what reads the source and writes the
/// output. The edits borrow their replacement bytes, because an edited section can be as large
/// as the save itself.
pub struct Rewrite<'a> {
    pub source: &'a Path,
    pub out: &'a Path,
    pub edits: &'a [SectionEdit],
    pub existing: Existing,
}

/// What a rewrite wrote.
#[derive(Debug, Clone)]
pub struct Report {
    /// How many directory entries the output lists, per-match files included.
    pub entries: usize,
    /// The output file's size in bytes.
    pub bytes: u64,
    /// The sections replaced, in the order the edits were given.
    pub replaced: Vec<String>,
}

/// The bytes of one section a caller means to have changed, as ranges of the section's
/// decompressed bytes. `verify` allows a difference only inside these.
#[derive(Debug, Clone)]
pub struct EditRange {
    pub name: String,
    pub ranges: Vec<Range<u64>>,
}

/// What a rewrite may do with a file that already sits at the output path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Existing {
    /// Refuse: an output that already exists is a mistake, not a destination.
    Refuse,
    /// Replace it. The replacement only happens once the new save has been written, opened
    /// as a save, and renamed, so a failed write leaves the existing file alone.
    Replace,
}

/// Rewrite `source` into `out`, replacing the sections `edits` names.
///
/// Unedited frames are copied verbatim, so a section nobody edited cannot drift. The source is
/// never opened for writing, and the output is written to a uniquely named staging file beside
/// it and renamed into place, so a failure part-way leaves no half-written save. An output that
/// already exists is refused rather than replaced; [`rewrite_with`] is how a caller says
/// otherwise. Nothing here checks the output beyond its opening as a save: run [`verify`] for
/// that, which is what says the edit changed only what it meant to, or use [`rewrite_checked`]
/// to run it before the output is published.
pub fn rewrite(source: &Path, out: &Path, edits: &[SectionEdit]) -> Result<Report> {
    rewrite_with(source, out, edits, Existing::Refuse)
}

/// Write `out` from `source`, replacing a file that is already there only when told to.
pub fn rewrite_with(
    source: &Path,
    out: &Path,
    edits: &[SectionEdit],
    existing: Existing,
) -> Result<Report> {
    Rewrite {
        source,
        out,
        edits,
        existing,
    }
    .run()
}

/// Write `out` from `source` like [`rewrite_with`], but hand the staged candidate to `check`
/// before it is published.
///
/// `check` is called once, with the path of a file that has been written, synced, and opened as
/// a save, and that nothing else names yet. If it returns an error the candidate is deleted and
/// `out` is left exactly as it was, whether or not it existed; only a candidate `check` accepts
/// is put at `out`. This is where a caller's own verification of the output belongs, because a
/// check made after [`rewrite_with`] returns finds the output already published.
pub fn rewrite_checked(
    source: &Path,
    out: &Path,
    edits: &[SectionEdit],
    existing: Existing,
    check: impl FnOnce(&Path) -> Result<()>,
) -> Result<Report> {
    Rewrite {
        source,
        out,
        edits,
        existing,
    }
    .run_checked(check)
}

impl Rewrite<'_> {
    /// Write the output file.
    pub fn run(&self) -> Result<Report> {
        self.run_checked(|_| Ok(()))
    }

    /// Write the output file, running `check` on the staged candidate before it is published.
    pub fn run_checked(&self, check: impl FnOnce(&Path) -> Result<()>) -> Result<Report> {
        // The reader's open is what vouches for the source: a directory this writer would
        // patch has to be one the reader can read, or the offsets it holds mean nothing.
        let source = Container::open(self.source)?;
        if same_file(source.path(), self.out)? {
            return Err(Error::Refused(format!(
                "{} is the save being rewritten, and writing a save over its own source \
                 would destroy it",
                self.out.display()
            )));
        }
        if self.existing == Existing::Refuse && self.out.exists() {
            return Err(self.refuse_existing());
        }
        let mut file = File::open(source.path())?;
        let plan = self.plan(&source, &mut file)?;
        // The staging file is owned by this call and removed when it is dropped, so every early
        // return below leaves nothing beside the output; only a successful publication keeps it.
        let staging = staging_file(self.out)?;
        let bytes = self.write(staging.as_file(), &source, &mut file, &plan)?;
        // A trailer we assembled wrongly is caught here, before it replaces anything.
        if let Err(error) = Container::open(staging.path()) {
            return Err(Error::Refused(format!(
                "the rewritten save does not open as a save, so nothing was replaced: {error}"
            )));
        }
        check(staging.path())?;
        match self.existing {
            // Publishing without replacing is what makes the refusal hold when the output
            // appeared after the early check above, which only exists to explain itself.
            Existing::Refuse => staging.persist_noclobber(self.out).map_err(|error| {
                if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                    self.refuse_existing()
                } else {
                    error.error.into()
                }
            })?,
            Existing::Replace => staging.persist(self.out).map_err(|error| error.error)?,
        };
        Ok(Report {
            entries: source.entries.len(),
            bytes,
            replaced: self.edits.iter().map(|edit| edit.name.clone()).collect(),
        })
    }

    /// The refusal for an output that is already there and may not be replaced.
    fn refuse_existing(&self) -> Error {
        Error::Refused(format!(
            "{} already exists, and a patch writes a new save rather than replacing one; \
             delete it, choose another --out, or pass --force to replace it",
            self.out.display()
        ))
    }

    /// Read the source's directory and work out every byte the write pass needs that is not
    /// a verbatim copy.
    fn plan(&self, source: &Container, file: &mut File) -> Result<Plan> {
        let payload = read_payload(file, source)?;
        let directory = parse_directory(&payload)?;
        check_directory_agrees(&directory, source)?;
        let replacements = self.replacements(source)?;
        let patched = patch_payload(&payload, &directory, &replacements)?;
        let trailer = compress(&patched, "the save directory")?;
        let trailer_offset = shifted(&replacements, source.trailer_offset)?;
        let mut header = read_at(file, 0, HEADER_SIZE as usize)?;
        put_u64(
            &mut header,
            TRAILER_POINTER_AT as usize,
            trailer_offset - TRAILER_POINTER_AT,
        );
        let trailer_header = read_at(file, source.trailer_offset, TRAILER_HEADER_SIZE as usize)?;
        Ok(Plan {
            header,
            trailer_header,
            trailer,
            replacements,
        })
    }

    /// The compressed frame each edit becomes, refusing edits the save cannot carry.
    fn replacements(&self, source: &Container) -> Result<Vec<Replacement>> {
        let mut replacements: Vec<Replacement> = Vec::with_capacity(self.edits.len());
        for edit in self.edits {
            if edit.decompressed.is_empty() {
                return Err(Error::Refused(format!(
                    "the replacement for {:?} is empty, and a section with no bytes is not a \
                     section",
                    edit.name
                )));
            }
            let entry = source.entry(&edit.name).ok_or_else(|| {
                Error::Refused(format!(
                    "the save lists no section named {:?}, so there is nothing to replace",
                    edit.name
                ))
            })?;
            if replacements
                .iter()
                .any(|replacement| replacement.frame_offset == entry.frame_offset)
            {
                return Err(Error::Refused(format!(
                    "the edits replace {:?} twice, and one frame can only hold one section",
                    edit.name
                )));
            }
            let compressed = compress(&edit.decompressed, &format!("section {:?}", edit.name))?;
            replacements.push(Replacement {
                name: edit.name.clone(),
                frame_offset: entry.frame_offset,
                old_len: entry.compressed_size,
                compressed_len: compressed.len() as u64,
                decompressed_len: edit.decompressed.len() as u64,
                compressed,
            });
        }
        Ok(replacements)
    }

    /// Write the whole staging file, and return its size.
    fn write(
        &self,
        staging: &File,
        source: &Container,
        file: &mut File,
        plan: &Plan,
    ) -> Result<u64> {
        let mut out = BufWriter::with_capacity(COPY_CHUNK_BYTES, staging);
        let mut buffer = vec![0u8; COPY_CHUNK_BYTES];
        out.write_all(&plan.header)?;
        let mut cursor = HEADER_SIZE;
        for entry in source.entries() {
            let replacement = plan
                .replacements
                .iter()
                .find(|replacement| replacement.frame_offset == entry.frame_offset);
            // The bytes before this entry belong to no entry, so they are copied as they are:
            // a gap holds frames the directory never named, and it is the save's data too.
            let gap = entry.frame_offset.checked_sub(cursor).ok_or_else(|| {
                Error::Refused(format!(
                    "the directory entry {:?} starts at {} and the previous one ends at {cursor}",
                    entry.name, entry.frame_offset
                ))
            })?;
            copy(file, &mut out, cursor, gap, &mut buffer)?;
            match replacement {
                Some(replacement) => out.write_all(&replacement.compressed)?,
                None => copy(
                    file,
                    &mut out,
                    entry.frame_offset,
                    entry.compressed_size,
                    &mut buffer,
                )?,
            }
            cursor = entry.frame_end();
        }
        let tail = source.trailer_offset.checked_sub(cursor).ok_or_else(|| {
            Error::Refused(format!(
                "the save's last frame ends at {cursor}, past the directory at {}",
                source.trailer_offset
            ))
        })?;
        copy(file, &mut out, cursor, tail, &mut buffer)?;
        out.write_all(&plan.trailer_header)?;
        out.write_all(&plan.trailer)?;
        out.flush()?;
        // A save the game writes is the player's alone, so the output takes the source's
        // permissions, read from the file already open, rather than whatever the umask would
        // hand a new file.
        staging.set_permissions(file.metadata()?.permissions())?;
        // The rename is what puts this file where the game looks, so the bytes have to be on
        // disk before the name says they are; otherwise a crash leaves a save that is named
        // and empty.
        staging.sync_all()?;
        Ok(staging.metadata()?.len())
    }
}

/// Compare `source` with the save `rewrite` wrote from it.
///
/// Every directory entry must be the same entry in the same order, an unedited section must
/// keep its bytes and its schema number, and an edited one may differ from the source's only
/// inside the ranges `expected` allows. An entry not named in `expected` that differs is a
/// failure, so an empty `expected` is how a caller says "nothing may have moved".
/// Each half-open interval must lie inside its source section (empty intervals, including at
/// EOF, are valid); these are allowed differences, not a requirement that every byte changed.
pub fn verify(source: &Path, out: &Path, expected: &[EditRange]) -> Result<()> {
    let before = Container::open(source)?;
    let after = Container::open(out)?;
    if before.save_name != after.save_name {
        return Err(Error::Mismatch(format!(
            "the source holds the save name {:?} and the output holds {:?}",
            before.save_name, after.save_name
        )));
    }
    headers_agree(&before, &after)?;
    let ranges = expected_ranges(&before, expected)?;
    entries_agree(&before, &after)?;
    for (mine, theirs) in before.entries().zip(after.entries()) {
        let label = format!("{}{}", mine.name, mine.extension);
        let source_bytes = before.decompress_entry(mine, &label)?;
        let output_bytes = after.decompress_entry(theirs, &label)?;
        match ranges.get(mine.name.as_str()) {
            Some(allowed) => {
                let size = source_bytes.len() as u64;
                for range in *allowed {
                    if range.start > range.end || range.end > size {
                        return Err(Error::Refused(format!(
                            "verification range {}..{} for {:?} is not within its {size} decompressed source bytes",
                            range.start, range.end, mine.name
                        )));
                    }
                }
                if source_bytes.len() != output_bytes.len() {
                    return Err(Error::Mismatch(format!(
                        "section {:?} is {} bytes in the source and {} in the output, and a \
                         range of source bytes cannot describe a change of length",
                        mine.name,
                        source_bytes.len(),
                        output_bytes.len()
                    )));
                }
                if let Some(at) = first_outside(&source_bytes, &output_bytes, allowed) {
                    return Err(Error::Mismatch(format!(
                        "section {:?} differs at byte {at}, outside the ranges the caller \
                         allowed",
                        mine.name
                    )));
                }
            }
            None => {
                if let Some(at) = first_outside(&source_bytes, &output_bytes, &[]) {
                    return Err(Error::Mismatch(format!(
                        "the entry {label:?} was not edited but differs at byte {at}"
                    )));
                }
                // Bytes that are equal carry the same schema, but reading the schema is what
                // says both still start with a section header, which the game reads first.
                if mine.is_section() {
                    let ours = info::section_schema(&source_bytes, &mine.extension)?;
                    let written = info::section_schema(&output_bytes, &theirs.extension)?;
                    if ours != written {
                        return Err(Error::Mismatch(format!(
                            "section {:?} declares schema {ours} in the source and {written} in \
                             the output",
                            mine.name
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// One entry of the directory as the file writes it, with where its three numbers sit in the
/// payload, so a rewrite can patch them without re-serializing a byte of anything else.
#[derive(Debug)]
struct EntryRef {
    name: String,
    extension: String,
    /// Where the entry's frame offset begins inside the directory payload.
    at: usize,
    frame_offset: u64,
    compressed_size: u64,
    decompressed_size: u64,
}

impl EntryRef {
    fn frame_end(&self) -> u64 {
        self.frame_offset.saturating_add(self.compressed_size)
    }
}

/// Every entry the directory holds, and how many of them come before its first named block.
#[derive(Debug)]
struct Directory {
    entries: Vec<EntryRef>,
    root: usize,
}

/// A section to replace, with the compression of its replacement and what that changes.
struct Replacement {
    name: String,
    frame_offset: u64,
    old_len: u64,
    compressed_len: u64,
    decompressed_len: u64,
    compressed: Vec<u8>,
}

/// The parts of the output that are not copied from the source.
struct Plan {
    header: Vec<u8>,
    trailer_header: Vec<u8>,
    trailer: Vec<u8>,
    replacements: Vec<Replacement>,
}

/// Where a source frame lands in the output: a replaced frame before it moves it by the change
/// in that frame's compressed size, and a frame at the same offset is that frame itself.
fn shifted(replacements: &[Replacement], offset: u64) -> Result<u64> {
    let mut moved = i128::from(offset);
    for replacement in replacements {
        if replacement.frame_offset < offset {
            moved += i128::from(replacement.compressed_len) - i128::from(replacement.old_len);
        }
    }
    u64::try_from(moved).map_err(|_| {
        Error::Refused(format!(
            "the frame at {offset} does not land inside the rewritten save"
        ))
    })
}

/// Patch every entry's frame offset, compressed size and decompressed size in the directory.
fn patch_payload(
    payload: &[u8],
    directory: &Directory,
    replacements: &[Replacement],
) -> Result<Vec<u8>> {
    let mut patched = payload.to_vec();
    let mut matched = vec![false; replacements.len()];
    for entry in &directory.entries {
        let replacement = replacements
            .iter()
            .position(|replacement| replacement.frame_offset == entry.frame_offset);
        if let Some(index) = replacement {
            matched[index] = true;
        }
        let (compressed, decompressed) = match replacement {
            Some(index) => (
                replacements[index].compressed_len,
                replacements[index].decompressed_len,
            ),
            None => (entry.compressed_size, entry.decompressed_size),
        };
        let offset = shifted(replacements, entry.frame_offset)?;
        let relative = offset.checked_sub(FRAME_BASE).ok_or_else(|| {
            Error::Refused(format!(
                "the frame at {offset} would land inside the save's {HEADER_SIZE}-byte header"
            ))
        })?;
        put_u64(&mut patched, entry.at, relative);
        put_u64(&mut patched, entry.at + U64_BYTES, compressed);
        put_u64(&mut patched, entry.at + 2 * U64_BYTES, decompressed);
    }
    if let Some(missing) = matched.iter().position(|found| !found) {
        return Err(Error::Refused(format!(
            "the save directory holds no entry for the frame at {}, which the reader lists",
            replacements[missing].name
        )));
    }
    Ok(patched)
}

/// Read the whole directory payload, which is the only part of a save read here rather than
/// copied.
fn read_payload(file: &mut File, source: &Container) -> Result<Vec<u8>> {
    let at = source.trailer_offset + TRAILER_HEADER_SIZE;
    let length = usize::try_from(source.file_size().saturating_sub(at)).map_err(|_| {
        Error::Refused("the save's directory is larger than this machine can read".into())
    })?;
    let compressed = read_at(file, at, length)?;
    zstd::bulk::decompress(&compressed, MAX_TRAILER_BYTES).map_err(|error| {
        Error::Container(container::Error::Zstd(format!(
            "the save directory: {error}"
        )))
    })
}

/// The directory as written: the save name, the root entries, then the named blocks, then a
/// zero word. Only the root entries are what the reader lists; the blocks hold the per-match
/// archives, whose frame pointers still have to move with the frames they name.
fn parse_directory(payload: &[u8]) -> Result<Directory> {
    let (_, after_name) = length_prefixed(payload, 0, MAX_SAVE_NAME_BYTES)?;
    let mut at = after_name;
    let root =
        usize::try_from(u32_at(payload, at).ok_or_else(|| {
            Error::Refused("the save directory ends before its entry count".into())
        })?)
        .map_err(|_| Error::Refused("the save directory claims more entries than exist".into()))?;
    at += 4;
    if root > MAX_ENTRIES {
        return Err(Error::Refused(format!(
            "the save directory claims {root} entries, more than the {MAX_ENTRIES} this writer \
             reads"
        )));
    }
    let mut entries = Vec::new();
    for _ in 0..root {
        entries.push(entry_at(payload, &mut at)?);
    }
    loop {
        // A directory without blocks, or whose blocks the game never wrote, ends where the
        // payload ends; the reader stops at either, so both are readable directories.
        if at == payload.len() {
            break;
        }
        let ident = u32_at(payload, at).ok_or_else(|| {
            Error::Refused(format!(
                "the save directory holds {} bytes after its entries, fewer than a named block \
                 needs",
                payload.len() - at
            ))
        })?;
        at += 4;
        if ident == 0 {
            break;
        }
        let (_, after_block_name) = length_prefixed(payload, at, MAX_BLOCK_NAME_BYTES)?;
        at = after_block_name;
        let count = usize::try_from(u32_at(payload, at).ok_or_else(|| {
            Error::Refused("the save directory's block ends before its entry count".into())
        })?)
        .map_err(|_| Error::Refused("a directory block claims more entries than exist".into()))?;
        at += 4;
        for _ in 0..count {
            entries.push(entry_at(payload, &mut at)?);
            if entries.len() > MAX_ENTRIES {
                return Err(Error::Refused(format!(
                    "the save directory holds more than the {MAX_ENTRIES} entries this writer \
                     reads"
                )));
            }
        }
    }
    if at != payload.len() {
        return Err(Error::Refused(format!(
            "the save directory holds {} bytes after its end, which this writer does not \
             understand",
            payload.len() - at
        )));
    }
    Ok(Directory { entries, root })
}

/// One directory entry, which is a name, a four-character extension, and five u64s.
fn entry_at(payload: &[u8], at: &mut usize) -> Result<EntryRef> {
    let start = *at;
    let (name, after_name) = length_prefixed(payload, start, MAX_ENTRY_NAME_BYTES)?;
    let (extension, after_extension) = length_prefixed(payload, after_name, 4)?;
    if extension.len() != 4 {
        return Err(Error::Refused(format!(
            "the directory entry at {start} has a {}-character extension, not the four a save \
             writes",
            extension.len()
        )));
    }
    let tail = after_extension;
    let end = tail + ENTRY_TAIL_BYTES;
    if end > payload.len() {
        return Err(Error::Refused(format!(
            "the directory entry at {start} runs past the directory"
        )));
    }
    let number = |at: usize| u64_at(payload, at).expect("the entry ends inside the payload");
    *at = end;
    Ok(EntryRef {
        name: name.to_owned(),
        extension: extension.to_owned(),
        at: tail,
        frame_offset: FRAME_BASE + number(tail),
        compressed_size: number(tail + U64_BYTES),
        decompressed_size: number(tail + 2 * U64_BYTES),
    })
}

/// This writer's reading of the directory against the reader's, so a patch can never land on a
/// field the reader read differently.
fn check_directory_agrees(directory: &Directory, source: &Container) -> Result<()> {
    let mut root: Vec<&EntryRef> = directory.entries[..directory.root].iter().collect();
    let listed: Vec<&container::DirectoryEntry> = source.entries().collect();
    if root.len() != listed.len() {
        return Err(Error::Refused(format!(
            "the save directory holds {} entries before its named blocks and the reader lists \
             {}",
            root.len(),
            listed.len()
        )));
    }
    root.sort_by_key(|entry| entry.frame_offset);
    for (mine, theirs) in root.iter().zip(&listed) {
        let agrees = mine.name == theirs.name
            && mine.extension == theirs.extension
            && mine.frame_offset == theirs.frame_offset
            && mine.compressed_size == theirs.compressed_size
            && mine.decompressed_size == theirs.decompressed_size;
        if !agrees {
            return Err(Error::Refused(format!(
                "this writer reads the directory entry at {} as {}{}, and the reader reads it \
                 as {}{}; refusing to patch a directory the two of them disagree about",
                mine.at, mine.name, mine.extension, theirs.name, theirs.extension
            )));
        }
    }
    // The reader never checks the blocks' frames, so their being inside the frame area is what
    // says the writer found the blocks' fields where the game put them.
    for entry in &directory.entries[directory.root..] {
        if entry.frame_offset < HEADER_SIZE || entry.frame_end() > source.trailer_offset {
            return Err(Error::Refused(format!(
                "the directory's block entry {:?} names the bytes {}..{}, outside the save's \
                 frame area",
                entry.name,
                entry.frame_offset,
                entry.frame_end()
            )));
        }
    }
    Ok(())
}

fn expected_ranges<'a>(
    before: &Container,
    expected: &'a [EditRange],
) -> Result<HashMap<&'a str, &'a [Range<u64>]>> {
    let mut ranges = HashMap::with_capacity(expected.len());
    for edit in expected {
        if before.entry(&edit.name).is_none() {
            return Err(Error::Refused(format!(
                "the verification names {:?}, which the save does not list as a section",
                edit.name
            )));
        }
        if ranges
            .insert(edit.name.as_str(), edit.ranges.as_slice())
            .is_some()
        {
            return Err(Error::Refused(format!(
                "the verification names {:?} twice, and one section has one set of ranges",
                edit.name
            )));
        }
    }
    Ok(ranges)
}

/// The header may differ only where the trailer pointer sits: a replaced frame moves the
/// directory, and the pointer is what says where it moved to.
fn headers_agree(before: &Container, after: &Container) -> Result<()> {
    let ours = read_at(&mut File::open(before.path())?, 0, HEADER_SIZE as usize)?;
    let written = read_at(&mut File::open(after.path())?, 0, HEADER_SIZE as usize)?;
    let pointer = TRAILER_POINTER_AT as usize..TRAILER_POINTER_AT as usize + U64_BYTES;
    for at in 0..ours.len() {
        if pointer.contains(&at) {
            continue;
        }
        if ours[at] != written[at] {
            return Err(Error::Mismatch(format!(
                "the output's header differs from the source's at byte {at}"
            )));
        }
    }
    Ok(())
}

/// The two saves must list the same entries, by name and extension, in the same order.
fn entries_agree(before: &Container, after: &Container) -> Result<()> {
    let listed: Vec<(&str, &str)> = before
        .entries()
        .map(|entry| (entry.name.as_str(), entry.extension.as_str()))
        .collect();
    let written: Vec<(&str, &str)> = after
        .entries()
        .map(|entry| (entry.name.as_str(), entry.extension.as_str()))
        .collect();
    for (index, (mine, theirs)) in listed.iter().zip(&written).enumerate() {
        if mine != theirs {
            return Err(Error::Mismatch(format!(
                "the output lists {}{} where the source lists {}{}, at position {index}",
                theirs.0, theirs.1, mine.0, mine.1
            )));
        }
    }
    if listed.len() != written.len() {
        return Err(Error::Mismatch(format!(
            "the output lists {} entries and the source lists {}",
            written.len(),
            listed.len()
        )));
    }
    Ok(())
}

/// The first byte of two sections that differs where the caller's ranges do not allow it. With
/// no ranges it is the first byte at all, which is how an unedited section is compared.
fn first_outside(before: &[u8], after: &[u8], allowed: &[Range<u64>]) -> Option<u64> {
    let common = before.len().min(after.len());
    let inside = |at: usize| {
        let at = at as u64;
        allowed.iter().any(|range| range.contains(&at))
    };
    match (0..common).find(|at| before[*at] != after[*at] && !inside(*at)) {
        Some(at) => Some(at as u64),
        None if before.len() != after.len() => Some(common as u64),
        None => None,
    }
}

/// A new, uniquely named file beside `out`, which the write goes to before it is put in place.
///
/// It sits in the output's own folder so publishing it is a rename within one filesystem, and
/// its name is a short constant plus a random part, so two writes to one folder never share a
/// staging file and the name stays valid however long the output's own name is.
fn staging_file(out: &Path) -> Result<tempfile::NamedTempFile> {
    out.file_name()
        .ok_or_else(|| Error::Refused(format!("{} names no file to write", out.display())))?;
    let folder = match out.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    Ok(tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .suffix(WRITING_SUFFIX)
        .tempfile_in(folder)?)
}

/// Whether two paths name one file, resolving an output that does not exist yet against the
/// folder it would be made in.
pub(super) fn same_file(source: &Path, out: &Path) -> Result<bool> {
    Ok(resolve(source)? == resolve(out)?)
}

fn resolve(path: &Path) -> Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(canonical) => Ok(canonical),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let folder = match path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent,
                _ => Path::new("."),
            };
            let name = path
                .file_name()
                .ok_or_else(|| Error::Refused(format!("{} names no file", path.display())))?;
            Ok(fs::canonicalize(folder)?.join(name))
        }
        Err(error) => Err(error.into()),
    }
}

fn compress(bytes: &[u8], what: &str) -> Result<Vec<u8>> {
    zstd::bulk::compress(bytes, LEVEL)
        .map_err(|error| Error::Container(container::Error::Zstd(format!("{what}: {error}"))))
}

fn read_at(file: &mut File, at: u64, length: usize) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = vec![0u8; length];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Copy `length` source bytes from `at`, a chunk at a time, so a save is never held whole.
fn copy(
    source: &mut File,
    out: &mut impl Write,
    at: u64,
    length: u64,
    buffer: &mut [u8],
) -> Result<()> {
    if length == 0 {
        return Ok(());
    }
    source.seek(SeekFrom::Start(at))?;
    let mut left = length;
    while left > 0 {
        let wanted = left.min(buffer.len() as u64) as usize;
        source.read_exact(&mut buffer[..wanted])?;
        out.write_all(&buffer[..wanted])?;
        left -= wanted as u64;
    }
    Ok(())
}

fn u32_at(buf: &[u8], at: usize) -> Option<u32> {
    buf.get(at..at + 4)
        .map(|bytes| u32::from_le_bytes(bytes.try_into().expect("4 bytes")))
}

fn u64_at(buf: &[u8], at: usize) -> Option<u64> {
    buf.get(at..at + 8)
        .map(|bytes| u64::from_le_bytes(bytes.try_into().expect("8 bytes")))
}

fn put_u64(buf: &mut [u8], at: usize, value: u64) {
    buf[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

/// A u32 length followed by that many UTF-8 bytes; returns the text and the offset after it.
///
/// The reader keeps its copy of this private, and the writer has to read the same strings to
/// find the fields after them; a second reading of one format is what lets each say what it
/// found and disagree out loud, which `check_directory_agrees` then does.
fn length_prefixed(buf: &[u8], at: usize, max: u32) -> Result<(&str, usize)> {
    let length = u32_at(buf, at).ok_or_else(|| {
        Error::Refused(format!(
            "the directory's string length at {at} runs past it"
        ))
    })?;
    if length > max {
        return Err(Error::Refused(format!(
            "the directory's string at {at} claims {length} bytes, more than the {max} allowed"
        )));
    }
    let start = at + 4;
    let end = start + length as usize;
    let bytes = buf
        .get(start..end)
        .ok_or_else(|| Error::Refused(format!("the directory's string at {at} runs past it")))?;
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Refused(format!("the directory's string at {at} is not UTF-8")))?;
    Ok((text, end))
}

#[cfg(test)]
mod tests;
