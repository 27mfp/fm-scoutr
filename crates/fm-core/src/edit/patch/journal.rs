//! The patch journal: what a patch wrote, and how to put those bytes back.
//!
//! A journal is JSONL so a person can read it and a failure names one line. The first line is a
//! header naming the save the patch read, the save it wrote, both files' SHA-256 digests and the
//! UTC moment; every following line is one edit with the field's uid, name, section, offset,
//! width and the bytes either side of the write. Undo refuses to touch a file whose digest no
//! longer matches the journal, so a save the game has played past is not quietly unmade.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::container::{Container, Error, Result};
use crate::rewrite::{self, EditRange, Existing, SectionEdit};

use crate::info::SaveInfo;
use crate::scan::MISSING_REFERENCE;

use super::{Edit, Field, FieldValue, GameDb, SECTION};

/// The `kind` word on the first line.
pub const HEADER_KIND: &str = "patch";

/// The `kind` word on every edit line.
pub const EDIT_KIND: &str = "edit";

/// What a journal says about the two saves it ties together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub source: String,
    pub output: String,
    pub source_sha256: String,
    pub output_sha256: String,
    /// A UTC stamp in the backup module's own order: `20261128T101112123Z`.
    pub timestamp: String,
}

/// One edit as a journal records it: enough to write the `before` bytes back without a layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditRecord {
    pub uid: u32,
    pub field: String,
    pub section: String,
    pub offset: u64,
    pub width: u8,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

impl EditRecord {
    /// The record of one applied edit, named the way the reader names the field.
    pub fn new(uid: u32, field: &str, edit: &Edit) -> Self {
        Self {
            uid,
            field: field.to_owned(),
            section: edit.section.to_owned(),
            offset: edit.offset,
            width: edit.width,
            before: edit.before.clone(),
            after: edit.after.clone(),
        }
    }

    /// The offset range this edit may have touched.
    fn range(&self) -> std::ops::Range<u64> {
        self.offset..self.offset + u64::from(self.width)
    }

    /// A record that a journal can safely act on: a known field, the one section a patch writes,
    /// and before/after bytes that fill the width it claims.
    fn validate(&self) -> Result<()> {
        if self.section != SECTION {
            return Err(Error::Patch(format!(
                "the journal names section {:?}; a patch writes only {SECTION:?}",
                self.section
            )));
        }
        let Some(field) = Field::named(&self.field) else {
            return Err(Error::Patch(format!(
                "the journal names the field {:?}, which this build does not write",
                self.field
            )));
        };
        if field.width() != self.width {
            return Err(Error::Patch(format!(
                "the journal says {} is {} byte(s) wide, and this build writes it as {}",
                self.field,
                self.width,
                field.width()
            )));
        }
        if self.width == 0 || self.width > 8 {
            return Err(Error::Patch(format!(
                "the journal claims a {}-byte field at offset {}, which is not a fixed-width \
                 number this writer understands",
                self.width, self.offset
            )));
        }
        if self.before.len() != self.width as usize || self.after.len() != self.width as usize {
            return Err(Error::Patch(format!(
                "the journal's edit at offset {} is {} byte(s) wide and carries {} before and {} \
                 after bytes",
                self.offset,
                self.width,
                self.before.len(),
                self.after.len()
            )));
        }
        Ok(())
    }
}

/// A patch's whole record, as written to one JSONL file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Journal {
    pub header: Header,
    pub edits: Vec<EditRecord>,
}

impl Journal {
    /// The journal of a patch whose output has already been written. Both digests are read from
    /// the files, so the journal names what is actually on disk rather than what was intended.
    pub fn for_patch(source: &Path, output: &Path, edits: Vec<EditRecord>) -> Result<Self> {
        if edits.is_empty() {
            return Err(Error::Patch(
                "a patch journal needs at least one edit".into(),
            ));
        }
        Ok(Self {
            header: Header {
                source: display_path(source),
                output: display_path(output),
                source_sha256: sha256_file(source)?,
                output_sha256: sha256_file(output)?,
                timestamp: crate::backup::timestamp(SystemTime::now()),
            },
            edits,
        })
    }

    /// Write the journal atomically: a temporary file beside it, then a rename into place.
    pub fn write(&self, path: &Path) -> Result<()> {
        let mode = if self
            .edits
            .iter()
            .any(|e| matches!(Field::named(&e.field), Some(Field::Name(_))))
        {
            Existing::Refuse
        } else {
            Existing::Replace
        };
        self.write_as(path, mode)
    }

    pub(super) fn write_as(&self, path: &Path, mode: Existing) -> Result<()> {
        let folder = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let mut staging = tempfile::Builder::new()
            .prefix(".fm-scoutr-journal-")
            .suffix(".writing")
            .tempfile_in(folder)?;
        writeln!(staging, "{}", self.header_json())?;
        for edit in &self.edits {
            writeln!(staging, "{}", edit_json(edit))?;
        }
        staging.flush()?;
        staging.as_file().sync_all()?;
        match mode {
            Existing::Refuse => staging.persist_noclobber(path),
            Existing::Replace => staging.persist(path),
        }
        .map_err(|error| Error::Io(error.error))?;
        Ok(())
    }

    /// Read and validate a journal. A line's number is part of every error, because a journal is
    /// data a person may have edited.
    pub fn read(path: &Path) -> Result<Self> {
        let reader = BufReader::new(File::open(path).map_err(|error| {
            Error::Patch(format!(
                "the journal {} could not be read: {error}",
                path.display()
            ))
        })?);
        let mut header = None;
        let mut edits = Vec::new();
        for (index, line) in reader.lines().enumerate() {
            let number = index + 1;
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let value: Value = serde_json::from_str(&line).map_err(|error| {
                Error::Patch(format!(
                    "the journal {} line {number} is not JSON: {error}",
                    path.display()
                ))
            })?;
            let kind = value.get("kind").and_then(Value::as_str).ok_or_else(|| {
                Error::Patch(format!(
                    "the journal {} line {number} has no \"kind\" word",
                    path.display()
                ))
            })?;
            if header.is_none() {
                if kind != HEADER_KIND {
                    return Err(Error::Patch(format!(
                        "the journal {} line {number} is a {kind:?} line; the first line must be \
                         the {HEADER_KIND:?} header",
                        path.display()
                    )));
                }
                header = Some(parse_header(&value, path, number)?);
                continue;
            }
            if kind != EDIT_KIND {
                return Err(Error::Patch(format!(
                    "the journal {} line {number} is a {kind:?} line; every line after the header \
                     must be {EDIT_KIND:?}",
                    path.display()
                )));
            }
            let edit = parse_edit(&value, path, number)?;
            edit.validate()?;
            edits.push(edit);
        }
        let header = header
            .ok_or_else(|| Error::Patch(format!("the journal {} is empty", path.display())))?;
        if edits.is_empty() {
            return Err(Error::Patch(format!(
                "the journal {} records no edits, so there is nothing to undo",
                path.display()
            )));
        }
        Ok(Self { header, edits })
    }

    /// Put the journal's `before` bytes back into a copy of the journaled output.
    ///
    /// The output's current digest must equal the header's, and each edit's offset must still
    /// hold the `after` bytes, so the file being undone is the one the journal wrote. The rewrite
    /// is verified against the journaled output with only the journaled ranges allowed, and every
    /// restored field is decoded from the written save before it is published.
    pub fn undo(&self, out: &Path, force: bool) -> Result<UndoReport> {
        let output = PathBuf::from(&self.header.output);
        if !output.is_file() {
            return Err(Error::Patch(format!(
                "the journaled output {} is not there, so there is nothing to undo",
                output.display()
            )));
        }
        if same_file(out, &output) {
            return Err(Error::Patch(format!(
                "{} is the journaled output; undo writes a new save rather than replacing one, \
                 so choose another --out",
                out.display()
            )));
        }
        if !force && same_file(out, Path::new(&self.header.source)) {
            return Err(Error::Patch(format!(
                "{} is the save the patch read; undo writes a new save rather than replacing its \
                 source, so choose another --out or pass --force",
                out.display()
            )));
        }
        let actual = sha256_file(&output)?;
        if actual != self.header.output_sha256 {
            return Err(Error::Patch(format!(
                "{} now hashes to {actual}, and the journal records {}; refusing to undo a file \
                 this journal did not write",
                output.display(),
                self.header.output_sha256
            )));
        }

        let container = Container::open(&output)?;
        if container.entry(SECTION).is_none() {
            return Err(Error::Patch(format!(
                "the journaled output {} lists no {SECTION:?} section",
                output.display()
            )));
        }
        let mut edited = checked_section(&container, &self.edits, false)?;
        let mut ranges = Vec::with_capacity(self.edits.len());
        for edit in &self.edits {
            let at = usize::try_from(edit.offset).map_err(|_| {
                Error::Patch(format!(
                    "the journal's offset {} does not fit this machine's address space",
                    edit.offset
                ))
            })?;
            let end = at + edit.width as usize;
            let current = edited.get(at..end).ok_or_else(|| {
                Error::Patch(format!(
                    "the journal's edit at offset {} runs past {SECTION}'s {} bytes",
                    edit.offset,
                    edited.len()
                ))
            })?;
            if current != edit.after.as_slice() {
                return Err(Error::Patch(format!(
                    "{} holds {:02x?} at offset {}, and the journal records {:02x?}; the file is \
                     not the one this journal patched",
                    output.display(),
                    current,
                    edit.offset,
                    edit.after
                )));
            }
            edited[at..end].copy_from_slice(&edit.before);
            ranges.push(edit.range());
        }
        ranges.sort_by_key(|range| range.start);
        for pair in ranges.windows(2) {
            if pair[0].end > pair[1].start {
                return Err(Error::Patch(format!(
                    "the journal's edits at offsets {} and {} overlap, so undo cannot say which \
                     before bytes belong there",
                    pair[0].start, pair[1].start
                )));
            }
        }

        let section = SectionEdit {
            name: String::from(SECTION),
            decompressed: edited,
        };
        let ranges = [EditRange {
            name: String::from(SECTION),
            ranges,
        }];
        let existing = if force {
            Existing::Replace
        } else {
            Existing::Refuse
        };
        let mut restored = Vec::with_capacity(self.edits.len());
        let report = rewrite::rewrite_checked(
            &output,
            out,
            std::slice::from_ref(&section),
            existing,
            |candidate| {
                rewrite::verify(&output, candidate, &ranges)
                    .map_err(|error| rewrite::Error::Mismatch(error.to_string()))?;
                restored = readback(candidate, &self.edits)
                    .map_err(|error| rewrite::Error::Mismatch(error.to_string()))?;
                Ok(())
            },
        )
        .map_err(writing)?;
        Ok(UndoReport {
            path: out.to_path_buf(),
            bytes: report.bytes,
            edits: self.edits.len(),
            restored,
        })
    }

    fn header_json(&self) -> String {
        json!({
            "kind": HEADER_KIND,
            "source": self.header.source,
            "output": self.header.output,
            "source_sha256": self.header.source_sha256,
            "output_sha256": self.header.output_sha256,
            "timestamp": self.header.timestamp,
        })
        .to_string()
    }
}

/// What an undo wrote and the values it read back through the field names the journal carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoReport {
    pub path: PathBuf,
    pub bytes: u64,
    pub edits: usize,
    pub restored: Vec<Restored>,
}

/// One field read back from the undone save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub uid: u32,
    pub field: String,
    pub value: FieldValue,
}

/// Read and validate a journal, then put its before bytes back into `out`.
pub fn undo(journal: &Path, out: &Path, force: bool) -> Result<UndoReport> {
    Journal::read(journal)?.undo(out, force)
}

/// Refuse existing entries (including hard links and dangling symlinks) and compare
/// canonical parent directories even while both new destinations are absent.
pub(super) fn require_new_journal(output: &Path, path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(Error::Io(err)),
        Ok(_) => return Err(Error::Patch("name edits require a new journal file".into())),
    }
    if rewrite::same_file(output, path).map_err(writing)? {
        return Err(Error::Patch(
            "journal must be distinct from the output".into(),
        ));
    }
    Ok(())
}

/// The SHA-256 of a whole file, streamed so a 160 MB save is not held twice.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)
        .map_err(|error| Error::Patch(format!("{} could not be read: {error}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Name references are bound to a specific person and pool, not just four bytes.
/// Repeat the lookup on both the journaled file and the proposed restored copy.
/// An absent reference is valid only on the restored side.
fn checked_section(container: &Container, edits: &[EditRecord], restored: bool) -> Result<Vec<u8>> {
    let mut names = Vec::new();
    for edit in edits {
        edit.validate()?;
        if let Some(Field::Name(field)) = Field::named(&edit.field) {
            names.push((edit, field));
        }
    }
    if names.is_empty() {
        return container.section(SECTION);
    }
    let targets: Vec<_> = names
        .iter()
        .map(|(edit, field)| (edit.uid, *field))
        .collect();
    let info = SaveInfo::read(container)?;
    let db = GameDb::read_targets(container, &info, &[], &targets)?;
    for (edit, field) in names {
        if field.offset(&db, edit.uid)? as u64 != edit.offset {
            return Err(Error::Patch(format!(
                "the journal's offset {} does not match uid {} {}",
                edit.offset, edit.uid, edit.field
            )));
        }
        let current = field.read_id(&db, edit.uid)?;
        if !restored {
            if current == MISSING_REFERENCE {
                return Err(Error::Patch(
                    "a name edit cannot target a missing ID".into(),
                ));
            }
            let prior = u32::from_le_bytes(
                edit.before
                    .as_slice()
                    .try_into()
                    .expect("validated name ID width"),
            );
            if prior != MISSING_REFERENCE {
                field.validate_id(&db, prior)?;
            }
        }
    }
    Ok(db.into_bytes())
}

fn readback(candidate: &Path, edits: &[EditRecord]) -> Result<Vec<Restored>> {
    let container = Container::open(candidate)?;
    let bytes = checked_section(&container, edits, true)?;
    let mut restored = Vec::with_capacity(edits.len());
    for edit in edits {
        let at = usize::try_from(edit.offset).map_err(|_| {
            Error::Patch(format!(
                "the journal's offset {} does not fit this machine's address space",
                edit.offset
            ))
        })?;
        let end = at + edit.width as usize;
        let value = bytes.get(at..end).ok_or_else(|| {
            Error::Patch(format!(
                "the written {SECTION} is {} bytes and the journal's edit at offset {} needs \
                 {end}",
                bytes.len(),
                edit.offset
            ))
        })?;
        if value != edit.before.as_slice() {
            return Err(Error::Patch(format!(
                "the written save holds {:02x?} at offset {}, not the restored {:02x?}",
                value, edit.offset, edit.before
            )));
        }
        let field = Field::named(&edit.field).ok_or_else(|| {
            Error::Patch(format!(
                "the journal names the field {:?}, which this build does not write",
                edit.field
            ))
        })?;
        let restored_value = field.value_from_bytes(value)?;
        let expected = field.value_from_bytes(&edit.before)?;
        if restored_value != expected {
            return Err(Error::Patch(format!(
                "the written save reads {} as {restored_value}, not the restored {expected}",
                edit.field
            )));
        }
        restored.push(Restored {
            uid: edit.uid,
            field: edit.field.clone(),
            value: restored_value,
        });
    }
    Ok(restored)
}

fn writing(error: rewrite::Error) -> Error {
    match error {
        rewrite::Error::Container(error) => error,
        other => Error::Patch(other.to_string()),
    }
}

fn parse_header(value: &Value, path: &Path, line: usize) -> Result<Header> {
    let text = |name: &str| -> Result<String> {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                Error::Patch(format!(
                    "the journal {} line {line} has no {name:?} string",
                    path.display()
                ))
            })
    };
    let source = text("source")?;
    let output = text("output")?;
    let source_sha256 = text("source_sha256")?;
    let output_sha256 = text("output_sha256")?;
    let timestamp = text("timestamp")?;
    for (name, digest) in [
        ("source_sha256", &source_sha256),
        ("output_sha256", &output_sha256),
    ] {
        if !is_digest(digest) {
            return Err(Error::Patch(format!(
                "the journal {} line {line} has {name} {digest:?}, which is not a SHA-256 digest",
                path.display()
            )));
        }
    }
    Ok(Header {
        source,
        output,
        source_sha256,
        output_sha256,
        timestamp,
    })
}

fn parse_edit(value: &Value, path: &Path, line: usize) -> Result<EditRecord> {
    let string = |name: &str| -> Result<String> {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                Error::Patch(format!(
                    "the journal {} line {line} has no {name:?} string",
                    path.display()
                ))
            })
    };
    let number = |name: &str| -> Result<u64> {
        value.get(name).and_then(Value::as_u64).ok_or_else(|| {
            Error::Patch(format!(
                "the journal {} line {line} has no {name:?} number",
                path.display()
            ))
        })
    };
    let uid_raw = number("uid")?;
    let uid = u32::try_from(uid_raw).map_err(|_| {
        Error::Patch(format!(
            "the journal {} line {line} names uid {uid_raw}, which is not a person uid",
            path.display()
        ))
    })?;
    let width = u8::try_from(number("width")?).map_err(|_| {
        Error::Patch(format!(
            "the journal {} line {line} claims a width that is not a byte count",
            path.display()
        ))
    })?;
    Ok(EditRecord {
        uid,
        field: string("field")?,
        section: string("section")?,
        offset: number("offset")?,
        width,
        before: unhex(&string("before")?, path, line)?,
        after: unhex(&string("after")?, path, line)?,
    })
}

fn edit_json(edit: &EditRecord) -> String {
    json!({
        "kind": EDIT_KIND,
        "uid": edit.uid,
        "field": edit.field,
        "section": edit.section,
        "offset": edit.offset,
        "width": edit.width,
        "before": hex(&edit.before),
        "after": hex(&edit.after),
    })
    .to_string()
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

fn unhex(text: &str, path: &Path, line: usize) -> Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return Err(Error::Patch(format!(
            "the journal {} line {line} has an odd-length hex string {text:?}",
            path.display()
        )));
    }
    let mut bytes = Vec::with_capacity(text.len() / 2);
    let raw = text.as_bytes();
    for pair in raw.chunks(2) {
        let pair = std::str::from_utf8(pair).expect("hex pairs are ASCII");
        let byte = u8::from_str_radix(pair, 16).map_err(|_| {
            Error::Patch(format!(
                "the journal {} line {line} has a hex string that is not hex: {text:?}",
                path.display()
            ))
        })?;
        bytes.push(byte);
    }
    Ok(bytes)
}

fn is_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn display_path(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn same_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

#[cfg(test)]
mod tests;
