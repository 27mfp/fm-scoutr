//! Named groups of edits a person uses often, and the path that applies one to several players.
//!
//! A preset is data: the fields it writes and the operation each one carries. The built-ins are
//! stable names a desktop app may offer without re-deriving the values, and `apply_preset`
//! resolves them against the save's current values so an `AtLeast` never lowers a number and an
//! `Add` stays inside the range the save stores the field in.

use std::path::Path;

use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;

use super::apply::{self, ApplyReport, Phase};
use super::{Field, FieldValue, GameDb};

/// What a preset does to one field, relative to the value the save already holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetOp {
    /// Write this exact value.
    Set(u32),
    /// Raise the value to this number, never lowering one already at or above it.
    AtLeast(u32),
    /// Move the value by this much, clamped to the field's own range.
    Add(i32),
}

/// One field a preset writes, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetField {
    pub field: Field,
    pub op: PresetOp,
}

/// A named group of field operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub name: String,
    pub fields: Vec<PresetField>,
}

impl PresetOp {
    /// The value this operation asks for, given what the field holds now.
    fn target(self, field: &Field, current: u32) -> u32 {
        match self {
            PresetOp::Set(value) => value,
            PresetOp::AtLeast(value) => current.max(value),
            PresetOp::Add(delta) => {
                let (minimum, maximum) = field.range();
                (i64::from(current) + i64::from(delta))
                    .clamp(i64::from(minimum), i64::from(maximum)) as u32
            }
        }
    }
}

/// The built-in presets, with the stable names an app may show and remember.
pub fn builtin_presets() -> Vec<Preset> {
    let field = |name: &str, op| PresetField {
        field: Field::named(name).expect("a built-in names a field this build writes"),
        op,
    };
    vec![
        Preset {
            name: String::from("Match fit"),
            fields: vec![
                field("condition", PresetOp::Set(10_000)),
                field("match_sharpness", PresetOp::Set(10_000)),
            ],
        },
        Preset {
            name: String::from("Potential at least 170"),
            fields: vec![field("ability.potential", PresetOp::AtLeast(170))],
        },
        Preset {
            name: String::from("Physical +1"),
            fields: vec![
                field("attribute.acceleration", PresetOp::Add(1)),
                field("attribute.pace", PresetOp::Add(1)),
                field("attribute.stamina", PresetOp::Add(1)),
                field("attribute.strength", PresetOp::Add(1)),
                field("attribute.natural_fitness", PresetOp::Add(1)),
            ],
        },
        Preset {
            name: String::from("Technical +1"),
            fields: vec![
                field("attribute.passing", PresetOp::Add(1)),
                field("attribute.dribbling", PresetOp::Add(1)),
                field("attribute.first_touch", PresetOp::Add(1)),
                field("attribute.technique", PresetOp::Add(1)),
                field("attribute.finishing", PresetOp::Add(1)),
                field("attribute.crossing", PresetOp::Add(1)),
            ],
        },
    ]
}

/// The built-in preset with this exact name, if there is one.
pub fn builtin_preset(name: &str) -> Option<Preset> {
    builtin_presets()
        .into_iter()
        .find(|preset| preset.name == name)
}

/// Apply `preset` to each uid, writing a verified copy at `output`.
///
/// Each field is read through [`Field::read`] first, so a value the preset would leave alone is
/// not written at all. A potential ability stored as a range code is skipped, because it has no
/// number to compare with. An error is returned when the preset changes nothing for every uid.
pub fn apply_preset(
    save: &Path,
    output: &Path,
    uids: &[u32],
    preset: &Preset,
    force: bool,
    journal: Option<&Path>,
    allow_borrowed_layout: bool,
) -> Result<ApplyReport> {
    apply_preset_with_progress(
        save,
        output,
        uids,
        preset,
        force,
        journal,
        allow_borrowed_layout,
        &mut |_| {},
    )
}

/// [`apply_preset`], naming each [`Phase`] to `progress` as it starts, each once: the read that
/// chooses the edits is the reading phase, and the apply that follows does not name it again.
#[allow(clippy::too_many_arguments)]
pub fn apply_preset_with_progress(
    save: &Path,
    output: &Path,
    uids: &[u32],
    preset: &Preset,
    force: bool,
    journal: Option<&Path>,
    allow_borrowed_layout: bool,
    progress: &mut dyn FnMut(Phase),
) -> Result<ApplyReport> {
    if uids.is_empty() {
        return Err(Error::Patch(format!(
            "preset {:?} needs at least one uid",
            preset.name
        )));
    }
    if preset
        .fields
        .iter()
        .any(|entry| matches!(entry.field, Field::Name(_)))
    {
        return Err(Error::Patch(
            "save-local name references are not bulk preset fields; use an explicit uid and field"
                .into(),
        ));
    }
    progress(Phase::ReadingPlayers);
    let container = Container::open(save)?;
    let info = SaveInfo::read(&container)?;
    apply::gate(&info, allow_borrowed_layout)?;
    let db = GameDb::read(&container, &info)?;

    let mut edits = Vec::new();
    for uid in uids {
        for preset_field in &preset.fields {
            let field = &preset_field.field;
            // A potential the record stores as a range code has no number to compare with, so
            // the preset leaves that field alone rather than replacing the game's own code.
            if matches!(field, Field::AbilityPotential) && db.ability(*uid)?.potential.is_none() {
                continue;
            }
            let current = match field.read(&db, *uid)? {
                FieldValue::Number(value) => value,
                FieldValue::RangeCode(_) | FieldValue::Date(_) => continue,
            };
            let target = preset_field.op.target(field, current);
            if target != current {
                edits.push((*uid, field.clone(), target));
            }
        }
    }
    if edits.is_empty() {
        return Err(Error::Patch(format!(
            "preset {:?} changes nothing for the {} uid(s) named; every field already holds a \
             value the preset leaves alone",
            preset.name,
            uids.len()
        )));
    }
    apply::apply_with_progress(
        save,
        output,
        &edits,
        force,
        journal,
        allow_borrowed_layout,
        &mut |phase| {
            if phase != Phase::ReadingPlayers {
                progress(phase);
            }
        },
    )
}

#[cfg(test)]
mod tests;
