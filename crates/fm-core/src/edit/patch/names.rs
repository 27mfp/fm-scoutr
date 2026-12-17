//! Only the three u32 references are writable, never the pools, inline legal name,
//! separator bytes or the person's identity. ID zero is a valid table entry.

use std::collections::{HashMap, HashSet};

use super::{Edit, Field, GameDb, SECTION};
use crate::container::{Error, Result};
use crate::layouts::PersonBlockLayout;
use crate::players::PlayerDecoder;
use crate::scan::{MISSING_REFERENCE, NamePools, PoolIndex};
use crate::tables::session::ReadSession;

/// Save-local input. Text is resolved against the same immutable name pools as the
/// edit, not against a catalogue or an earlier read of another save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchValue {
    Number(u32),
    Name(String),
}

impl From<u32> for PatchValue {
    fn from(value: u32) -> Self {
        Self::Number(value)
    }
}

impl Field {
    pub fn parse_input(&self, text: &str) -> std::result::Result<PatchValue, String> {
        if matches!(self, Self::Name(_)) {
            if text.trim().is_empty() {
                return Err("a name must not be blank".into());
            }
            if !text.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(PatchValue::Name(text.to_owned()));
            }
        }
        self.parse_value(text).map(PatchValue::Number)
    }

    pub fn write_input(&self, db: &mut GameDb, uid: u32, input: &PatchValue) -> Result<Edit> {
        let value = match (self, input) {
            (_, PatchValue::Number(value)) => *value,
            (Field::Name(field), PatchValue::Name(text)) => field.resolve(db, text)?,
            (_, PatchValue::Name(_)) => {
                return Err(Error::Patch(format!(
                    "{} is not a name reference",
                    self.name()
                )));
            }
        };
        self.write(db, uid, value)
    }
}

/// A staff edit requires the explicit `staff.` prefix. Unqualified fields always
/// mean a player, even if a staff row exists with the requested UID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameField {
    First,
    Surname,
    Common,
    StaffFirst,
    StaffSurname,
    StaffCommon,
}

pub(super) const NAME_FIELDS: &[(&str, NameField)] = &[
    ("first_name_id", NameField::First),
    ("surname_id", NameField::Surname),
    ("common_name_id", NameField::Common),
    ("staff.first_name_id", NameField::StaffFirst),
    ("staff.surname_id", NameField::StaffSurname),
    ("staff.common_name_id", NameField::StaffCommon),
];

impl NameField {
    /// Name IDs cannot be written with a borrowed layout, even on an explicit opt-in.
    pub fn check_layout(info: &crate::SaveInfo) -> Result<()> {
        if !info.known_build
            || !info
                .section_schemas
                .iter()
                .any(|(s, v)| s == SECTION && *v == 4000)
        {
            return Err(Error::Patch(
                "name edits require a registered build and game_db schema 4000; borrowed layouts are not allowed".into()
            ));
        }
        Ok(())
    }

    pub(super) fn named(name: &str) -> Option<Self> {
        NAME_FIELDS
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, f)| *f)
    }

    pub fn name(self) -> &'static str {
        NAME_FIELDS
            .iter()
            .find(|(_, f)| *f == self)
            .expect("every name field is registered")
            .0
    }

    fn staff(self) -> bool {
        matches!(
            self,
            Self::StaffFirst | Self::StaffSurname | Self::StaffCommon
        )
    }

    fn binding(self, db: &GameDb) -> Result<(&NameIndex, &PoolIndex, i64)> {
        let index = db.names.as_ref().ok_or_else(|| {
            Error::Patch("name fields must be bound with GameDb::read_for_patch".into())
        })?;
        let pools = &index.pools;
        let layout = index.layout;
        let (pool, offset) = match self {
            Self::First | Self::StaffFirst => (
                &pools.first_names,
                layout.first_name_id_offset_from_block_start,
            ),
            Self::Surname | Self::StaffSurname => {
                (&pools.surnames, layout.surname_id_offset_from_block_start)
            }
            Self::Common | Self::StaffCommon => (
                &pools.common_names,
                layout.common_name_id_offset_from_block_start,
            ),
        };
        Ok((index, pool, offset))
    }

    /// The reader has a common-name display fallback into other tables. A write
    /// must never use it: an ID refers to its own table or is refused.
    pub(super) fn validate_id(self, db: &GameDb, id: u32) -> Result<()> {
        let (index, pool, _) = self.binding(db)?;
        if i64::from(id) >= index.layout.name_id_limit
            || pool
                .name_at(&db.bytes, id)?
                .is_none_or(|name| name.trim().is_empty())
        {
            return Err(Error::Patch(format!(
                "{} {id} is not a populated entry in its name table",
                self.name()
            )));
        }
        Ok(())
    }

    fn resolve(self, db: &GameDb, text: &str) -> Result<u32> {
        let (_, pool, _) = self.binding(db)?;
        let mut found = None;
        for id in pool.ids() {
            if pool.name_at(&db.bytes, id)? == Some(text) && found.replace(id).is_some() {
                return Err(Error::Patch(format!(
                    "ambiguous name in the {} table; pass the exact ID",
                    self.name()
                )));
            }
        }
        found.ok_or_else(|| {
            Error::Patch(format!("no exact match in the {} name table", self.name()))
        })
    }

    pub(super) fn offset(self, db: &GameDb, uid: u32) -> Result<i64> {
        let (index, _, offset) = self.binding(db)?;
        let starts = if self.staff() {
            &index.staff
        } else {
            &index.players
        };
        let start = starts.get(&uid).ok_or_else(|| {
            Error::Patch(format!(
                "uid {uid} has no editable block for {}",
                self.name()
            ))
        })?;
        Ok(start + offset)
    }

    pub(super) fn read_id(self, db: &GameDb, uid: u32) -> Result<u32> {
        let id = db.unsigned_at(self.offset(db, uid)?, 4)?;
        if id != MISSING_REFERENCE {
            self.validate_id(db, id)?;
        }
        Ok(id)
    }

    pub(super) fn write_id(self, db: &mut GameDb, uid: u32, id: u32) -> Result<Edit> {
        // The missing sentinel is valid as a before value (and for undo), not as a target.
        self.read_id(db, uid)?;
        self.validate_id(db, id)?;
        db.write_le(self.offset(db, uid)?, &id.to_le_bytes())
    }
}

pub(super) struct NameIndex {
    layout: &'static PersonBlockLayout,
    pools: NamePools,
    players: HashMap<u32, i64>,
    staff: HashMap<u32, i64>,
}

impl NameIndex {
    pub(super) fn bind(
        session: &ReadSession<'_>,
        db: &GameDb,
        targets: &[(u32, NameField)],
    ) -> Result<Self> {
        let index = session.player_index()?;
        let mut players = HashMap::new();
        let mut wanted = HashSet::new();
        let mut layout = index.person_layout.clone();
        // FM26 reads the first match; editing needs exactly one on both layouts.
        layout.require_unique_candidate = true;
        let decoder = PlayerDecoder::new(
            index.record_layout,
            &layout,
            &index.pools,
            index.clock,
            &session.clubs()?.index,
        );
        let offsets = &index.records.record_offsets;
        for &(uid, field) in targets {
            if field.staff() {
                wanted.insert(uid);
                continue;
            }
            if players.contains_key(&uid) {
                continue;
            }
            let record = db.record(uid)?;
            let pos = offsets
                .binary_search(&record)
                .map_err(|_| Error::Patch(format!("uid {uid} is not in the player index")))?;
            let next = offsets.get(pos + 1).copied();
            let (_, window) = decoder.decode_record(
                &db.bytes,
                record,
                next.unwrap_or(db.bytes.len() as u64),
                next.is_none(),
            )?;
            let start = window
                .person_start
                .filter(|&start| {
                    window.object_end.is_some()
                        && start + layout.trait_bits_offset_from_block_start
                            >= window.start + db.layout.decode_extent
                })
                .ok_or_else(|| {
                    Error::Patch(format!(
                        "player uid {uid} has no unique editable person block"
                    ))
                })?;
            players.insert(uid, start);
        }
        let staff = if wanted.is_empty() {
            HashMap::new()
        } else {
            crate::staff::edit_name_starts(session, &wanted)?
        };
        Ok(Self {
            layout: index.person_layout,
            pools: index.pools.clone(),
            players,
            staff,
        })
    }
}

#[cfg(test)]
mod tests;
