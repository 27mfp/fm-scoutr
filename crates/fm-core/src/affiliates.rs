//! The `affiliates` table: the groups of clubs one club controls, as `feeder_man` stores them.
//!
//! Ported from `fmsave`'s `readers/affiliates.py`, quirks included. The section is a header and
//! then variable-length groups back to back, so there is nothing to search for: the walk starts
//! at the layout's group offset and consumes exactly as many groups as the header claims. It has
//! to end on the section's last byte. That is the whole structural check, and it is a strong
//! one, because the only way to land on the last byte is to have read every count in between
//! correctly: a header read one byte out claims a group count of millions and fails on the first
//! group it cannot fit.
//!
//! A member is a **club index**, not a club uid, resolved through the same index the `clubs`
//! table publishes. The reference resolves it with no offset of one, which is the measured index
//! space: an index read one higher would still resolve most members, so only the resolve share
//! tells the two apart. A stored index no club record claims leaves that member's uid and name
//! empty and is counted; every save measured carries a handful of those, because the indexes fall
//! in gaps of the index rather than naming another club.
//!
//! The club index is read through the `clubs` reader, so a save whose club records fail their
//! checks fails here too rather than naming members from an index it could not vouch for.

use std::time::Instant;

use crate::ReadSession;
use crate::bytes::u32_at;
use crate::clubs::ClubIndex;
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::json;
use crate::layouts::{AffiliateGroupLayout, fm26, fm27};

/// The section the groups are stored in.
const FEEDER_SECTION: &str = "feeder_man";

/// One group of clubs: the row the table publishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffiliateGroup {
    /// The group's position in the section, counted from zero.
    pub group_index: u32,
    /// Each member's club uid, `None` where no club record claims its stored index.
    pub club_uids: Vec<Option<u32>>,
    /// Each member's club name, `None` where no club record claims its stored index.
    pub club_names: Vec<Option<String>>,
}

impl AffiliateGroup {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives an `AffiliateGroup`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(32 + self.club_uids.len() * 32);
        json::object(&mut out, |out| {
            out.number("group_index", u64::from(self.group_index));
            out.array("club_uids", &self.club_uids, |out, uid| match uid {
                Some(uid) => out.push_str(&uid.to_string()),
                None => out.push_str("null"),
            });
            out.array("club_names", &self.club_names, |out, name| match name {
                Some(name) => json::push_json_string(out, name),
                None => out.push_str("null"),
            });
        });
        out
    }
}

/// The affiliate groups of one save.
pub struct AffiliateTable {
    pub groups: Vec<AffiliateGroup>,
    /// Every member of every group.
    pub members: u32,
    /// How many members a club record claimed.
    pub members_resolved: u32,
    pub section_ms: f64,
    pub walk_ms: f64,
}

impl AffiliateTable {
    /// Every row's JSON line, in stored group order.
    pub fn json_lines(&self) -> Vec<String> {
        self.groups.iter().map(AffiliateGroup::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        format!(
            "{} groups, {} members ({} resolved) in {:.1} ms: walk {:.1} ms (feeder_man section \
             {:.1} ms)",
            self.groups.len(),
            self.members,
            self.members_resolved,
            self.section_ms + self.walk_ms,
            self.walk_ms,
            self.section_ms,
        )
    }
}

/// The affiliate-group layout of a game edition, or None for an edition this reader does not
/// carry. Both editions register the same one.
pub fn affiliate_layout(major: u16) -> Option<&'static AffiliateGroupLayout> {
    match major {
        26 => Some(&fm26::AFFILIATE_GROUPS),
        27 => Some(&fm27::AFFILIATE_GROUPS),
        _ => None,
    }
}

/// The affiliate-group layout of the save's game, or the error `fm` reports when it carries none.
pub fn affiliate_layout_for(info: &SaveInfo) -> Result<&'static AffiliateGroupLayout> {
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(affiliate_layout)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no affiliate-group layout for",
                info.game
            ))
        })
}

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("{FEEDER_SECTION}: {message}"))
}

/// The stored club indexes of every group, in stored order, after the walk that proves them.
fn walk_groups(feeder: &[u8], layout: &AffiliateGroupLayout) -> Result<Vec<Vec<u32>>> {
    let (lowest_size, highest_size) = layout.group_size_range;
    let length = feeder.len() as i64;
    if layout.groups_offset > length {
        return Err(layout_mismatch(format!(
            "the section holds {length} bytes, too few for its {}-byte header",
            layout.groups_offset
        )));
    }
    let stored_group_count = u32_at(feeder, layout.count_offset)
        .ok_or_else(|| layout_mismatch("the section is too short to hold its group count"))?;
    let mut cursor = layout.groups_offset;
    let mut groups: Vec<Vec<u32>> = Vec::with_capacity(stored_group_count.min(4096) as usize);
    while (groups.len() as u32) < stored_group_count {
        if cursor + 4 > length {
            return Err(layout_mismatch(format!(
                "the header claims {stored_group_count} groups and the section ends after {}",
                groups.len()
            )));
        }
        let member_count = i64::from(
            u32_at(feeder, cursor)
                .ok_or_else(|| layout_mismatch("a group's member count is not readable"))?,
        );
        cursor += 4;
        if !(lowest_size..=highest_size).contains(&member_count) {
            return Err(layout_mismatch(format!(
                "group {} claims {member_count} members, outside the {lowest_size} to \
                 {highest_size} a group may hold",
                groups.len()
            )));
        }
        if cursor + member_count * 4 > length {
            return Err(layout_mismatch(format!(
                "group {} claims {member_count} members and the section ends first",
                groups.len()
            )));
        }
        let mut members = Vec::with_capacity(member_count as usize);
        for at in 0..member_count {
            members.push(
                u32_at(feeder, cursor + at * 4)
                    .ok_or_else(|| layout_mismatch("a group member is not readable"))?,
            );
        }
        cursor += member_count * 4;
        groups.push(members);
    }
    if cursor != length {
        return Err(layout_mismatch(format!(
            "the {stored_group_count} groups end {} bytes before the section does",
            length - cursor
        )));
    }
    Ok(groups)
}

/// One group's row, resolving each stored club index through the club index.
fn build_groups(stored: &[Vec<u32>], clubs: &ClubIndex) -> (Vec<AffiliateGroup>, u32, u32) {
    let mut members = 0u32;
    let mut resolved = 0u32;
    let mut groups = Vec::with_capacity(stored.len());
    for (group_index, stored_members) in stored.iter().enumerate() {
        let mut club_uids = Vec::with_capacity(stored_members.len());
        let mut club_names = Vec::with_capacity(stored_members.len());
        for &stored_member in stored_members {
            let club_uid = clubs.club_uid_by_index(stored_member);
            let name = club_uid
                .and_then(|uid| clubs.club(uid))
                .map(|club| club.name.clone());
            club_uids.push(club_uid);
            club_names.push(name);
            members += 1;
            if club_uid.is_some() {
                resolved += 1;
            }
        }
        groups.push(AffiliateGroup {
            group_index: group_index as u32,
            club_uids,
            club_names,
        });
    }
    (groups, members, resolved)
}

/// Read the affiliate groups of one open save.
pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<AffiliateTable> {
    let layout = affiliate_layout_for(session.info)?;
    let started = Instant::now();
    let feeder = session.container.section(FEEDER_SECTION)?;
    let section_ms = started.elapsed().as_secs_f64() * 1000.0;
    let walk_started = Instant::now();
    let stored = walk_groups(&feeder, layout)?;
    let walk_ms = walk_started.elapsed().as_secs_f64() * 1000.0;
    let clubs = &session.clubs()?.index;
    let (groups, members, members_resolved) = build_groups(&stored, clubs);
    Ok(AffiliateTable {
        groups,
        members,
        members_resolved,
        section_ms,
        walk_ms,
    })
}

/// Read the affiliate groups of a save from its container, without a shared session.
pub fn read(container: &Container, info: &SaveInfo) -> Result<AffiliateTable> {
    read_from(&ReadSession::with_rules(container, info, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clubs::Club;

    fn layout() -> &'static AffiliateGroupLayout {
        &fm27::AFFILIATE_GROUPS
    }

    /// A section: the header with its group count, then each group's member count and members.
    fn section(groups: &[&[u32]]) -> Vec<u8> {
        let mut buf = vec![0u8; layout().groups_offset as usize];
        buf[layout().count_offset as usize..layout().count_offset as usize + 4]
            .copy_from_slice(&(groups.len() as u32).to_le_bytes());
        for members in groups {
            buf.extend_from_slice(&(members.len() as u32).to_le_bytes());
            for &member in *members {
                buf.extend_from_slice(&member.to_le_bytes());
            }
        }
        buf
    }

    fn club(uid: u32, name: &str) -> Club {
        Club {
            uid,
            name: name.to_string(),
            short_name: name.to_string(),
            nation_id: None,
            fa_nation_id: 0,
            city_id: None,
            teams: Vec::new(),
            parent_club_uid: None,
            parent_club_name: None,
            reputation: None,
            last_league_position: None,
            unique_id: None,
            gender: None,
        }
    }

    #[test]
    fn the_walk_reads_every_group_and_must_end_on_the_last_byte() {
        let feeder = section(&[&[1, 2], &[3]]);
        assert_eq!(
            walk_groups(&feeder, layout()).unwrap(),
            vec![vec![1, 2], vec![3]]
        );
        // One byte too many is a layout that does not fit, never a shorter table.
        let mut longer = feeder.clone();
        longer.push(0);
        assert!(walk_groups(&longer, layout()).is_err());
        // A member count outside the cap fails the whole walk.
        let mut wrong = section(&[&[1]]);
        wrong[layout().groups_offset as usize..layout().groups_offset as usize + 4]
            .copy_from_slice(&(layout().group_size_range.1 as u32 + 1).to_le_bytes());
        assert!(walk_groups(&wrong, layout()).is_err());
    }

    #[test]
    fn a_member_no_club_claims_reads_as_null_and_the_rest_resolve() {
        let clubs = ClubIndex::for_tests(vec![club(10, "Alpha"), club(20, "Beta")]);
        let stored = vec![vec![0, 1], vec![1]];
        let (groups, members, resolved) = build_groups(&stored, &clubs);
        assert_eq!((members, resolved), (3, 3));
        assert_eq!(groups[0].club_uids, [Some(10), Some(20)]);
        assert_eq!(
            groups[0].club_names,
            [Some("Alpha".to_string()), Some("Beta".to_string())]
        );
        assert_eq!(groups[1].club_uids, [Some(20)]);
        let unnamed = vec![vec![9]];
        let (groups, members, resolved) = build_groups(&unnamed, &clubs);
        assert_eq!((members, resolved), (1, 0));
        assert_eq!(groups[0].club_uids, [None]);
        assert_eq!(groups[0].club_names, [None]);
    }

    #[test]
    fn json_carries_the_stored_order_and_null_members() {
        let group = AffiliateGroup {
            group_index: 3,
            club_uids: vec![Some(292), None],
            club_names: vec![Some("Virton".to_string()), None],
        };
        assert_eq!(
            group.json_line(),
            r#"{"group_index":3,"club_uids":[292,null],"club_names":["Virton",null]}"#
        );
    }
}
