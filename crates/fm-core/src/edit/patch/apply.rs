//! One reusable path from a save and a list of edits to a verified, journalled copy.
//!
//! The CLI has always done this work inline: write each field, rewrite the section, verify only
//! the bytes that were meant to move, reopen the candidate and read every field back. A desktop
//! app needs the same proof without shelling out to the CLI, so the sequence lives here and the
//! CLI keeps its own presentation.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::container::{Container, Error, Result};
use crate::info::{FM26_REGISTERED_BUILD, FM27_REGISTERED_BUILD, SaveInfo};
use crate::rewrite::{self, EditRange, Existing, SectionEdit};

use super::{EditRecord, Field, FieldValue, GameDb, Journal, PatchValue, SECTION};

/// One field as an apply wrote it, with the values the reader would show either side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedEdit {
    pub uid: u32,
    pub field: String,
    pub section: &'static str,
    pub offset: u64,
    pub before: FieldValue,
    pub after: FieldValue,
    pub before_bytes: Vec<u8>,
    pub after_bytes: Vec<u8>,
    /// Whether the write moved any byte. An edit that asks for the value a field already holds
    /// is reported but is not an error by itself.
    pub changed: bool,
}

/// What an apply wrote, and where its journal went when one was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    pub output: PathBuf,
    pub edits: Vec<AppliedEdit>,
    pub bytes: u64,
    pub entries: u64,
    pub journal: Option<PathBuf>,
    /// Time spent rewriting the section and publishing the candidate.
    pub written: Duration,
    /// Time spent verifying that only the edited ranges moved.
    pub verified: Duration,
    /// Time spent reopening the candidate and reading every field back.
    pub read_back: Duration,
}

/// Which step of an apply is running, in the order an apply reaches them. A window shows this
/// while an apply runs, because the whole sequence takes seconds and is silent otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Opening the save and decoding its players, then writing each field in memory.
    ReadingPlayers,
    /// Rewriting the section and writing the candidate beside the source.
    Writing,
    /// Checking that only the edited ranges of the candidate moved.
    Verifying,
    /// Reopening the candidate and reading every edited field back.
    ReadingBack,
}

impl Phase {
    /// The phase as a reader sees it named, without a trailing ellipsis.
    pub fn label(self) -> &'static str {
        match self {
            Self::ReadingPlayers => "Reading players",
            Self::Writing => "Writing the copy",
            Self::Verifying => "Verifying the copy",
            Self::ReadingBack => "Reading the copy back",
        }
    }
}

/// Write `edits` into a copy of `save` at `output`, then verify and read the copy back.
///
/// The output is never the source: a candidate is written beside it, checked against the source
/// for every byte outside the changed fields, reopened through the player reader, and only then
/// published. `force` decides whether an existing output is replaced. `journal`, when given, is
/// written after the output is published and records only the edits that moved a byte.
///
/// A save whose build has no registered layout is refused unless `allow_borrowed_layout` is
/// true, because the layout being used belongs to another build.
pub fn apply(
    save: &Path,
    output: &Path,
    edits: &[(u32, Field, u32)],
    force: bool,
    journal: Option<&Path>,
    allow_borrowed_layout: bool,
) -> Result<ApplyReport> {
    apply_with_progress(
        save,
        output,
        edits,
        force,
        journal,
        allow_borrowed_layout,
        &mut |_| {},
    )
}

/// As [`apply`], accepting exact existing names as well as numeric values.
pub fn apply_values(
    save: &Path,
    output: &Path,
    edits: &[(u32, Field, PatchValue)],
    force: bool,
    journal: Option<&Path>,
    allow_borrowed_layout: bool,
) -> Result<ApplyReport> {
    apply_with_progress(
        save,
        output,
        edits,
        force,
        journal,
        allow_borrowed_layout,
        &mut |_| {},
    )
}

/// [`apply`], naming each [`Phase`] to `progress` as it starts. A phase is named once, in the
/// order the enum lists them; an apply that fails stops naming phases where it failed.
pub fn apply_with_progress(
    save: &Path,
    output: &Path,
    edits: &[(u32, Field, impl Clone + Into<PatchValue>)],
    force: bool,
    journal: Option<&Path>,
    allow_borrowed_layout: bool,
    progress: &mut dyn FnMut(Phase),
) -> Result<ApplyReport> {
    if edits.is_empty() {
        return Err(Error::Patch(
            "apply needs at least one edit: there is nothing to write".into(),
        ));
    }
    progress(Phase::ReadingPlayers);
    let container = Container::open(save)?;
    let info = SaveInfo::read(&container)?;
    let names = edits
        .iter()
        .any(|(_, field, _)| matches!(field, Field::Name(_)));
    if names {
        super::NameField::check_layout(&info)?;
        if let Some(path) = journal {
            super::journal::require_new_journal(output, path)?;
        }
    }
    gate(&info, allow_borrowed_layout)?;
    let mut seen = std::collections::HashSet::new();
    for (uid, field, _) in edits {
        if !seen.insert((*uid, field.name())) {
            return Err(Error::Patch(format!(
                "uid {uid} {} is named twice",
                field.name()
            )));
        }
    }
    let mut db = GameDb::read_for_patch(
        &container,
        &info,
        edits.iter().map(|(uid, field, _)| (*uid, field)),
    )?;

    let mut applied = Vec::with_capacity(edits.len());
    let mut records = Vec::with_capacity(edits.len());
    let mut changed = Vec::with_capacity(edits.len());
    let mut ranges: Vec<EditRange> = Vec::new();
    for (uid, field, value) in edits {
        let edit = field.write_input(&mut db, *uid, &value.clone().into())?;
        let before = field.value_from_bytes(&edit.before)?;
        let after = field.value_from_bytes(&edit.after)?;
        let moved = edit.before != edit.after;
        applied.push(AppliedEdit {
            uid: *uid,
            field: field.name(),
            section: edit.section,
            offset: edit.offset,
            before,
            after,
            before_bytes: edit.before.clone(),
            after_bytes: edit.after.clone(),
            changed: moved,
        });
        if !moved {
            continue;
        }
        records.push(EditRecord::new(*uid, &field.name(), &edit));
        changed.push((*uid, field.clone(), after, edit.offset));
        // One entry per section, not one per edit: a verification names a section once and
        // allows several ranges inside it, because two fields of one section are one replacement.
        match ranges.iter_mut().find(|range| range.name == SECTION) {
            Some(range) => range.ranges.push(edit.range()),
            None => ranges.push(EditRange {
                name: String::from(SECTION),
                ranges: vec![edit.range()],
            }),
        }
    }
    if changed.is_empty() {
        return Err(Error::Patch(
            "nothing to write: every field already holds the value asked for".into(),
        ));
    }

    let section = SectionEdit {
        name: String::from(SECTION),
        decompressed: db.into_bytes(),
    };
    let existing = if force {
        Existing::Replace
    } else {
        Existing::Refuse
    };
    progress(Phase::Writing);
    let rewriting = Instant::now();
    let mut verified = Duration::ZERO;
    let mut read_back = Duration::ZERO;
    let report = rewrite::rewrite_checked(
        save,
        output,
        std::slice::from_ref(&section),
        existing,
        |candidate| {
            progress(Phase::Verifying);
            let checking = Instant::now();
            rewrite::verify(save, candidate, &ranges)
                .map_err(|error| rewrite::Error::Mismatch(error.to_string()))?;
            verified = checking.elapsed();

            progress(Phase::ReadingBack);
            let rereading = Instant::now();
            reread(candidate, &changed)
                .map_err(|error| rewrite::Error::Mismatch(error.to_string()))?;
            read_back = rereading.elapsed();
            Ok(())
        },
    )
    .map_err(writing)?;
    let written = rewriting.elapsed().saturating_sub(verified + read_back);

    let journal = match journal {
        Some(path) => {
            let journal = Journal::for_patch(save, output, records)?;
            let mode = if names {
                Existing::Refuse
            } else {
                Existing::Replace
            };
            journal.write_as(path, mode)?;
            Some(path.to_path_buf())
        }
        None => None,
    };

    Ok(ApplyReport {
        output: output.to_path_buf(),
        edits: applied,
        bytes: report.bytes,
        entries: report.entries as u64,
        journal,
        written,
        verified,
        read_back,
    })
}

/// The write gate: a save whose build has no registered layout is refused unless the caller says
/// to borrow another build's layout.
pub(super) fn gate(info: &SaveInfo, allow: bool) -> Result<()> {
    if info.known_build || allow {
        return Ok(());
    }
    let major = info
        .game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .unwrap_or(27);
    let registered = match major {
        26 => FM26_REGISTERED_BUILD,
        _ => FM27_REGISTERED_BUILD,
    };
    Err(Error::Patch(format!(
        "build {} has no registered layout; the registered build is {registered} and this save \
         would be written with a borrowed layout. Pass allow_borrowed_layout to write it anyway",
        info.build
    )))
}

/// Read the written save back through the same reader that decoded it, so the last word on an
/// edit is the reader's and not the writer's.
fn reread(candidate: &Path, changed: &[(u32, Field, FieldValue, u64)]) -> Result<()> {
    let container = Container::open(candidate)?;
    let info = SaveInfo::read(&container)?;
    let db = GameDb::read_for_patch(
        &container,
        &info,
        changed.iter().map(|(uid, field, _, _)| (*uid, field)),
    )?;
    for (uid, field, expected, offset) in changed {
        if let Field::Name(name) = field
            && name.offset(&db, *uid)? as u64 != *offset
        {
            return Err(Error::Patch(format!(
                "the written save no longer binds uid {uid} {} to offset {offset}",
                field.name()
            )));
        }
        let read_back = field.read(&db, *uid)?;
        if read_back != *expected {
            return Err(Error::Patch(format!(
                "the written save reads uid {uid} {} as {read_back}, not {expected}",
                field.name()
            )));
        }
    }
    Ok(())
}

fn writing(error: rewrite::Error) -> Error {
    match error {
        rewrite::Error::Container(error) => error,
        other => Error::Patch(other.to_string()),
    }
}

#[cfg(test)]
mod tests;
