//! Editing a player's numbers in `game_db`, in place and within a fixed width.
//!
//! Every reader in this crate is one-way: it decodes records and builds JSON. Editing needs the
//! other direction, and the boundary it may cross is narrow on purpose. A field is writable only
//! where all three of these are true: the layout gives its byte offset, the reader gives its
//! width and encoding, and the value fits in that width. That is why the first writable fields
//! are the numbers a player record holds at a fixed position — current and potential ability, and
//! the fifty-four attributes — and why nothing variable-length (a name, a contract, a list) is
//! writable yet: those move every following byte of a 232 MB section, and a writer that does that
//! without a copy of the game to check against is a writer that silently corrupts saves.
//!
//! A patch returns the byte range it changed in the *decompressed* section, which is what a
//! rewritten save is then checked against: the sections a patch did not name must come back
//! byte-identical, and the one it did must differ only inside the ranges reported here.

use std::collections::HashMap;

use crate::bytes::{i16_at, u16_at, u32_at};
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::layouts::PlayerRecordLayout;
use crate::read_session::ReadSession;

/// The section every field here is written in.
pub const SECTION: &str = "game_db";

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
    layout: &'static PlayerRecordLayout,
}

impl GameDb {
    /// The save's own `game_db`, located and decoded far enough to name every player record.
    pub fn read(container: &Container, info: &SaveInfo) -> Result<Self> {
        let session = ReadSession::new(container, info);
        let bytes = session.game_db()?.bytes.clone();
        let index = session.player_index()?;
        Self::from_located(bytes, &index.records.record_offsets, index.record_layout)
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
        let value = self.check("current ability", uid, value, limit)?;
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
        let value = self.check("potential ability", uid, value, limit)?;
        let at = self.record(uid)? as i64 + self.layout.potential_ability_offset;
        self.write_u16(at, value as u16)
    }

    /// Write one attribute, in the levels a profile shows, as a single stored byte.
    pub fn set_attribute(&mut self, uid: u32, name: &str, displayed: u32) -> Result<Edit> {
        let displayed = self.check(name, uid, displayed, i64::from(ATTRIBUTE_DISPLAY_MAX))?;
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

    /// A writable value's own range, which the layout carries and the game's editor uses: the
    /// modified maxima are higher than what a scanned record normally holds, and that is the
    /// point of editing at all.
    fn check(&self, field: &str, uid: u32, value: u32, limit: i64) -> Result<u32> {
        let limit = u32::try_from(limit).unwrap_or(255);
        if value == 0 || value > limit {
            return Err(Error::Patch(format!(
                "{field} is written as 1..={limit}; {value} would read as no value at all or \
                 overrun the field"
            )));
        }
        if !self.players.contains_key(&uid) {
            self.record(uid)?;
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
        let at = usize::try_from(at)
            .map_err(|_| Error::Corrupt(format!("{SECTION}: a field offset is negative")))?;
        let field = self
            .bytes
            .get_mut(at..at + 2)
            .ok_or_else(|| Error::Corrupt(format!("{SECTION}: a field runs past the section")))?;
        let before = field.to_vec();
        field.copy_from_slice(&value.to_le_bytes());
        Ok(Edit {
            section: SECTION,
            offset: at as u64,
            width: 2,
            before,
            after: value.to_le_bytes().to_vec(),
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
mod tests;
