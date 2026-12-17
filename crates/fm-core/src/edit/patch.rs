//! Editing numbers and person-name references in `game_db`, within a fixed width.
//!
//! Every reader in this crate is one-way: it decodes records and builds JSON. Editing needs the
//! other direction, and the boundary it may cross is narrow on purpose. A field is writable only
//! where all three of these are true: the layout gives its byte offset, the reader gives its
//! width and encoding, and the value fits in that width. That is why the writable fields are the
//! numbers a player record holds at a fixed position — current and potential ability, the
//! fifty-four attributes, condition, match sharpness, transfer value, height, the three
//! reputation figures and both foot strengths — plus fixed-width contract fields and existing
//! first/surname/common-name references. No strings or lists are resized: those would move
//! every following byte of a 232 MB section.
//!
//! A patch returns the byte range it changed in the *decompressed* section, which is what a
//! rewritten save is then checked against: the sections a patch did not name must come back
//! byte-identical, and the one it did must differ only inside the ranges reported here.

use std::collections::HashMap;
use std::fmt;

use crate::bytes::{i16_at, u16_at, u32_at};
use crate::container::{Container, Error, Result};
use crate::info::{
    Date, SaveInfo, decode_date, decode_time_slot, encode_date, pack_yyyymmdd, unpack_yyyymmdd,
};
use crate::layouts::{PlayerRecordLayout, fm26, fm27};
use crate::tables::contracts::chain::ContractDecoder;
use crate::tables::contracts::model::squad_status_code;
use crate::tables::contracts::player::ContractOffsets;
use crate::tables::injuries::parse_iso_date;
use crate::tables::session::ReadSession;

mod apply;
mod journal;
mod names;
mod preset;

pub use apply::{AppliedEdit, ApplyReport, Phase, apply, apply_values, apply_with_progress};
pub use journal::{EditRecord, Journal, Restored, UndoReport, undo};
use names::NameIndex;
pub use names::{NameField, PatchValue};
pub use preset::{
    Preset, PresetField, PresetOp, apply_preset, apply_preset_with_progress, builtin_preset,
    builtin_presets,
};

/// The section every field here is written in.
pub const SECTION: &str = "game_db";

/// Every field name this build writes, in the order the help text lists them.
///
/// Built from the one table so the help text cannot drift from what `--set` accepts.
pub fn field_names() -> String {
    let mut names = vec!["ability.current", "ability.potential", "attribute.<name>"];
    names.extend(FIXED_FIELDS.iter().map(|spec| spec.name));
    names.extend(CONTRACT_FIELDS.iter().map(|spec| spec.name));
    names.extend(names::NAME_FIELDS.iter().map(|(name, _)| *name));
    names.join(", ")
}

/// How many displayed levels an attribute has: what a player's profile shows, 1 to 20.
pub const ATTRIBUTE_DISPLAY_MAX: u32 = 20;

/// The 1-to-20 display scale the reader shows and a patch accepts: a stored byte 1-125 maps to
/// 1-25 by `(raw + 2) / 5`, floored at 1. The reader and the writer share this one function,
/// because a scale that differed between them would make a patch report a number the game does
/// not show.
pub fn displayed_attribute(raw: u8) -> u8 {
    ((raw as u32 + 2) / 5).max(1) as u8
}

/// The stored byte that displays as `displayed`, the inverse of [`displayed_attribute`] for
/// every level a profile shows.
fn raw_attribute(displayed: u32) -> u8 {
    (displayed * 5 - 2) as u8
}

/// The condition and match-sharpness scale the save stores: the game shows the value as a
/// percentage, so these are hundredths (0 to 10000, not 0 to 100).
const PERCENT_HUNDREDTHS_MAX: u32 = 10_000;

/// The highest ability the registered player layouts let an edit write. Both FM26 and FM27
/// carry the same modified maximum; a borrowed layout with a lower limit still refuses at write.
const EDITED_ABILITY_MAXIMUM: u32 = 255;

/// A fixed-width number a player record holds outside its ability and attribute runs.
///
/// Every offset comes from [`PlayerRecordLayout`] and every width is the one the player reader
/// decodes. The range is the one the save's own scale uses: the reference decoder documents
/// condition and match sharpness as 0 to 10000, club reputation as 1 to 10000, and the foot
/// bytes on the same 1-to-20 display scale as the attributes. Nothing here guesses a position
/// or a scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedField {
    Condition,
    MatchSharpness,
    TransferValue,
    Height,
    ReputationHome,
    ReputationCurrent,
    ReputationWorld,
    LeftFoot,
    RightFoot,
}

/// One fixed field: the enum value, the name a `--set` uses, and the reader's other spellings.
///
/// This is the one list. `name`, `named` and the help text read it, so adding a field is one
/// entry rather than five.
pub struct FixedFieldSpec {
    pub field: FixedField,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
}

/// Every fixed field this build writes, in the order the help text and journal examples use.
pub const FIXED_FIELDS: &[FixedFieldSpec] = &[
    FixedFieldSpec {
        field: FixedField::Condition,
        name: "condition",
        aliases: &["raw_condition"],
    },
    FixedFieldSpec {
        field: FixedField::MatchSharpness,
        name: "match_sharpness",
        aliases: &["raw_match_sharpness"],
    },
    FixedFieldSpec {
        field: FixedField::TransferValue,
        name: "transfer_value",
        aliases: &[],
    },
    FixedFieldSpec {
        field: FixedField::Height,
        name: "height",
        aliases: &["height_cm"],
    },
    FixedFieldSpec {
        field: FixedField::ReputationHome,
        name: "reputation.home",
        aliases: &[],
    },
    FixedFieldSpec {
        field: FixedField::ReputationCurrent,
        name: "reputation.current",
        aliases: &[],
    },
    FixedFieldSpec {
        field: FixedField::ReputationWorld,
        name: "reputation.world",
        aliases: &[],
    },
    FixedFieldSpec {
        field: FixedField::LeftFoot,
        name: "left_foot",
        aliases: &["foot.left"],
    },
    FixedFieldSpec {
        field: FixedField::RightFoot,
        name: "right_foot",
        aliases: &["foot.right"],
    },
];

impl FixedField {
    /// The field's canonical name, which is also how a `--set` names it.
    pub fn name(self) -> &'static str {
        self.spec().name
    }

    /// The field a name means, accepting the reader's JSON spellings as aliases. Aliases
    /// canonicalise, so `raw_condition` and `condition` are the same field for duplicate checks.
    pub fn named(name: &str) -> Option<Self> {
        FIXED_FIELDS
            .iter()
            .find(|spec| spec.name == name || spec.aliases.contains(&name))
            .map(|spec| spec.field)
    }

    fn spec(self) -> &'static FixedFieldSpec {
        FIXED_FIELDS
            .iter()
            .find(|spec| spec.field == self)
            .expect("every FixedField has a spec in FIXED_FIELDS")
    }

    /// The width the player reader decodes this field with.
    pub fn width(self) -> u8 {
        match self {
            FixedField::Condition
            | FixedField::MatchSharpness
            | FixedField::ReputationHome
            | FixedField::ReputationCurrent
            | FixedField::ReputationWorld => 2,
            FixedField::TransferValue => 4,
            FixedField::Height | FixedField::LeftFoot | FixedField::RightFoot => 1,
        }
    }

    /// The range the save stores the field in, as the reader's own scale documents it.
    pub fn range(self) -> (u32, u32) {
        match self {
            FixedField::Condition | FixedField::MatchSharpness => (0, PERCENT_HUNDREDTHS_MAX),
            // A transfer value of zero reads as no value, and the placeholder is the word the
            // game itself uses for "not set", so neither is a value worth writing.
            FixedField::TransferValue => (1, u32::MAX - 1),
            // Height is one byte in centimetres; zero would read as no height at all.
            FixedField::Height => (1, u32::from(u8::MAX)),
            FixedField::ReputationHome
            | FixedField::ReputationCurrent
            | FixedField::ReputationWorld => (0, PERCENT_HUNDREDTHS_MAX),
            FixedField::LeftFoot | FixedField::RightFoot => (1, ATTRIBUTE_DISPLAY_MAX),
        }
    }
}

/// A fixed-width field stored inside a player's active contract or loan record in `game_db`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContractField {
    Wage,
    Start,
    End,
    SquadStatus,
    LoanEnd,
}

/// One contract field: its canonical name and accepted aliases.
pub struct ContractFieldSpec {
    pub field: ContractField,
    pub name: &'static str,
    pub aliases: &'static [&'static str],
}

pub const CONTRACT_FIELDS: &[ContractFieldSpec] = &[
    ContractFieldSpec {
        field: ContractField::Wage,
        name: "contract.wage",
        aliases: &["wage"],
    },
    ContractFieldSpec {
        field: ContractField::Start,
        name: "contract.start",
        aliases: &[],
    },
    ContractFieldSpec {
        field: ContractField::End,
        name: "contract.end",
        aliases: &[],
    },
    ContractFieldSpec {
        field: ContractField::SquadStatus,
        name: "contract.squad_status",
        aliases: &["squad_status"],
    },
    ContractFieldSpec {
        field: ContractField::LoanEnd,
        name: "loan.end",
        aliases: &[],
    },
];

/// Weekly wage ceiling accepted by `contract.wage` (raw save currency units).
const CONTRACT_WAGE_MAX: u32 = 10_000_000;
const CONTRACT_DATE_MIN: u32 = 1901_01_01;
const CONTRACT_DATE_MAX: u32 = 2200_12_31;

impl ContractField {
    pub fn name(self) -> &'static str {
        self.spec().name
    }

    pub fn named(name: &str) -> Option<Self> {
        CONTRACT_FIELDS
            .iter()
            .find(|spec| spec.name == name || spec.aliases.contains(&name))
            .map(|spec| spec.field)
    }

    fn spec(self) -> &'static ContractFieldSpec {
        CONTRACT_FIELDS
            .iter()
            .find(|spec| spec.field == self)
            .expect("every ContractField has a spec in CONTRACT_FIELDS")
    }

    pub fn width(self) -> u8 {
        match self {
            ContractField::Wage
            | ContractField::Start
            | ContractField::End
            | ContractField::LoanEnd => 4,
            ContractField::SquadStatus => 1,
        }
    }

    pub fn is_date(self) -> bool {
        matches!(
            self,
            ContractField::Start | ContractField::End | ContractField::LoanEnd
        )
    }

    pub fn range(self) -> (u32, u32) {
        match self {
            ContractField::Wage => (0, CONTRACT_WAGE_MAX),
            ContractField::Start | ContractField::End | ContractField::LoanEnd => {
                (CONTRACT_DATE_MIN, CONTRACT_DATE_MAX)
            }
            ContractField::SquadStatus => (1, 22),
        }
    }
}

/// One writable fixed-width field. Name references have their own UID namespace and pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    AbilityCurrent,
    AbilityPotential,
    Attribute(String),
    Fixed(FixedField),
    Contract(ContractField),
    Name(NameField),
}

impl Field {
    /// The field a `--set` name means, or None when this build does not write that name.
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "ability.current" => Field::AbilityCurrent,
            "ability.potential" => Field::AbilityPotential,
            name if name.starts_with("attribute.") => {
                let attribute = &name["attribute.".len()..];
                if attribute.is_empty() {
                    return None;
                }
                Field::Attribute(attribute.to_owned())
            }
            name => {
                if let Some(fixed) = FixedField::named(name) {
                    Field::Fixed(fixed)
                } else if let Some(name) = NameField::named(name) {
                    Field::Name(name)
                } else {
                    Field::Contract(ContractField::named(name)?)
                }
            }
        })
    }

    /// Whether reading or writing this field requires locating the player's contract chain.
    pub fn needs_contracts(&self) -> bool {
        matches!(self, Field::Contract(_))
    }

    /// Parse a user-supplied value for this field into the `u32` representation expected by
    /// [`Field::write`]. Date fields accept `YYYY-MM-DD` or `YYYYMMDD`; `contract.squad_status`
    /// accepts either a numeric code (`1..=22`) or a canonical name such as `star_player`.
    pub fn parse_value(&self, text: &str) -> std::result::Result<u32, String> {
        let trimmed = text.trim();
        match self {
            Field::Contract(field) if field.is_date() => {
                if let Some(date) = parse_iso_date(trimmed) {
                    if encode_date(date, 0).is_some() {
                        return Ok(pack_yyyymmdd(date));
                    }
                    return Err(format!(
                        "{trimmed:?} is not a valid calendar date in 1901-01-01..=2200-12-31"
                    ));
                }
                if let Ok(packed) = trimmed.parse::<u32>()
                    && unpack_yyyymmdd(packed).is_some()
                {
                    return Ok(packed);
                }
                Err(format!(
                    "{trimmed:?} is not a date (expected YYYY-MM-DD, e.g. 2026-12-31)"
                ))
            }
            Field::Contract(ContractField::SquadStatus) => {
                if let Ok(code) = trimmed.parse::<u32>() {
                    return Ok(code);
                }
                squad_status_code(trimmed).map(u32::from).ok_or_else(|| {
                    format!(
                        "{trimmed:?} is not a squad status code (1..=22) or name (e.g. star_player, squad_player, fringe_player, surplus_to_requirements)"
                    )
                })
            }
            _ => trimmed
                .parse::<u32>()
                .map_err(|_| format!("{trimmed:?} is not a number a field can hold")),
        }
    }

    /// The field's canonical name, which is also how a duplicate `--set` is recognised.
    pub fn name(&self) -> String {
        match self {
            Field::AbilityCurrent => String::from("ability.current"),
            Field::AbilityPotential => String::from("ability.potential"),
            Field::Attribute(name) => format!("attribute.{name}"),
            Field::Fixed(field) => String::from(field.name()),
            Field::Contract(field) => String::from(field.name()),
            Field::Name(field) => String::from(field.name()),
        }
    }

    /// The field's width in the decompressed section.
    pub fn width(&self) -> u8 {
        match self {
            Field::AbilityCurrent | Field::AbilityPotential => 2,
            Field::Attribute(_) => 1,
            Field::Fixed(field) => field.width(),
            Field::Contract(field) => field.width(),
            Field::Name(_) => 4,
        }
    }

    /// The range this build writes the field in, on the scale a profile shows.
    ///
    /// Abilities use the modified maximum both registered player layouts carry; a write still
    /// checks the save's own layout, so a borrowed layout with a lower limit refuses the value
    /// rather than writing past it. Attributes and fixed fields use their own documented range.
    pub fn range(&self) -> (u32, u32) {
        match self {
            Field::AbilityCurrent | Field::AbilityPotential => (1, EDITED_ABILITY_MAXIMUM),
            Field::Attribute(_) => (1, ATTRIBUTE_DISPLAY_MAX),
            Field::Fixed(field) => field.range(),
            Field::Contract(field) => field.range(),
            Field::Name(_) => (0, fm27::PERSON_BLOCKS.name_id_limit as u32 - 1),
        }
    }

    /// The value as the reader would read it, on the scale a profile shows.
    pub fn read(&self, db: &GameDb, uid: u32) -> Result<FieldValue> {
        match self {
            Field::AbilityCurrent => db
                .ability(uid)
                .map(|ability| FieldValue::Number(ability.current)),
            Field::AbilityPotential => {
                db.ability(uid).and_then(|ability| match ability.potential {
                    Some(value) => Ok(FieldValue::Number(value)),
                    None => Err(Error::Patch(format!(
                        "uid {uid} potential ability is a range code, not a number"
                    ))),
                })
            }
            Field::Attribute(name) => db
                .attribute(uid, name)
                .map(|value| FieldValue::Number(u32::from(value))),
            Field::Fixed(field) => db.fixed(uid, *field).map(FieldValue::Number),
            Field::Contract(field) => db.contract(uid, *field),
            Field::Name(field) => field.read_id(db, uid).map(FieldValue::Number),
        }
    }

    /// Write the value into the record, after checking it against the field's own range.
    pub fn write(&self, db: &mut GameDb, uid: u32, value: u32) -> Result<Edit> {
        match self {
            Field::AbilityCurrent => db.set_ability_current(uid, value),
            Field::AbilityPotential => db.set_ability_potential(uid, value),
            Field::Attribute(name) => db.set_attribute(uid, name, value),
            Field::Fixed(field) => db.set_fixed(uid, *field, value),
            Field::Contract(field) => db.set_contract(uid, *field, value),
            Field::Name(field) => field.write_id(db, uid, value),
        }
    }

    /// Decode a field's before or after bytes, which is how a journal's hex is read back
    /// without a save in hand.
    pub fn value_from_bytes(&self, bytes: &[u8]) -> Result<FieldValue> {
        if bytes.len() != self.width() as usize {
            return Err(Error::Patch(format!(
                "{} is {} byte(s) wide; the journal holds {}",
                self.name(),
                self.width(),
                bytes.len()
            )));
        }
        Ok(match self {
            Field::AbilityCurrent => {
                FieldValue::Number(u32::from(u16::from_le_bytes([bytes[0], bytes[1]])))
            }
            Field::AbilityPotential => {
                let value = i16::from_le_bytes([bytes[0], bytes[1]]);
                if value < 0 {
                    FieldValue::RangeCode(value)
                } else {
                    FieldValue::Number(u32::from(value as u16))
                }
            }
            Field::Attribute(_) => FieldValue::Number(u32::from(displayed_attribute(bytes[0]))),
            Field::Fixed(FixedField::LeftFoot | FixedField::RightFoot) => {
                FieldValue::Number(u32::from(displayed_attribute(bytes[0])))
            }
            Field::Contract(field) if field.is_date() => {
                let date = decode_date(bytes, 0).ok_or_else(|| {
                    Error::Patch(format!(
                        "{} holds invalid date bytes {bytes:02x?}",
                        self.name()
                    ))
                })?;
                FieldValue::Date(date)
            }
            Field::Fixed(_) | Field::Contract(_) | Field::Name(_) => {
                let mut value = 0u32;
                for (index, byte) in bytes.iter().enumerate() {
                    value |= u32::from(*byte) << (8 * index);
                }
                FieldValue::Number(value)
            }
        })
    }
}

/// A value read back through a [`Field`]: a number, a calendar date, or the negative range code a
/// potential ability may store instead of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldValue {
    Number(u32),
    RangeCode(i16),
    Date(Date),
}

impl fmt::Display for FieldValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldValue::Number(value) => write!(f, "{value}"),
            FieldValue::RangeCode(code) => write!(f, "range code {code}"),
            FieldValue::Date(date) => write!(f, "{date}"),
        }
    }
}

/// One field a patch changed: where it sits in the decompressed section, how wide it is, and the
/// bytes either side of the write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub section: &'static str,
    /// Offset in the *decompressed* section, which is the space a rewritten save is verified in.
    pub offset: u64,
    pub width: u8,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

impl Edit {
    /// The bytes this edit may have touched, for a verification that allows no other change.
    pub fn range(&self) -> std::ops::Range<u64> {
        self.offset..self.offset + u64::from(self.width)
    }
}

/// A player's ability as the record holds it: current is a plain number, potential is either a
/// number or a negative range code, which reads as `None` the way the player reader reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ability {
    pub current: u32,
    pub potential: Option<u32>,
}

/// A `game_db` section open for editing, with every player record a patch can name by uid.
///
/// The bytes are a private copy: a patch changes them and hands them to a writer, so the
/// container a reader opened is never mutated behind its back.
pub struct GameDb {
    bytes: Vec<u8>,
    players: HashMap<u32, u64>,
    contracts: HashMap<u32, ContractOffsets>,
    names: Option<NameIndex>,
    layout: &'static PlayerRecordLayout,
}

impl GameDb {
    /// The save's own `game_db`, located and decoded far enough to name every player record.
    pub fn read(container: &Container, info: &SaveInfo) -> Result<Self> {
        Self::read_for(container, info, &[])
    }

    /// Like [`GameDb::read`], additionally locating active contract/loan offsets for every uid in
    /// `contract_uids` so [`Field::Contract`] fields can be read and written without decoding all
    /// sixty thousand contracts.
    pub fn read_for(container: &Container, info: &SaveInfo, contract_uids: &[u32]) -> Result<Self> {
        Self::read_targets(container, info, contract_uids, &[])
    }

    /// Locate every requested field for a preview, edit or fresh read-back.
    /// A player UID never implicitly resolves to a staff UID, or vice versa.
    pub fn read_for_patch<'a>(
        container: &Container,
        info: &SaveInfo,
        fields: impl IntoIterator<Item = (u32, &'a Field)>,
    ) -> Result<Self> {
        let mut contracts = Vec::new();
        let mut names = Vec::new();
        for (uid, field) in fields {
            match field {
                Field::Contract(_) => contracts.push(uid),
                Field::Name(name) => names.push((uid, *name)),
                _ => {}
            }
        }
        Self::read_targets(container, info, &contracts, &names)
    }

    fn read_targets(
        container: &Container,
        info: &SaveInfo,
        contract_uids: &[u32],
        names: &[(u32, NameField)],
    ) -> Result<Self> {
        if !names.is_empty() {
            NameField::check_layout(info)?;
        }
        let session = ReadSession::new(container, info);
        let bytes = session.game_db()?.bytes.clone();
        let index = session.player_index()?;
        let mut db = Self::from_located(bytes, &index.records.record_offsets, index.record_layout)?;
        if !names.is_empty() {
            db.names = Some(NameIndex::bind(&session, &db, names)?);
        }
        if !contract_uids.is_empty() {
            let clubs = session.clubs()?;
            let contract_layout = if index.major() == 26 {
                &fm26::CONTRACTS
            } else {
                &fm27::CONTRACTS
            };
            let decoder = ContractDecoder::new(contract_layout, &clubs.index);
            let mut wanted: std::collections::HashSet<u32> =
                contract_uids.iter().copied().collect();
            for (position, &offset) in index.records.record_offsets.iter().enumerate() {
                let Some(uid) = u32_at(&db.bytes, offset as i64 + db.layout.uid_offset) else {
                    continue;
                };
                if !wanted.remove(&uid) {
                    continue;
                }
                let (player, window) = index.row_at(&db.bytes, &clubs.index, position)?;
                if let Some(offsets) =
                    decoder.locate_player_offsets(&db.bytes, window, &player, index.clock)?
                {
                    db.contracts.insert(uid, offsets);
                }
                if wanted.is_empty() {
                    break;
                }
            }
        }
        Ok(db)
    }

    /// The same from a section's bytes and the record offsets a scan already found, which is
    /// what makes this testable without a save.
    pub(crate) fn from_located(
        bytes: Vec<u8>,
        offsets: &[u64],
        layout: &'static PlayerRecordLayout,
    ) -> Result<Self> {
        let mut players = HashMap::with_capacity(offsets.len());
        for &offset in offsets {
            let uid = u32_at(&bytes, offset as i64 + layout.uid_offset).ok_or_else(|| {
                Error::Corrupt("game_db: a player record is too short to name".into())
            })?;
            // Two records under one uid would make a patch land on whichever came first, so
            // the ambiguity is an error rather than a coin toss.
            if players.insert(uid, offset).is_some() {
                return Err(Error::Patch(format!(
                    "two player records claim uid {uid}, so a patch cannot say which one"
                )));
            }
        }
        Ok(Self {
            bytes,
            players,
            contracts: HashMap::new(),
            names: None,
            layout,
        })
    }

    /// The section's bytes, as a patch has left them.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    /// A player record by uid, which is the number every reader names a player by.
    fn record(&self, uid: u32) -> Result<u64> {
        self.players
            .get(&uid)
            .copied()
            .ok_or_else(|| Error::Patch(format!("no player record in {SECTION} holds uid {uid}")))
    }

    /// The ability a patch would read back, in the encoding the player reader uses.
    pub fn ability(&self, uid: u32) -> Result<Ability> {
        let record = self.record(uid)? as i64;
        let current = u16_at(&self.bytes, record + self.layout.current_ability_offset)
            .ok_or_else(|| Error::Corrupt(format!("{SECTION}: uid {uid} has no ability bytes")))?;
        let potential = i16_at(&self.bytes, record + self.layout.potential_ability_offset)
            .ok_or_else(|| Error::Corrupt(format!("{SECTION}: uid {uid} has no ability bytes")))?;
        Ok(Ability {
            current: u32::from(current),
            potential: (potential >= 0).then_some(u32::from(potential as u16)),
        })
    }

    /// One attribute as a player's profile shows it, by the name the layout gives it.
    pub fn attribute(&self, uid: u32, name: &str) -> Result<u8> {
        let at = self.attribute_at(uid, name)?;
        let raw = self.bytes.get(at as usize).copied().ok_or_else(|| {
            Error::Corrupt(format!("{SECTION}: uid {uid} has no attribute {name}"))
        })?;
        Ok(displayed_attribute(raw))
    }

    /// Write a player's current ability, which is a two-byte field at the record's first offset.
    pub fn set_ability_current(&mut self, uid: u32, value: u32) -> Result<Edit> {
        let limit = self
            .layout
            .edited_ability_maximum
            .unwrap_or(self.layout.current_ability_range.1);
        let value = self.check_range("current ability", uid, value, 1, limit as u32)?;
        let at = self.record(uid)? as i64 + self.layout.current_ability_offset;
        self.write_u16(at, value as u16)
    }

    /// Write a player's potential ability. A negative potential the record holds is a range code,
    /// so writing a number here replaces that code with the number, which is what the game's own
    /// editor does when it sets a potential.
    pub fn set_ability_potential(&mut self, uid: u32, value: u32) -> Result<Edit> {
        let limit = self
            .layout
            .edited_ability_maximum
            .unwrap_or(self.layout.potential_ability_range.1);
        let value = self.check_range("potential ability", uid, value, 1, limit as u32)?;
        let at = self.record(uid)? as i64 + self.layout.potential_ability_offset;
        self.write_u16(at, value as u16)
    }

    /// Write one attribute, in the levels a profile shows, as a single stored byte.
    pub fn set_attribute(&mut self, uid: u32, name: &str, displayed: u32) -> Result<Edit> {
        let displayed = self.check_range(name, uid, displayed, 1, ATTRIBUTE_DISPLAY_MAX)?;
        let at = self.attribute_at(uid, name)? as i64;
        let before = self.bytes[at as usize];
        let after = raw_attribute(displayed);
        self.bytes[at as usize] = after;
        Ok(Edit {
            section: SECTION,
            offset: at as u64,
            width: 1,
            before: vec![before],
            after: vec![after],
        })
    }

    /// One fixed-width field as the player reader would read it: a stored number, or a foot
    /// strength on the same 1-to-20 display scale as an attribute.
    pub fn fixed(&self, uid: u32, field: FixedField) -> Result<u32> {
        let at = self.fixed_at(uid, field)?;
        let raw = self.unsigned_at(at, field.width())?;
        Ok(match field {
            FixedField::LeftFoot | FixedField::RightFoot => {
                u32::from(displayed_attribute(raw as u8))
            }
            _ => raw,
        })
    }

    /// Write one fixed-width field at the offset the layout gives and the width the reader uses.
    pub fn set_fixed(&mut self, uid: u32, field: FixedField, value: u32) -> Result<Edit> {
        let (minimum, maximum) = field.range();
        let value = self.check_range(field.name(), uid, value, minimum, maximum)?;
        if field == FixedField::TransferValue
            && i64::from(value) == self.layout.transfer_value_placeholder
        {
            return Err(Error::Patch(format!(
                "transfer value {value} is the save's placeholder word, which the reader reports \
                 as no value at all"
            )));
        }
        let at = self.fixed_at(uid, field)?;
        let encoded = match field {
            FixedField::LeftFoot | FixedField::RightFoot => u32::from(raw_attribute(value)),
            _ => value,
        };
        match field.width() {
            1 => self.write_le(at, &[encoded as u8]),
            2 => self.write_le(at, &(encoded as u16).to_le_bytes()),
            4 => self.write_le(at, &encoded.to_le_bytes()),
            width => Err(Error::Corrupt(format!(
                "{SECTION}: {} has an unsupported width {width}",
                field.name()
            ))),
        }
    }

    /// Read one fixed-width contract or loan field for `uid`.
    pub fn contract(&self, uid: u32, field: ContractField) -> Result<FieldValue> {
        let at = self.contract_at(uid, field)?;
        if field.is_date() {
            let date = decode_date(&self.bytes, at).ok_or_else(|| {
                Error::Corrupt(format!(
                    "{SECTION}: uid {uid} {} holds no decodable date",
                    field.name()
                ))
            })?;
            return Ok(FieldValue::Date(date));
        }
        let raw = self.unsigned_at(at as i64, field.width())?;
        Ok(FieldValue::Number(raw))
    }

    /// Write one fixed-width contract or loan field for `uid`.
    pub fn set_contract(&mut self, uid: u32, field: ContractField, value: u32) -> Result<Edit> {
        let (minimum, maximum) = field.range();
        let value = self.check_range(field.name(), uid, value, minimum, maximum)?;
        let at = self.contract_at(uid, field)?;
        if field.is_date() {
            let date = unpack_yyyymmdd(value).ok_or_else(|| {
                Error::Patch(format!(
                    "{} value {value} is not a valid calendar date (expected YYYYMMDD)",
                    field.name()
                ))
            })?;
            let time_slot = decode_time_slot(&self.bytes, at).unwrap_or(0);
            let encoded = encode_date(date, time_slot).ok_or_else(|| {
                Error::Patch(format!(
                    "{} date {date} is outside the save's supported calendar range",
                    field.name()
                ))
            })?;
            return self.write_le(at as i64, &encoded);
        }
        match field.width() {
            1 => self.write_le(at as i64, &[value as u8]),
            4 => self.write_le(at as i64, &value.to_le_bytes()),
            width => Err(Error::Corrupt(format!(
                "{SECTION}: {} has an unsupported width {width}",
                field.name()
            ))),
        }
    }

    fn contract_at(&self, uid: u32, field: ContractField) -> Result<u64> {
        self.record(uid)?;
        let offsets = self.contracts.get(&uid).ok_or_else(|| {
            Error::Patch(format!(
                "uid {uid} has no active contract record in {SECTION} to edit {}",
                field.name()
            ))
        })?;
        match field {
            ContractField::Wage => Ok(offsets.wage),
            ContractField::Start => offsets.start.ok_or_else(|| {
                Error::Patch(format!(
                    "uid {uid} has no editable contract.start date in {SECTION}"
                ))
            }),
            ContractField::End => offsets.end.ok_or_else(|| {
                Error::Patch(format!(
                    "uid {uid} has no editable contract.end date (contract carries no tail)"
                ))
            }),
            ContractField::SquadStatus => offsets.squad_status.ok_or_else(|| {
                Error::Patch(format!(
                    "uid {uid} has no editable contract.squad_status (contract carries no tail)"
                ))
            }),
            ContractField::LoanEnd => offsets.loan_end.ok_or_else(|| {
                Error::Patch(format!(
                    "uid {uid} is not currently on an active loan in {SECTION}"
                ))
            }),
        }
    }

    /// A writable value's own range, which the layout carries and the game's editor uses: the
    /// modified maxima are higher than what a scanned record normally holds, and that is the
    /// point of editing at all.
    fn check_range(
        &self,
        field: &str,
        uid: u32,
        value: u32,
        minimum: u32,
        maximum: u32,
    ) -> Result<u32> {
        if value < minimum || value > maximum {
            return Err(Error::Patch(format!(
                "{field} is written as {minimum}..={maximum}; {value} is outside the range the \
                 save stores it in"
            )));
        }
        if !self.players.contains_key(&uid) {
            self.record(uid)?;
        }
        Ok(value)
    }

    /// The signed record offset of one fixed-width field.
    fn fixed_at(&self, uid: u32, field: FixedField) -> Result<i64> {
        let record = self.record(uid)? as i64;
        let offset = match field {
            FixedField::Condition => self.layout.condition_offset,
            FixedField::MatchSharpness => self.layout.match_sharpness_offset,
            FixedField::TransferValue => self.layout.transfer_value_offset,
            FixedField::Height => self.layout.height_offset,
            FixedField::ReputationHome => self.layout.home_reputation_offset,
            FixedField::ReputationCurrent => self.layout.current_reputation_offset,
            FixedField::ReputationWorld => self.layout.world_reputation_offset,
            FixedField::LeftFoot => self.layout.attributes_offset + self.layout.left_foot_index,
            FixedField::RightFoot => self.layout.attributes_offset + self.layout.right_foot_index,
        };
        Ok(record + offset)
    }

    /// An unsigned little-endian number, bounded by the section.
    fn unsigned_at(&self, at: i64, width: u8) -> Result<u32> {
        let at = usize::try_from(at)
            .map_err(|_| Error::Corrupt(format!("{SECTION}: a field offset is negative")))?;
        let bytes = self
            .bytes
            .get(at..at + width as usize)
            .ok_or_else(|| Error::Corrupt(format!("{SECTION}: a field runs past the section")))?;
        let mut value = 0u32;
        for (index, byte) in bytes.iter().enumerate() {
            value |= u32::from(*byte) << (8 * index);
        }
        Ok(value)
    }

    fn attribute_at(&self, uid: u32, name: &str) -> Result<u64> {
        let record = self.record(uid)? as i64;
        let index = self
            .layout
            .attribute_field_order
            .iter()
            .position(|attribute| *attribute == name)
            .ok_or_else(|| {
                Error::Patch(format!(
                    "{name:?} is not an attribute this layout names; it holds {} of them",
                    self.layout.attribute_field_order.len()
                ))
            })?;
        // The stored byte is the attribute's own index, shifted past the two foot bytes the
        // layout keeps inside the same run: the reader skips them, so a writer must too.
        let first_foot = self
            .layout
            .left_foot_index
            .min(self.layout.right_foot_index);
        let stored = index as i64 + if (index as i64) >= first_foot { 2 } else { 0 };
        Ok((record + self.layout.attributes_offset + stored) as u64)
    }

    fn write_u16(&mut self, at: i64, value: u16) -> Result<Edit> {
        self.write_le(at, &value.to_le_bytes())
    }

    fn write_le(&mut self, at: i64, after: &[u8]) -> Result<Edit> {
        let at = usize::try_from(at)
            .map_err(|_| Error::Corrupt(format!("{SECTION}: a field offset is negative")))?;
        let field = self
            .bytes
            .get_mut(at..at + after.len())
            .ok_or_else(|| Error::Corrupt(format!("{SECTION}: a field runs past the section")))?;
        let before = field.to_vec();
        field.copy_from_slice(after);
        Ok(Edit {
            section: SECTION,
            offset: at as u64,
            width: after.len() as u8,
            before,
            after: after.to_vec(),
        })
    }
}

/// Locate the player records of a decompressed `game_db`, which is how a test builds a `GameDb`
/// from bytes rather than from a save: a real save locates them through the read session.
#[cfg(test)]
pub(crate) fn player_offsets(
    bytes: &[u8],
    records: &'static PlayerRecordLayout,
    pools: &'static crate::layouts::NamePoolLayout,
) -> Result<Vec<u64>> {
    let pools = crate::scan::locate_name_pools(bytes, pools)?;
    Ok(crate::scan::locate_player_records(bytes, pools.end_offset, records)?.record_offsets)
}

#[cfg(test)]
pub(crate) mod fixtures;

#[cfg(test)]
mod tests;
