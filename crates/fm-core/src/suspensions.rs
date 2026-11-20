//! Locate pending suspensions and associate each with its player record.

use std::collections::{HashMap, HashSet};

use crate::bytes::{byte_at, starts_with, u16_at};
use crate::info::{Date, decode_date};
use crate::json::{self, JsonObject};
use crate::layouts::SuspensionLayout;
use crate::players::Player;
use crate::scan::for_each_match;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Competition,
    Nation,
    Unknown,
}

#[derive(Debug, Clone, Copy)]
pub struct Suspension {
    pub scope: Scope,
    pub scope_code: u8,
    pub scope_id: u16,
    pub issued_date: Date,
    pub e7: u16,
}

impl Suspension {
    pub(crate) fn write_json(out: &mut String, ban: &Self) {
        json::object(out, |out| ban.write_fields(out));
    }

    pub(crate) fn row_json(self, player: &Player) -> String {
        let mut row = String::with_capacity(256);
        json::object(&mut row, |out| {
            out.number("player_uid", u64::from(player.uid));
            out.optional_text("player_name", player.name.as_deref());
            out.optional_number("club_uid", player.club_uid.map(u64::from));
            out.optional_text("club_name", player.club_name.as_deref());
            self.write_fields(out);
            out.object("unknown", |out| out.number("e7", u64::from(self.e7)));
        });
        row
    }

    fn write_fields(self, out: &mut JsonObject<'_>) {
        let label = match self.scope {
            Scope::Competition => "competition",
            Scope::Nation => "nation",
            Scope::Unknown => "unknown",
        };
        out.text("scope", label);
        out.number("scope_code", u64::from(self.scope_code));
        let id = u64::from(self.scope_id);
        out.optional_number(
            "competition_id",
            (self.scope == Scope::Competition).then_some(id),
        );
        out.null("competition_name");
        out.optional_number("nation_id", (self.scope == Scope::Nation).then_some(id));
        out.optional_date("issued_date", Some(self.issued_date));
    }
}

pub(crate) fn locate(
    game_db: &[u8],
    record_offsets: &[u64],
    layout: &SuspensionLayout,
) -> HashMap<usize, Vec<Suspension>> {
    let Some(&first_player) = record_offsets.first() else {
        return HashMap::new();
    };
    let region_start = (first_player as i64 - layout.owner_back_offset).max(0);
    // Both forms have the same entry core. Probe its non-FF byte to avoid visiting every
    // padding run in the database, then verify all of the form's markers.
    let core: Vec<_> = layout
        .signature
        .iter()
        .copied()
        .filter(|&(offset, _)| offset < layout.entry_core_bytes)
        .collect();
    let Some((anchor, byte)) = core
        .iter()
        .find(|&&(_, value)| value != 0xff)
        .or_else(|| core.first())
        .copied()
    else {
        return HashMap::new();
    };
    let signature_start = layout
        .signature
        .iter()
        .map(|&(offset, _)| offset)
        .min()
        .unwrap_or_default();
    let mut entries = HashMap::<usize, Vec<(i64, Suspension)>>::new();
    let mut attached = HashSet::new();
    let earliest_anchor = region_start + anchor - signature_start;
    for_each_match(
        game_db,
        &[byte as u8],
        earliest_anchor.max(0) as usize,
        game_db.len(),
        &mut |hit| {
            let at = hit as i64 - anchor;
            let parent_at = at - layout.parent_prefix.len() as i64 - 1;
            if at < 0 || !matches_signature(game_db, at, &core) {
                return true;
            }
            let Some(position) = owner(record_offsets, at, layout.owner_back_offset) else {
                return true;
            };
            if at + signature_start >= region_start
                && matches_signature(game_db, at, layout.signature)
                && let Some(entry) = read_entry(game_db, at, layout)
            {
                entries.entry(position).or_default().push((at, entry));
            }
            let owner_start = (record_offsets[position] as i64 - layout.owner_back_offset).max(0);
            if parent_at < owner_start || !starts_with(game_db, layout.parent_prefix, parent_at) {
                return true;
            }
            let owner_end = record_offsets
                .get(position + 1)
                .map_or(game_db.len() as i64, |offset| {
                    *offset as i64 - layout.owner_back_offset
                });
            let count = byte_at(game_db, at - 1).unwrap_or_default();
            if let Some(pending) = read_parent(game_db, at, owner_end, count, layout, &core) {
                for (offset, entry) in pending {
                    if attached.insert(offset) {
                        entries.entry(position).or_default().push((offset, entry));
                    }
                }
            }
            true
        },
    );
    entries
        .into_iter()
        .map(|(position, mut entries)| {
            entries.sort_by_key(|&(offset, _)| offset);
            (position, entries.into_iter().map(|(_, ban)| ban).collect())
        })
        .collect()
}

fn owner(offsets: &[u64], at: i64, owner_back: i64) -> Option<usize> {
    let lookup = u64::try_from(at + owner_back).ok()?;
    offsets
        .partition_point(|&offset| offset <= lookup)
        .checked_sub(1)
}

fn matches_signature(game_db: &[u8], at: i64, signature: &[(i64, i64)]) -> bool {
    signature
        .iter()
        .all(|&(offset, value)| byte_at(game_db, at + offset) == Some(value as u8))
}

fn read_entry(game_db: &[u8], at: i64, layout: &SuspensionLayout) -> Option<Suspension> {
    let scope_id = u16_at(game_db, at + layout.scope_id_offset)?;
    let (min, max) = layout.scope_id_exclusive_range;
    if i64::from(scope_id) <= min || i64::from(scope_id) >= max {
        return None;
    }
    let scope_code = byte_at(game_db, at + layout.scope_code_offset)?;
    let code = i64::from(scope_code);
    let scope = if code == layout.competition_scope_code {
        Scope::Competition
    } else if layout.nation_scope_codes.contains(&code) {
        Scope::Nation
    } else {
        Scope::Unknown
    };
    Some(Suspension {
        scope,
        scope_code,
        scope_id,
        issued_date: decode_date(game_db, (at + layout.issued_date_offset) as u64)?,
        e7: u16_at(game_db, at + layout.unknown_e7_offset)?,
    })
}

/// A parent contributes attached entries only once its entire count has been walked.
fn read_parent(
    game_db: &[u8],
    mut at: i64,
    end: i64,
    count: u8,
    layout: &SuspensionLayout,
    core: &[(i64, i64)],
) -> Option<Vec<(i64, Suspension)>> {
    let mut linked = Vec::new();
    for _ in 0..count {
        let suffix = at + layout.entry_core_bytes;
        if suffix > end || !matches_signature(game_db, at, core) {
            return None;
        }
        let ban = read_entry(game_db, at, layout)?;
        let null_end = suffix + layout.null_suffix.len() as i64;
        if null_end <= end && starts_with(game_db, layout.null_suffix, suffix) {
            at = null_end;
        } else if is_linked(game_db, at, end, layout) {
            linked.push((at, ban));
            at += layout.linked_entry_bytes;
        } else {
            return None;
        }
    }
    Some(linked)
}

fn is_linked(game_db: &[u8], at: i64, end: i64, layout: &SuspensionLayout) -> bool {
    at + layout.linked_entry_bytes <= end
        && matches_signature(game_db, at, layout.linked_signature)
        && byte_at(game_db, at + layout.linked_flag_offset)
            .is_some_and(|flag| layout.linked_flag_values.contains(&i64::from(flag)))
        && decode_date(game_db, (at + layout.linked_date_offset) as u64).is_some()
}
