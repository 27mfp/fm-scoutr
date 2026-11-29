//! Find complete counted match lists inside their owning player windows.

use std::collections::{HashMap, HashSet};

use crate::bytes::{byte_at, slice, u16_at, u32_at};
use crate::container::{Error, Result};
use crate::info::{Date, decode_date};
use crate::layouts::MatchRecordLayout;
use crate::scan::{MISSING_REFERENCE, for_each_match};

use super::cache::{self, Declaration};

pub(super) struct Match {
    pub date: Date,
    pub opponent: u32,
    pub competition: u32,
    pub tag: u8,
    pub stats: Option<Performance>,
}

pub(super) struct Performance {
    pub position: u16,
    pub role: u8,
    pub goals: u8,
    pub assists: u8,
    pub left_at: u8,
    pub minutes: u8,
    pub rating: u8,
    pub passes_attempted: u8,
    pub passes_completed: u8,
}

struct Search<'a> {
    bytes: &'a [u8],
    layout: &'a MatchRecordLayout,
    years: std::ops::RangeInclusive<i64>,
}

pub(super) fn locate(
    bytes: &[u8],
    offsets: &[u64],
    clock: Date,
    layout: &MatchRecordLayout,
) -> Result<HashMap<usize, Vec<Match>>> {
    let year = i64::from(clock.year);
    let search = Search {
        bytes,
        layout,
        years: (year - layout.years_before_clock)..=(year + layout.years_after_clock),
    };
    let mut by_position = HashMap::<usize, Vec<Match>>::new();
    let mut decoded_parents = HashSet::new();
    if let Some(&first) = offsets.first().filter(|_| layout.nonempty_supported) {
        let mut from = (first as i64 - layout.owner_back_offset).max(0);
        let mut last_owner = None;
        let mut suffixes = HashMap::new();
        for_each_match(
            bytes,
            layout.parent_marker,
            from as usize,
            bytes.len(),
            &mut |hit| {
                let at = hit as i64;
                if at < from {
                    return true;
                }
                let Some(parent) = search.parent(at, offsets) else {
                    return true;
                };
                if last_owner != Some(parent.owner) {
                    suffixes.clear();
                    last_owner = Some(parent.owner);
                }
                if let Some(matches) = search.walk_parent(&parent, &mut suffixes, &mut from) {
                    decoded_parents.insert(at);
                    if !matches.is_empty() {
                        by_position.entry(parent.owner).or_default().extend(matches);
                    }
                }
                true
            },
        );
    }

    if layout.declared_histories_required || !layout.nonempty_supported {
        let declared = search.declared_nonempty(offsets)?;
        if offsets.is_empty() {
            return Err(unknown_history());
        }
        if declared != decoded_parents {
            let missing = declared.difference(&decoded_parents).min();
            let unowned = decoded_parents.difference(&declared).min();
            return Err(Error::Corrupt(format!(
                "player match statistics: decoded {} parents and found {} declarations (first unmatched declaration: {missing:?}, first unmatched parent: {unowned:?})",
                decoded_parents.len(),
                declared.len(),
            )));
        }
    }
    Ok(by_position)
}

struct Parent {
    owner: usize,
    first_child: i64,
    count: u8,
    end: i64,
}

impl Search<'_> {
    fn end_of(&self, offsets: &[u64], owner: usize) -> i64 {
        offsets
            .get(owner + 1)
            .map_or(self.bytes.len() as i64, |&offset| {
                offset as i64 - self.layout.owner_back_offset
            })
    }

    fn parent(&self, at: i64, offsets: &[u64]) -> Option<Parent> {
        let layout = self.layout;
        let count = byte_at(self.bytes, at + layout.parent_count_offset)?;
        let child = at + layout.parent_header_bytes;
        let first = child + layout.list_header_bytes;
        if count == 0
            || !self.child_marker(child)
            || byte_at(self.bytes, first) != Some(layout.lead_byte_value as u8)
        {
            return None;
        }
        let owner = offsets
            .partition_point(|&offset| offset as i64 <= first + layout.owner_back_offset)
            .checked_sub(1)?;
        let start = (offsets[owner] as i64 - layout.owner_back_offset).max(0);
        let end = self.end_of(offsets, owner);
        if at < start || first + layout.header_bytes > end {
            return None;
        }
        decode_date(self.bytes, (first + layout.date_offset) as u64)?;
        let opponent = u32_at(self.bytes, first + layout.opponent_team_id_offset)?;
        let competition = u32_at(self.bytes, first + layout.competition_id_offset)?;
        let (lowest_team, highest_team) = layout.team_id_range;
        if !(lowest_team..=highest_team).contains(&i64::from(opponent))
            || (competition != MISSING_REFERENCE
                && i64::from(competition) > layout.competition_id_range.1)
        {
            return None;
        }
        Some(Parent {
            owner,
            first_child: child,
            count,
            end,
        })
    }

    fn walk_parent(
        &self,
        parent: &Parent,
        suffixes: &mut HashMap<i64, u32>,
        search_from: &mut i64,
    ) -> Option<Vec<Match>> {
        let mut child = parent.first_child;
        let mut all = Vec::new();
        for _ in 0..parent.count {
            let count = self.child_count(child, parent.end)?;
            let (end, matches) = self.walk_child(child, parent.end, count, suffixes)?;
            // Keep a completely framed child out of the next search even if a sibling fails.
            *search_from = end;
            child = end;
            all.extend(matches);
        }
        if let Some(extra) = self.child_count(child, parent.end)
            && let Some((end, _)) = self.walk_child(child, parent.end, extra, suffixes)
        {
            *search_from = end;
            return None;
        }
        *search_from = child;
        Some(all)
    }

    fn child_marker(&self, at: i64) -> bool {
        slice(self.bytes, at, at + 2)
            .is_some_and(|marker| self.layout.list_markers.contains(&marker))
    }

    fn child_count(&self, at: i64, end: i64) -> Option<u32> {
        if at + self.layout.list_header_bytes > end || !self.child_marker(at) {
            return None;
        }
        u32_at(self.bytes, at + self.layout.list_count_offset).filter(|&count| count > 0)
    }

    fn walk_child(
        &self,
        child: i64,
        end: i64,
        count: u32,
        suffixes: &mut HashMap<i64, u32>,
    ) -> Option<(i64, Vec<Match>)> {
        let mut at = child + self.layout.list_header_bytes;
        if i64::from(count) > (end - at) / self.layout.header_bytes {
            return None;
        }
        let mut kept = Vec::new();
        let mut visited = Vec::new();
        let mut available = 0;
        for index in 0..count {
            if let Some(&remaining) = suffixes.get(&at)
                && count - index > remaining
            {
                available = remaining;
                break;
            }
            let Some((record, next)) = self.read_record(at, end) else {
                suffixes.insert(at, 0);
                break;
            };
            visited.push(at);
            at = next;
            if self.in_scope(&record) {
                kept.push(record);
            }
        }
        if visited.len() == count as usize {
            return Some((at, kept));
        }
        for record_at in visited.into_iter().rev() {
            available += 1;
            suffixes.insert(record_at, available);
        }
        None
    }

    fn read_record(&self, at: i64, end: i64) -> Option<(Match, i64)> {
        let layout = self.layout;
        let byte = |offset| byte_at(self.bytes, at + offset);
        if at + layout.header_bytes > end
            || byte(layout.lead_byte_offset) != Some(layout.lead_byte_value as u8)
        {
            return None;
        }
        let date = decode_date(self.bytes, (at + layout.date_offset) as u64)?;
        let (size, stats) = match byte(layout.body_flag_offset)? {
            0 => (layout.header_bytes, None),
            1 if at + layout.record_bytes <= end => (
                layout.record_bytes,
                Some(Performance {
                    position: u16_at(self.bytes, at + layout.position_mask_offset)?,
                    role: byte(layout.role_code_offset)?,
                    goals: byte(layout.goals_offset)?,
                    assists: byte(layout.assists_offset)?,
                    left_at: byte(layout.left_at_offset)?,
                    minutes: byte(layout.minutes_offset)?,
                    rating: byte(layout.rating_offset)?,
                    passes_attempted: byte(layout.passes_attempted_offset)?,
                    passes_completed: byte(layout.passes_completed_offset)?,
                }),
            ),
            _ => return None,
        };
        Some((
            Match {
                date,
                opponent: u32_at(self.bytes, at + layout.opponent_team_id_offset)?,
                competition: u32_at(self.bytes, at + layout.competition_id_offset)?,
                tag: byte(layout.tag_offset)?,
                stats,
            },
            at + size,
        ))
    }

    fn in_scope(&self, record: &Match) -> bool {
        let (team_low, team_high) = self.layout.team_id_range;
        let (competition_low, competition_high) = self.layout.competition_id_range;
        self.years.contains(&i64::from(record.date.year))
            && (team_low..=team_high).contains(&i64::from(record.opponent))
            && (competition_low..=competition_high).contains(&i64::from(record.competition))
    }

    fn declared_nonempty(&self, offsets: &[u64]) -> Result<HashSet<i64>> {
        let layout = self
            .layout
            .cache_layout
            .as_ref()
            .ok_or_else(unknown_history)?;
        let mut declared = HashSet::new();
        for (owner, &offset) in offsets.iter().enumerate() {
            let end = self.end_of(offsets, owner);
            match cache::locate(self.bytes, offset as i64, end, layout) {
                Some(Declaration::Absent) => {}
                Some(Declaration::Nonempty(offset)) => {
                    declared.insert(offset);
                }
                Some(Declaration::Empty(at)) => {
                    let child = at + self.layout.parent_header_bytes;
                    if self.child_count(child, end).is_some_and(|count| {
                        self.walk_child(child, end, count, &mut HashMap::new())
                            .is_some()
                    }) {
                        return Err(unknown_history());
                    }
                }
                None => {
                    return Err(Error::Corrupt(format!(
                        "player match statistics: history declaration is unreadable at player record {offset}"
                    )));
                }
            }
        }
        Ok(declared)
    }
}

fn unknown_history() -> Error {
    Error::Corrupt("player match statistics: every player's history declaration must be readable and every populated history must decode completely".into())
}
