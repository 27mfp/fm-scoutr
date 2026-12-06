//! User-defined player-edit presets: named groups of fixed-width field operations saved in the
//! user's config directory.
//!
//! Each preset stores canonical `fm_core::patch::Field` keys paired with a [`CustomOp`] (`Set`,
//! `AtLeast`, or `Add`), and converts cleanly to [`fm_core::patch::Preset`] for preview or apply.
//! The file is replaced atomically so a crash mid-write leaves the previous presets intact.

use std::path::{Path, PathBuf};

use fm_core::patch::{Field, Preset, PresetField, PresetOp};
use serde::{Deserialize, Serialize};

/// Metadata for one fixed-width player field that can be targeted by a custom preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomFieldSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
}

/// Every fixed-width player field supported by [`fm_core::patch::Field::named`]: ability, match
/// readiness, club/physical metadata, reputation, both feet, and all 52 player attributes (47
/// visible + 5 hidden, matching the 54-byte attribute run together with `left_foot` and
/// `right_foot`).
pub fn all_writable_fields() -> Vec<CustomFieldSpec> {
    vec![
        // Ability
        CustomFieldSpec {
            key: "ability.current",
            label: "Current ability",
            group: "Ability",
        },
        CustomFieldSpec {
            key: "ability.potential",
            label: "Potential ability",
            group: "Ability",
        },
        // Match readiness
        CustomFieldSpec {
            key: "condition",
            label: "Condition",
            group: "Match readiness",
        },
        CustomFieldSpec {
            key: "match_sharpness",
            label: "Match sharpness",
            group: "Match readiness",
        },
        // Club & contract
        CustomFieldSpec {
            key: "transfer_value",
            label: "Transfer value",
            group: "Club & contract",
        },
        CustomFieldSpec {
            key: "height",
            label: "Height",
            group: "Club & contract",
        },
        // Reputation
        CustomFieldSpec {
            key: "reputation.home",
            label: "Home reputation",
            group: "Reputation",
        },
        CustomFieldSpec {
            key: "reputation.current",
            label: "Current reputation",
            group: "Reputation",
        },
        CustomFieldSpec {
            key: "reputation.world",
            label: "World reputation",
            group: "Reputation",
        },
        // Feet
        CustomFieldSpec {
            key: "left_foot",
            label: "Left foot",
            group: "Feet",
        },
        CustomFieldSpec {
            key: "right_foot",
            label: "Right foot",
            group: "Feet",
        },
        // Technical (10)
        CustomFieldSpec {
            key: "attribute.crossing",
            label: "Crossing",
            group: "Technical",
        },
        CustomFieldSpec {
            key: "attribute.dribbling",
            label: "Dribbling",
            group: "Technical",
        },
        CustomFieldSpec {
            key: "attribute.finishing",
            label: "Finishing",
            group: "Technical",
        },
        CustomFieldSpec {
            key: "attribute.first_touch",
            label: "First Touch",
            group: "Technical",
        },
        CustomFieldSpec {
            key: "attribute.heading",
            label: "Heading",
            group: "Technical",
        },
        CustomFieldSpec {
            key: "attribute.long_shots",
            label: "Long Shots",
            group: "Technical",
        },
        CustomFieldSpec {
            key: "attribute.marking",
            label: "Marking",
            group: "Technical",
        },
        CustomFieldSpec {
            key: "attribute.passing",
            label: "Passing",
            group: "Technical",
        },
        CustomFieldSpec {
            key: "attribute.tackling",
            label: "Tackling",
            group: "Technical",
        },
        CustomFieldSpec {
            key: "attribute.technique",
            label: "Technique",
            group: "Technical",
        },
        // Mental (14)
        CustomFieldSpec {
            key: "attribute.aggression",
            label: "Aggression",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.anticipation",
            label: "Anticipation",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.bravery",
            label: "Bravery",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.composure",
            label: "Composure",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.concentration",
            label: "Concentration",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.decisions",
            label: "Decisions",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.determination",
            label: "Determination",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.flair",
            label: "Flair",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.leadership",
            label: "Leadership",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.off_the_ball",
            label: "Off the Ball",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.positioning",
            label: "Positioning",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.teamwork",
            label: "Teamwork",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.vision",
            label: "Vision",
            group: "Mental",
        },
        CustomFieldSpec {
            key: "attribute.work_rate",
            label: "Work Rate",
            group: "Mental",
        },
        // Physical (8)
        CustomFieldSpec {
            key: "attribute.acceleration",
            label: "Acceleration",
            group: "Physical",
        },
        CustomFieldSpec {
            key: "attribute.agility",
            label: "Agility",
            group: "Physical",
        },
        CustomFieldSpec {
            key: "attribute.balance",
            label: "Balance",
            group: "Physical",
        },
        CustomFieldSpec {
            key: "attribute.jumping_reach",
            label: "Jumping Reach",
            group: "Physical",
        },
        CustomFieldSpec {
            key: "attribute.natural_fitness",
            label: "Natural Fitness",
            group: "Physical",
        },
        CustomFieldSpec {
            key: "attribute.pace",
            label: "Pace",
            group: "Physical",
        },
        CustomFieldSpec {
            key: "attribute.stamina",
            label: "Stamina",
            group: "Physical",
        },
        CustomFieldSpec {
            key: "attribute.strength",
            label: "Strength",
            group: "Physical",
        },
        // Goalkeeping (11)
        CustomFieldSpec {
            key: "attribute.aerial_reach",
            label: "Aerial Reach",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.command_of_area",
            label: "Command of Area",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.communication",
            label: "Communication",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.eccentricity",
            label: "Eccentricity",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.handling",
            label: "Handling",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.kicking",
            label: "Kicking",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.one_on_ones",
            label: "One on Ones",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.punching",
            label: "Punching",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.reflexes",
            label: "Reflexes",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.rushing_out",
            label: "Rushing Out",
            group: "Goalkeeping",
        },
        CustomFieldSpec {
            key: "attribute.throwing",
            label: "Throwing",
            group: "Goalkeeping",
        },
        // Set Pieces (4)
        CustomFieldSpec {
            key: "attribute.corners",
            label: "Corners",
            group: "Set Pieces",
        },
        CustomFieldSpec {
            key: "attribute.free_kick_taking",
            label: "Free Kick Taking",
            group: "Set Pieces",
        },
        CustomFieldSpec {
            key: "attribute.long_throws",
            label: "Long Throws",
            group: "Set Pieces",
        },
        CustomFieldSpec {
            key: "attribute.penalty_taking",
            label: "Penalty Taking",
            group: "Set Pieces",
        },
        // Hidden (5)
        CustomFieldSpec {
            key: "attribute.consistency",
            label: "Consistency",
            group: "Hidden",
        },
        CustomFieldSpec {
            key: "attribute.dirtiness",
            label: "Dirtiness",
            group: "Hidden",
        },
        CustomFieldSpec {
            key: "attribute.important_matches",
            label: "Important Matches",
            group: "Hidden",
        },
        CustomFieldSpec {
            key: "attribute.injury_proneness",
            label: "Injury Proneness",
            group: "Hidden",
        },
        CustomFieldSpec {
            key: "attribute.versatility",
            label: "Versatility",
            group: "Hidden",
        },
    ]
}

/// Serializable preset operation corresponding to [`fm_core::patch::PresetOp`].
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
            Self::Set(value) => PresetOp::Set(value),
            Self::AtLeast(value) => PresetOp::AtLeast(value),
            Self::Add(delta) => PresetOp::Add(delta),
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
            PresetOp::Set(value) => Self::Set(value),
            PresetOp::AtLeast(value) => Self::AtLeast(value),
            PresetOp::Add(delta) => Self::Add(delta),
        }
    }
}

/// One field entry inside a [`SavedPreset`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPresetField {
    pub field: String,
    pub op: CustomOp,
}

/// A named user-defined preset persisted as JSON.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedPreset {
    pub name: String,
    #[serde(default)]
    pub fields: Vec<SavedPresetField>,
}

impl SavedPreset {
    /// Convert this saved preset into an executable [`fm_core::patch::Preset`].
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

/// All custom presets saved by the reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomPresets {
    #[serde(default)]
    pub presets: Vec<SavedPreset>,
}

impl CustomPresets {
    /// Insert a preset or replace an existing preset with the same name in place, keeping list
    /// order stable.
    pub fn upsert(&mut self, mut preset: SavedPreset) {
        preset.name = preset.name.trim().to_owned();
        if preset.name.is_empty() {
            return;
        }
        match self
            .presets
            .iter_mut()
            .find(|existing| existing.name == preset.name)
        {
            Some(existing) => *existing = preset,
            None => self.presets.push(preset),
        }
    }

    /// Remove the preset with this exact name. Returns whether a preset was removed.
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.presets.len();
        self.presets.retain(|preset| preset.name != name);
        self.presets.len() != before
    }

    /// Look up a saved preset by exact name.
    pub fn find(&self, name: &str) -> Option<&SavedPreset> {
        self.presets.iter().find(|preset| preset.name == name)
    }

    /// Load presets from `path`, falling back to an empty list if missing or unreadable.
    #[cfg(test)]
    pub fn load_from(path: &Path) -> Self {
        load_from(path)
    }

    /// Atomically persist these presets to `path`.
    #[cfg(test)]
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        save_to(path, self)
    }
}

#[cfg_attr(test, allow(dead_code))]
pub fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    fm_core::paths::config_path(&base, "custom-presets.json")
}

/// A missing or unreadable file is an empty preset list.
pub fn load_from(path: &Path) -> CustomPresets {
    std::fs::read(path)
        .ok()
        .and_then(|contents| serde_json::from_slice(&contents).ok())
        .unwrap_or_default()
}

pub fn save_to(path: &Path, presets: &CustomPresets) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let serialized = serde_json::to_vec_pretty(presets)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serialized)?;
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

        // Every fixed field and both abilities must be represented.
        assert!(keys.contains("ability.current"));
        assert!(keys.contains("ability.potential"));
        for fixed in fm_core::patch::FIXED_FIELDS {
            assert!(
                keys.contains(fixed.name),
                "missing fixed field {}",
                fixed.name
            );
        }

        // Every attribute in the registered FM27 layout must match 1-to-1 (52 non-foot attributes
        // + left_foot + right_foot = 54 attribute slots in the player record).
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
        // Replacing an existing name updates in place and keeps order.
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
        // Blank names are ignored.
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
