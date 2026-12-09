//! Window-free staged player-edit model, range clamping, and JSON extraction.

use std::path::{Path, PathBuf};

use fm_core::patch::{ContractField, Field, FixedField};
use serde_json::Value;

use crate::app::player_profile_data::{ATTRIBUTE_GROUPS, attribute_label};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    Ability,
    Attribute,
    Condition,
    Sharpness,
    TransferValue,
    ContractWage,
    Height,
    Reputation,
    Foot,
}

impl EditKind {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn range(self) -> (u32, u32) {
        self.spec().0
    }
    fn spec(self) -> ((u32, u32), u32, &'static str) {
        use ContractField as C;
        use FixedField as F;
        match self {
            Self::Ability => (Field::AbilityCurrent.range(), 1, "Ability"),
            Self::Attribute => (Field::Attribute(String::new()).range(), 1, ""),
            Self::Condition => (F::Condition.range(), 100, "Match readiness"),
            Self::Sharpness => (F::MatchSharpness.range(), 100, "Match readiness"),
            Self::TransferValue => (F::TransferValue.range(), 100_000, "Club & contract"),
            Self::ContractWage => (C::Wage.range(), 500, "Club & contract"),
            Self::Height => (F::Height.range(), 1, "Club & contract"),
            Self::Reputation => (F::ReputationCurrent.range(), 100, "Reputation"),
            Self::Foot => (Field::Attribute(String::new()).range(), 1, "Feet"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditField {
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
    pub fn changed(&self) -> bool {
        self.original != self.staged
    }
    pub fn nudge(&mut self, steps: i64) {
        let d = i64::from(self.step).saturating_mul(steps);
        let (lo, hi) = (i64::from(self.min), i64::from(self.max));
        self.staged = i64::from(self.staged).saturating_add(d).clamp(lo, hi) as u32;
    }
    pub fn reset(&mut self) {
        self.staged = self.original;
    }
    pub fn display(&self, v: u32, prefs: &crate::preferences::Preferences) -> String {
        use EditKind as K;
        match self.kind {
            K::Condition | K::Sharpness => format!("{v} ({:.0}%)", f64::from(v) / 100.0),
            K::TransferValue => prefs.money(i64::from(v)),
            K::ContractWage => prefs.wage(i64::from(v)),
            K::Height => format!("{v} cm"),
            K::Foot | K::Attribute => format!("{v}/20"),
            K::Reputation | K::Ability => v.to_string(),
        }
    }
    pub fn field(&self) -> Option<Field> {
        Field::named(self.key.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerEdit {
    pub uid: u32,
    pub save: PathBuf,
    pub name: String,
    pub fields: Vec<EditField>,
    pub preview: bool,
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
    pub fn from_profile(
        uid: u32,
        save: impl Into<PathBuf>,
        name: impl Into<String>,
        json: &str,
    ) -> Result<Self, String> {
        use EditKind::*;
        let k0 = [Ability, Attribute, Condition, Sharpness];
        let k1 = [TransferValue, Height, Reputation, Foot, ContractWage];
        const SPECS: &str = "ability.current|ability.current|Current ability|0;ability.potential|ability.potential|Potential ability|0;|||1;condition|raw_condition|Condition|2;match_sharpness|raw_match_sharpness|Match sharpness|3;transfer_value|transfer_value|Transfer value|4;contract.wage|contract.wage|Weekly wage|8;height|height_cm|Height|5;reputation.home|reputation.home|Home reputation|6;reputation.current|reputation.current|Current reputation|6;reputation.world|reputation.world|World reputation|6;left_foot|left_foot|Left foot|7;right_foot|right_foot|Right foot|7";
        let val: Value = serde_json::from_str(json)
            .map_err(|e| format!("the archived profile is not valid JSON: {e}"))?;
        let obj_err = "the archived profile is not a JSON object";
        let obj = val.as_object().ok_or(obj_err)?;
        let mut fields = Vec::new();
        let mut add = |key, label, g: &'static str, kind: EditKind, v: Option<&Value>| {
            if let Some(raw) = v.and_then(|x| u32::try_from(x.as_u64()?).ok()) {
                let ((min, max), step, def) = kind.spec();
                let group = if g.is_empty() { def } else { g };
                let (original, staged) = (raw.clamp(min, max), raw.clamp(min, max));
                fields.push(EditField {
                    key,
                    label,
                    group,
                    kind,
                    original,
                    staged,
                    min,
                    max,
                    step,
                });
            }
        };
        for row in SPECS.split(';') {
            let mut it = row.split('|');
            let (k, p, l) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
            let ix = (it.next().unwrap().as_bytes()[0] - b'0') as usize;
            let kind = if ix < 4 { k0[ix] } else { k1[ix - 4] };
            if kind == Attribute {
                if let Some(attrs) = obj.get("attributes").and_then(Value::as_object) {
                    for g in &ATTRIBUTE_GROUPS {
                        for &ak in g.keys {
                            let (fk, fl) = (format!("attribute.{ak}"), attribute_label(ak));
                            add(fk, fl, g.label, kind, attrs.get(ak));
                        }
                    }
                }
                continue;
            }
            let sp = p.split_once('.');
            let v = sp.map_or_else(|| obj.get(p), |(s, j)| obj.get(s)?.get(j));
            add(k.into(), l.into(), "", kind, v);
        }
        if fields.is_empty() {
            return Err("this snapshot carries no fixed-width field this build can write".into());
        }
        let (save, name, status) = (save.into(), name.into(), EditStatus::Editing);
        Ok(Self {
            uid,
            save,
            name,
            fields,
            preview: false,
            confirm_borrowed: false,
            status,
        })
    }
    pub fn changed_fields(&self) -> Vec<&EditField> {
        self.fields.iter().filter(|f| f.changed()).collect()
    }
    pub fn changed_count(&self) -> usize {
        self.fields.iter().filter(|f| f.changed()).count()
    }
    pub fn edits(&self) -> Result<Vec<(u32, Field, u32)>, String> {
        let one = |f: &EditField| {
            let err = || format!("{} is not a field this build writes", f.key);
            Ok((self.uid, f.field().ok_or_else(err)?, f.staged))
        };
        self.changed_fields().into_iter().map(one).collect()
    }
    pub fn nudge(&mut self, ix: usize, steps: i64) {
        let _ = self.fields.get_mut(ix).map(|f| f.nudge(steps));
    }
    pub fn reset(&mut self, ix: usize) {
        let _ = self.fields.get_mut(ix).map(EditField::reset);
    }
    pub fn reset_all(&mut self) {
        self.fields.iter_mut().for_each(EditField::reset);
    }
}

fn stamped(
    d: &Path,
    s: &Path,
    f: &str,
    c: char,
    m: impl Fn(&str, &str, &str) -> String,
) -> PathBuf {
    let stem = s.file_stem().and_then(|s| s.to_str()).unwrap_or("save");
    let stamp = chrono::Local::now().format(f).to_string();
    let one = |i: usize| {
        let x = (i > 1).then(|| format!("{c}{i}")).unwrap_or_default();
        d.join(m(stem, &stamp, &x))
    };
    (1usize..).map(one).find(|p| !p.exists()).unwrap()
}
pub fn edited_output_path(save: &Path, suf: &str) -> PathBuf {
    let d = save.parent().unwrap_or_else(|| Path::new("."));
    let mk = |s: &str, t: &str, x: &str| format!("{s} ({suf} {t}{x}).fm");
    stamped(d, save, "%Y-%m-%d %H-%M", ' ', mk)
}
pub fn journal_path(cat: &Path, save: &Path) -> PathBuf {
    let d = cat.parent().map_or("edits".into(), |p| p.join("edits"));
    let mk = |s: &str, t: &str, x: &str| format!("{s}-{t}{x}.jsonl");
    stamped(&d, save, "%Y-%m-%d-%H%M%S", '-', mk)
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
            "contract":{"wage":15000},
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
        assert_eq!(EditKind::ContractWage.range(), ContractField::Wage.range());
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
        assert!(keys.contains(&"contract.wage"));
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
