//! The staged player-edit model.
//!
//! The window never writes while the reader is typing. Every field is read from the archived
//! profile into a local `PlayerEdit`, the arrows change only that copy, and `Apply` hands the
//! changed values to `fm_core::patch::apply`, which writes a verified copy and a journal. This
//! module is deliberately window-free so its clamping and JSON extraction can be tested.

use std::path::{Path, PathBuf};

use fm_core::patch::{Field, FixedField};
use serde_json::Value;

use crate::app::player_profile_data::{ATTRIBUTE_GROUPS, attribute_label};

/// Which family a field belongs to, for grouping and display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    Ability,
    Attribute,
    Condition,
    Sharpness,
    TransferValue,
    Height,
    Reputation,
    Foot,
}

impl EditKind {
    fn step(self) -> u32 {
        match self {
            Self::Condition | Self::Sharpness | Self::Reputation => 100,
            Self::TransferValue => 100_000,
            _ => 1,
        }
    }

    /// The range the writer enforces, asked from the one place that knows it.
    ///
    /// The layout carries each field's range, so the window cannot be stricter or looser than
    /// `fm patch`: ability is the layout's `edited_ability_maximum` (255 in both registered
    /// builds), not the 200 a profile displays.
    fn range(self) -> (u32, u32) {
        match self {
            Self::Ability => Field::AbilityCurrent.range(),
            Self::Attribute | Self::Foot => Field::Attribute(String::new()).range(),
            Self::Condition => FixedField::Condition.range(),
            Self::Sharpness => FixedField::MatchSharpness.range(),
            Self::TransferValue => FixedField::TransferValue.range(),
            Self::Height => FixedField::Height.range(),
            Self::Reputation => FixedField::ReputationCurrent.range(),
        }
    }
}

/// One editable field with its original and currently staged value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditField {
    /// The canonical name `fm_core::patch::Field` uses.
    pub key: String,
    pub label: String,
    pub group: &'static str,
    pub kind: EditKind,
    pub original: u32,
    pub staged: u32,
    pub min: u32,
    pub max: u32,
    pub step: u32,
}

impl EditField {
    fn new(
        key: impl Into<String>,
        label: impl Into<String>,
        group: &'static str,
        kind: EditKind,
        value: u32,
    ) -> Self {
        let (min, max) = kind.range();
        let value = value.clamp(min, max);
        Self {
            key: key.into(),
            label: label.into(),
            group,
            kind,
            original: value,
            staged: value,
            min,
            max,
            step: kind.step(),
        }
    }

    pub fn changed(&self) -> bool {
        self.original != self.staged
    }

    /// Move by one step, staying inside the field's range.
    pub fn nudge(&mut self, steps: i64) {
        let delta = i64::from(self.step).saturating_mul(steps);
        let next = i64::from(self.staged).saturating_add(delta);
        self.staged = next.clamp(i64::from(self.min), i64::from(self.max)) as u32;
    }

    pub fn reset(&mut self) {
        self.staged = self.original;
    }

    /// The value as a profile shows it. The raw value stays in `staged`.
    pub fn display(&self, value: u32, preferences: &crate::preferences::Preferences) -> String {
        match self.kind {
            EditKind::Condition | EditKind::Sharpness => {
                format!("{value} ({:.0}%)", f64::from(value) / 100.0)
            }
            EditKind::TransferValue => preferences.money(i64::from(value)),
            EditKind::Height => format!("{value} cm"),
            EditKind::Reputation => value.to_string(),
            EditKind::Foot | EditKind::Attribute => format!("{value}/20"),
            EditKind::Ability => value.to_string(),
        }
    }

    /// The patch field this row maps to.
    pub fn field(&self) -> Option<Field> {
        if self.key == "ability.current" {
            return Some(Field::AbilityCurrent);
        }
        if self.key == "ability.potential" {
            return Some(Field::AbilityPotential);
        }
        if let Some(attribute) = self.key.strip_prefix("attribute.") {
            return Some(Field::Attribute(attribute.to_owned()));
        }
        FixedField::named(&self.key).map(Field::Fixed)
    }
}

/// The state of one staged edit, including the copy it would write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerEdit {
    pub uid: u32,
    pub save: PathBuf,
    pub name: String,
    pub fields: Vec<EditField>,
    pub preview: bool,
    /// The borrowed-layout acknowledgement, required only when the save's build is unknown.
    pub confirm_borrowed: bool,
    pub status: EditStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditStatus {
    Editing,
    Applying,
    Applied {
        output: PathBuf,
        journal: Option<PathBuf>,
        edits: usize,
    },
    Undoing,
    Undone {
        output: PathBuf,
    },
    Failed(String),
}

impl PlayerEdit {
    /// Read every writable value the archived profile carries.
    ///
    /// A field the snapshot does not carry is omitted rather than defaulted to zero, and a
    /// potential ability stored as a negative range code is omitted because the writer has no
    /// number to replace it with.
    pub fn from_profile(
        uid: u32,
        save: impl Into<PathBuf>,
        name: impl Into<String>,
        json: &str,
    ) -> Result<Self, String> {
        let object = serde_json::from_str::<Value>(json)
            .map_err(|error| format!("the archived profile is not valid JSON: {error}"))?
            .as_object()
            .cloned()
            .ok_or_else(|| String::from("the archived profile is not a JSON object"))?;
        let mut fields = Vec::new();
        if let Some(ability) = object.get("ability").and_then(Value::as_object) {
            push_number(
                &mut fields,
                "ability.current",
                "Current ability",
                "Ability",
                EditKind::Ability,
                ability.get("current"),
            );
            push_number(
                &mut fields,
                "ability.potential",
                "Potential ability",
                "Ability",
                EditKind::Ability,
                ability.get("potential"),
            );
        }
        if let Some(attributes) = object.get("attributes").and_then(Value::as_object) {
            for group in &ATTRIBUTE_GROUPS {
                for &key in group.keys {
                    push_number(
                        &mut fields,
                        format!("attribute.{key}"),
                        attribute_label(key),
                        group.label,
                        EditKind::Attribute,
                        attributes.get(key),
                    );
                }
            }
        }
        push_number(
            &mut fields,
            "condition",
            "Condition",
            "Match readiness",
            EditKind::Condition,
            object.get("raw_condition"),
        );
        push_number(
            &mut fields,
            "match_sharpness",
            "Match sharpness",
            "Match readiness",
            EditKind::Sharpness,
            object.get("raw_match_sharpness"),
        );
        push_number(
            &mut fields,
            "transfer_value",
            "Transfer value",
            "Club & contract",
            EditKind::TransferValue,
            object.get("transfer_value"),
        );
        push_number(
            &mut fields,
            "height",
            "Height",
            "Club & contract",
            EditKind::Height,
            object.get("height_cm"),
        );
        if let Some(reputation) = object.get("reputation").and_then(Value::as_object) {
            for (key, label) in [
                ("home", "Home reputation"),
                ("current", "Current reputation"),
                ("world", "World reputation"),
            ] {
                push_number(
                    &mut fields,
                    format!("reputation.{key}"),
                    label,
                    "Reputation",
                    EditKind::Reputation,
                    reputation.get(key),
                );
            }
        }
        push_number(
            &mut fields,
            "left_foot",
            "Left foot",
            "Feet",
            EditKind::Foot,
            object.get("left_foot"),
        );
        push_number(
            &mut fields,
            "right_foot",
            "Right foot",
            "Feet",
            EditKind::Foot,
            object.get("right_foot"),
        );
        if fields.is_empty() {
            return Err(String::from(
                "this snapshot carries no fixed-width field this build can write",
            ));
        }
        Ok(Self {
            uid,
            save: save.into(),
            name: name.into(),
            fields,
            preview: false,
            confirm_borrowed: false,
            status: EditStatus::Editing,
        })
    }

    pub fn changed_fields(&self) -> Vec<&EditField> {
        self.fields.iter().filter(|field| field.changed()).collect()
    }

    pub fn changed_count(&self) -> usize {
        self.fields.iter().filter(|field| field.changed()).count()
    }

    /// The `(uid, field, value)` triples the writer applies.
    pub fn edits(&self) -> Result<Vec<(u32, Field, u32)>, String> {
        self.changed_fields()
            .into_iter()
            .map(|field| {
                let field_kind = field
                    .field()
                    .ok_or_else(|| format!("{} is not a field this build writes", field.key))?;
                Ok((self.uid, field_kind, field.staged))
            })
            .collect()
    }

    pub fn nudge(&mut self, index: usize, steps: i64) {
        if let Some(field) = self.fields.get_mut(index) {
            field.nudge(steps);
        }
    }

    pub fn reset(&mut self, index: usize) {
        if let Some(field) = self.fields.get_mut(index) {
            field.reset();
        }
    }

    pub fn reset_all(&mut self) {
        for field in &mut self.fields {
            field.reset();
        }
    }
}

// A tiny helper keeps the long `push_number` call above readable without a second constructor.
fn push_number(
    fields: &mut Vec<EditField>,
    key: impl Into<String>,
    label: impl Into<String>,
    group: &'static str,
    kind: EditKind,
    value: Option<&Value>,
) {
    let Some(value) = value.and_then(Value::as_u64) else {
        return;
    };
    let Ok(value) = u32::try_from(value) else {
        return;
    };
    fields.push(EditField::new(key, label, group, kind, value));
}

/// A new path beside the source, never the source itself.
pub fn edited_output_path(save: &Path, suffix: &str) -> PathBuf {
    let parent = save.parent().unwrap_or_else(|| Path::new("."));
    let stem = save
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("save");
    let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M");
    let mut candidate = parent.join(format!("{stem} ({suffix} {stamp}).fm"));
    let mut index = 2;
    while candidate.exists() {
        candidate = parent.join(format!("{stem} ({suffix} {stamp} {index}).fm"));
        index += 1;
    }
    candidate
}

/// The journal folder beside the catalog, so journals outlive the window.
pub fn journal_path(catalog: &Path, save: &Path) -> PathBuf {
    let folder = catalog
        .parent()
        .map(|parent| parent.join("edits"))
        .unwrap_or_else(|| PathBuf::from("edits"));
    let stem = save
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("save");
    let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S");
    let mut candidate = folder.join(format!("{stem}-{stamp}.jsonl"));
    let mut index = 2;
    while candidate.exists() {
        candidate = folder.join(format!("{stem}-{stamp}-{index}.jsonl"));
        index += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

    fn profile() -> &'static str {
        r#"{
            "ability":{"current":140,"potential":170},
            "attributes":{"passing":16,"finishing":12,"consistency":15},
            "raw_condition":9500,
            "raw_match_sharpness":8800,
            "transfer_value":42000000,
            "height_cm":181,
            "left_foot":3,
            "right_foot":18,
            "reputation":{"home":7000,"current":6500,"world":6000}
        }"#
    }

    fn edit() -> PlayerEdit {
        PlayerEdit::from_profile(7, "/tmp/save.fm", "Player", profile()).unwrap()
    }

    #[test]
    fn the_window_uses_the_range_the_writer_enforces() {
        assert_eq!(EditKind::Ability.range(), Field::AbilityCurrent.range());
        assert_eq!(EditKind::Condition.range(), FixedField::Condition.range());
        assert_eq!(
            EditKind::Sharpness.range(),
            FixedField::MatchSharpness.range()
        );
        assert_eq!(
            EditKind::TransferValue.range(),
            FixedField::TransferValue.range()
        );
        assert_eq!(EditKind::Height.range(), FixedField::Height.range());
        assert_eq!(
            EditKind::Reputation.range(),
            FixedField::ReputationCurrent.range()
        );
    }

    #[test]
    fn a_profile_becomes_one_row_per_writable_value() {
        let edit = edit();
        let keys: Vec<_> = edit.fields.iter().map(|field| field.key.as_str()).collect();
        assert!(keys.contains(&"ability.current"));
        assert!(keys.contains(&"ability.potential"));
        assert!(keys.contains(&"attribute.passing"));
        assert!(
            !keys.contains(&"attribute.consistency"),
            "hidden ratings are not writable"
        );
        assert!(keys.contains(&"condition"));
        assert!(keys.contains(&"match_sharpness"));
        assert!(keys.contains(&"transfer_value"));
        assert!(keys.contains(&"height"));
        assert!(keys.contains(&"reputation.home"));
        assert!(keys.contains(&"left_foot"));
        assert_eq!(edit.changed_count(), 0);
    }

    #[test]
    fn nudging_clamps_to_the_field_range_and_reset_restores() {
        let mut edit = edit();
        let passing = edit
            .fields
            .iter()
            .position(|field| field.key == "attribute.passing")
            .unwrap();
        edit.nudge(passing, 10);
        assert_eq!(edit.fields[passing].staged, 20);
        edit.nudge(passing, -100);
        assert_eq!(edit.fields[passing].staged, 1);
        edit.reset(passing);
        assert_eq!(edit.fields[passing].staged, 16);
    }

    #[test]
    fn a_range_code_potential_is_omitted_rather_than_zeroed() {
        let json = r#"{"ability":{"current":100,"potential":-1}}"#;
        let edit = PlayerEdit::from_profile(1, "/tmp/a.fm", "A", json).unwrap();
        assert!(
            !edit
                .fields
                .iter()
                .any(|field| field.key == "ability.potential")
        );
    }

    #[test]
    fn edits_map_to_the_writer_fields_and_only_changed_rows() {
        let mut edit = edit();
        let passing = edit
            .fields
            .iter()
            .position(|field| field.key == "attribute.passing")
            .unwrap();
        edit.nudge(passing, 1);
        let edits = edit.edits().unwrap();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].0, 7);
        assert_eq!(edits[0].1, Field::Attribute(String::from("passing")));
        assert_eq!(edits[0].2, 17);
    }

    #[test]
    fn display_uses_percent_currency_and_units() {
        let edit = edit();
        let preferences = Preferences::default();
        let condition = edit.fields.iter().find(|f| f.key == "condition").unwrap();
        assert_eq!(condition.display(9500, &preferences), "9500 (95%)");
        let value = edit
            .fields
            .iter()
            .find(|f| f.key == "transfer_value")
            .unwrap();
        assert_eq!(value.display(42_000_000, &preferences), "42,000,000 raw");
        let height = edit.fields.iter().find(|f| f.key == "height").unwrap();
        assert_eq!(height.display(181, &preferences), "181 cm");
    }

    #[test]
    fn output_paths_never_name_the_source() {
        let save = Path::new("/tmp/career.fm");
        let output = edited_output_path(save, "edited");
        assert_ne!(output, save);
        assert!(output.to_string_lossy().contains("edited"));
    }
}
