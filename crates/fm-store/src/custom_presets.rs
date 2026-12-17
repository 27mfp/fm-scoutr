//! User-defined player-edit presets: named groups of fixed-width field operations saved in the
//! user's config directory. The window and `fm presets` / `fm bulk` share them.

use std::path::{Path, PathBuf};

use fm_core::patch::{Field, Preset, PresetField, PresetOp};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomFieldSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
}

macro_rules! field_specs {
    (
        core: [ $( ($ck:literal, $cl:literal, $cg:literal) ),+ $(,)? ],
        attrs: [ $( $group:literal => [ $( ($ak:literal, $al:literal) ),+ $(,)? ] ),+ $(,)? ]
    ) => {
        &[
            $( CustomFieldSpec { key: $ck, label: $cl, group: $cg }, )+
            $( $( CustomFieldSpec { key: concat!("attribute.", $ak), label: $al, group: $group }, )+ )+
        ]
    };
}

const WRITABLE_FIELDS: &[CustomFieldSpec] = field_specs! {
    core: [
        ("ability.current", "Current ability", "Ability"),
        ("ability.potential", "Potential ability", "Ability"),
        ("condition", "Condition", "Match readiness"),
        ("match_sharpness", "Match sharpness", "Match readiness"),
        ("transfer_value", "Transfer value", "Club & contract"),
        ("height", "Height", "Club & contract"),
        ("reputation.home", "Home reputation", "Reputation"),
        ("reputation.current", "Current reputation", "Reputation"),
        ("reputation.world", "World reputation", "Reputation"),
        ("left_foot", "Left foot", "Feet"),
        ("right_foot", "Right foot", "Feet"),
    ],
    attrs: [
        "Technical" => [
            ("crossing", "Crossing"), ("dribbling", "Dribbling"), ("finishing", "Finishing"),
            ("first_touch", "First Touch"), ("heading", "Heading"), ("long_shots", "Long Shots"),
            ("marking", "Marking"), ("passing", "Passing"), ("tackling", "Tackling"), ("technique", "Technique"),
        ],
        "Mental" => [
            ("aggression", "Aggression"), ("anticipation", "Anticipation"), ("bravery", "Bravery"),
            ("composure", "Composure"), ("concentration", "Concentration"), ("decisions", "Decisions"),
            ("determination", "Determination"), ("flair", "Flair"), ("leadership", "Leadership"),
            ("off_the_ball", "Off the Ball"), ("positioning", "Positioning"), ("teamwork", "Teamwork"),
            ("vision", "Vision"), ("work_rate", "Work Rate"),
        ],
        "Physical" => [
            ("acceleration", "Acceleration"), ("agility", "Agility"), ("balance", "Balance"),
            ("jumping_reach", "Jumping Reach"), ("natural_fitness", "Natural Fitness"),
            ("pace", "Pace"), ("stamina", "Stamina"), ("strength", "Strength"),
        ],
        "Goalkeeping" => [
            ("aerial_reach", "Aerial Reach"), ("command_of_area", "Command of Area"),
            ("communication", "Communication"), ("eccentricity", "Eccentricity"), ("handling", "Handling"),
            ("kicking", "Kicking"), ("one_on_ones", "One on Ones"), ("punching", "Punching"),
            ("reflexes", "Reflexes"), ("rushing_out", "Rushing Out"), ("throwing", "Throwing"),
        ],
        "Set Pieces" => [
            ("corners", "Corners"), ("free_kick_taking", "Free Kick Taking"),
            ("long_throws", "Long Throws"), ("penalty_taking", "Penalty Taking"),
        ],
        "Hidden" => [
            ("consistency", "Consistency"), ("dirtiness", "Dirtiness"),
            ("important_matches", "Important Matches"), ("injury_proneness", "Injury Proneness"),
            ("versatility", "Versatility"),
        ],
    ]
};

pub fn all_writable_fields() -> Vec<CustomFieldSpec> {
    WRITABLE_FIELDS.to_vec()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", content = "value", rename_all = "snake_case")]
pub enum CustomOp {
    Set(u32),
    AtLeast(u32),
    Add(i32),
}

impl CustomOp {
    pub fn to_preset_op(self) -> PresetOp {
        match self {
            Self::Set(v) => PresetOp::Set(v),
            Self::AtLeast(v) => PresetOp::AtLeast(v),
            Self::Add(d) => PresetOp::Add(d),
        }
    }
}

impl From<CustomOp> for PresetOp {
    fn from(op: CustomOp) -> Self {
        op.to_preset_op()
    }
}

impl From<PresetOp> for CustomOp {
    fn from(op: PresetOp) -> Self {
        match op {
            PresetOp::Set(v) => Self::Set(v),
            PresetOp::AtLeast(v) => Self::AtLeast(v),
            PresetOp::Add(d) => Self::Add(d),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPresetField {
    pub field: String,
    pub op: CustomOp,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPreset {
    pub name: String,
    #[serde(default)]
    pub fields: Vec<SavedPresetField>,
}

impl SavedPreset {
    pub fn to_core_preset(&self) -> Result<Preset, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(String::from("preset name cannot be empty"));
        }
        if self.fields.is_empty() {
            return Err(format!("preset {name:?} has no fields"));
        }
        let mut fields = Vec::with_capacity(self.fields.len());
        for entry in &self.fields {
            let field = Field::named(&entry.field)
                .ok_or_else(|| format!("unknown writable field {:?}", entry.field))?;
            if matches!(field, Field::Name(_)) {
                return Err(format!(
                    "save-local name references cannot be stored in preset {name:?}"
                ));
            }
            fields.push(PresetField {
                field,
                op: entry.op.into(),
            });
        }
        Ok(Preset {
            name: name.to_owned(),
            fields,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomPresets {
    #[serde(default)]
    pub presets: Vec<SavedPreset>,
}

impl CustomPresets {
    pub fn upsert(&mut self, mut preset: SavedPreset) {
        preset.name = preset.name.trim().to_owned();
        if preset.name.is_empty() {
            return;
        }
        match self.presets.iter_mut().find(|p| p.name == preset.name) {
            Some(existing) => *existing = preset,
            None => self.presets.push(preset),
        }
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.presets.len();
        self.presets.retain(|p| p.name != name);
        self.presets.len() != before
    }

    pub fn find(&self, name: &str) -> Option<&SavedPreset> {
        self.presets.iter().find(|p| p.name == name)
    }

    pub fn load_from(path: &Path) -> Self {
        load_from(path)
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        save_to(path, self)
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    fm_core::paths::config_path(&base, "custom-presets.json")
}

pub fn load_from(path: &Path) -> CustomPresets {
    std::fs::read(path)
        .ok()
        .and_then(|c| serde_json::from_slice(&c).ok())
        .unwrap_or_default()
}

/// The file for an edit: missing is empty, a file that does not parse is an error.
pub fn try_load_from(path: &Path) -> Result<CustomPresets, String> {
    crate::read_list(path)
}

pub fn save_to(path: &Path, presets: &CustomPresets) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serde_json::to_vec_pretty(presets)?)?;
    std::fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_writable_field_resolves_and_covers_all_core_fields() {
        let fields = all_writable_fields();
        let mut keys = HashSet::new();
        let mut attributes = HashSet::new();

        for spec in &fields {
            assert!(
                keys.insert(spec.key),
                "duplicate writable field key {}",
                spec.key
            );
            assert!(
                !spec.label.is_empty(),
                "empty label for writable field {}",
                spec.key
            );
            assert!(
                !spec.group.is_empty(),
                "empty group for writable field {}",
                spec.key
            );
            let parsed = Field::named(spec.key)
                .unwrap_or_else(|| panic!("Field::named rejected {}", spec.key));
            if let Field::Attribute(name) = parsed {
                assert!(attributes.insert(name));
            }
        }

        assert!(keys.contains("ability.current"));
        assert!(keys.contains("ability.potential"));
        for fixed in fm_core::patch::FIXED_FIELDS {
            assert!(
                keys.contains(fixed.name),
                "missing fixed field {}",
                fixed.name
            );
        }

        let layout_attrs = fm_core::layouts::fm27::PLAYER_RECORDS.attribute_field_order;
        assert_eq!(attributes.len(), layout_attrs.len());
        for &attr in layout_attrs {
            assert!(
                attributes.contains(attr),
                "missing layout attribute attribute.{attr}"
            );
        }
        assert_eq!(
            fields.len(),
            2 + fm_core::patch::FIXED_FIELDS.len() + layout_attrs.len()
        );
    }

    #[test]
    fn custom_op_serializes_tagged_and_converts_to_preset_op() {
        let cases = [
            (CustomOp::Set(10_000), PresetOp::Set(10_000), "set"),
            (CustomOp::AtLeast(170), PresetOp::AtLeast(170), "at_least"),
            (CustomOp::Add(-2), PresetOp::Add(-2), "add"),
        ];
        for (custom, core, expected_tag) in cases {
            assert_eq!(PresetOp::from(custom), core);
            assert_eq!(CustomOp::from(core), custom);
            let json = serde_json::to_value(custom).expect("serialize CustomOp");
            assert_eq!(json["op"], expected_tag);
            let roundtrip: CustomOp = serde_json::from_value(json).expect("deserialize CustomOp");
            assert_eq!(roundtrip, custom);
        }
    }

    #[test]
    fn saved_preset_converts_to_core_preset_and_rejects_invalid_entries() {
        let valid = SavedPreset {
            name: String::from("  Wonderkid boost "),
            fields: vec![
                SavedPresetField {
                    field: String::from("ability.potential"),
                    op: CustomOp::AtLeast(180),
                },
                SavedPresetField {
                    field: String::from("attribute.pace"),
                    op: CustomOp::Add(2),
                },
                SavedPresetField {
                    field: String::from("condition"),
                    op: CustomOp::Set(10_000),
                },
            ],
        };
        let core = valid.to_core_preset().expect("valid preset converts");
        assert_eq!(core.name, "Wonderkid boost");
        assert_eq!(core.fields.len(), 3);
        assert_eq!(core.fields[0].field, Field::AbilityPotential);
        assert_eq!(core.fields[0].op, PresetOp::AtLeast(180));
        assert_eq!(core.fields[1].field, Field::Attribute(String::from("pace")));
        assert_eq!(core.fields[1].op, PresetOp::Add(2));
        assert_eq!(
            core.fields[2].field,
            Field::Fixed(fm_core::patch::FixedField::Condition)
        );
        assert_eq!(core.fields[2].op, PresetOp::Set(10_000));

        let empty_name = SavedPreset {
            name: String::from("   "),
            fields: valid.fields.clone(),
        };
        assert!(empty_name.to_core_preset().is_err());

        let no_fields = SavedPreset {
            name: String::from("Empty"),
            fields: Vec::new(),
        };
        assert!(no_fields.to_core_preset().is_err());

        let unknown_field = SavedPreset {
            name: String::from("Broken"),
            fields: vec![SavedPresetField {
                field: String::from("not_a_field"),
                op: CustomOp::Set(10),
            }],
        };
        assert!(unknown_field.to_core_preset().is_err());
        let mut name_field = unknown_field;
        name_field.fields[0].field = String::from("first_name_id");
        assert!(name_field.to_core_preset().is_err());
    }

    #[test]
    fn upsert_remove_find_and_atomic_persistence_round_trip() {
        let folder = std::env::temp_dir().join(format!(
            "fm-scoutr-custom-presets-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join("nested").join("custom-presets.json");
        assert_eq!(load_from(&path), CustomPresets::default());

        let mut store = CustomPresets::default();
        store.upsert(SavedPreset {
            name: String::from("  Full fit "),
            fields: vec![SavedPresetField {
                field: String::from("condition"),
                op: CustomOp::Set(10_000),
            }],
        });
        store.upsert(SavedPreset {
            name: String::from("Pace +1"),
            fields: vec![SavedPresetField {
                field: String::from("attribute.pace"),
                op: CustomOp::Add(1),
            }],
        });
        store.upsert(SavedPreset {
            name: String::from("Full fit"),
            fields: vec![
                SavedPresetField {
                    field: String::from("condition"),
                    op: CustomOp::Set(10_000),
                },
                SavedPresetField {
                    field: String::from("match_sharpness"),
                    op: CustomOp::Set(10_000),
                },
            ],
        });
        store.upsert(SavedPreset {
            name: String::from("   "),
            fields: Vec::new(),
        });

        assert_eq!(store.presets.len(), 2);
        assert_eq!(store.presets[0].name, "Full fit");
        assert_eq!(store.presets[0].fields.len(), 2);
        assert_eq!(store.find("Pace +1").map(|p| p.fields.len()), Some(1));

        save_to(&path, &store).expect("save custom presets");
        assert!(!path.with_extension("json.tmp").exists());
        assert_eq!(CustomPresets::load_from(&path), store);

        assert!(store.remove("Pace +1"));
        assert!(!store.remove("Pace +1"));
        assert!(store.find("Pace +1").is_none());
        assert_eq!(store.presets.len(), 1);

        store.save_to(&path).expect("overwrite custom presets");
        assert_eq!(load_from(&path), store);

        std::fs::write(&path, b"not json").expect("corrupt file");
        assert_eq!(load_from(&path), CustomPresets::default());

        let _ = std::fs::remove_dir_all(&folder);
    }
}
