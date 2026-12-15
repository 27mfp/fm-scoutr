//! The `squad-planner` table: the numbered slots in the human manager's squad planner.
//!
//! Ported from `fmsave`'s `_save.py::_read_squad_planner`,
//! `readers/squad_planner.py` and `models/squad_planner.py`, quirks included.
//!
//! The planner is not a section of its own. It lives in the `humans` section, behind a **lead**
//! that the layout marks rather than a count: the reader looks for the lead marker twice over and
//! accepts only the hit whose neighbourhood is a planner's — a short date marker and a packed
//! date in front of it, two more dates (or the scouting placeholder) in front of those, then the
//! four zero bytes, the one byte and the four-byte tail that open the sets. None or two qualified
//! leads is an error rather than a guess.
//!
//! Behind the lead are **four groups of three sets of 27 slots**. A slot is a one-byte count and
//! that many four-byte selectors, and a selector is a player pindex plus one, so it is resolved
//! through the player index the same way a player record is. Only the first set of each of the
//! first three groups is exposed, which is what makes the rows three seasons deep: `season_offset`
//! 0 for the current season, 1 for the next and 2 for the season after. The three remaining sets
//! per group and the whole fourth group are walked only to keep the cursor right, because the
//! groups are counted rather than searched for: a count read one byte out loses the footer and
//! fails the whole read.
//!
//! The footer anchors the walk: the section's own scouting settings must sit just past the fourth
//! group, which is the only evidence that all twelve sets were read where the lead said they were.
//!
//! A slot's selectors keep their order and their length: an empty slot is an empty list, and a
//! selector no player record claims stays in place as a null rather than being dropped.
//!
//! The planner belongs to the **single human manager**, so a save that lists none reads as no
//! rows, and one that lists more than one is not read at all.
//!
//! # A build this reader carries no layout for
//!
//! The reference raises `UnsupportedGameError` when the save's build has no registered squad
//! planner layout, which is every FM26 save and every FM27 build but `27.0.0+2486695`. An import
//! must not stop for one table, so this reader reports **no rows** and says in its summary that
//! the layout is not registered for the build, rather than borrowing another build's layout or
//! raising.

use std::collections::HashMap;
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, find_bytes, starts_with, u16_at, u32_at};
use crate::container::{Container, Error, Result};
use crate::info::{Date, SaveInfo, decode_date};
use crate::json;
use crate::layouts::{HumansLayout, SquadPlannerLayout, StaffLayout, fm27};
use crate::scan::MISSING_REFERENCE;
use crate::tables::TableRead;

/// The section the planner lives in.
const HUMANS_SECTION: &str = "humans";
/// How many groups of sets the walk steps over.
const GROUPS: usize = 4;
/// How many of those groups hold a season the table exposes.
const EXPOSED_GROUPS: usize = 3;
/// Set headers each group carries, of which only the first is read.
const SETS_PER_GROUP: usize = 3;
/// Slots each set carries.
const SLOTS: usize = 27;
/// The bytes one selector occupies.
const SELECTOR_BYTES: i64 = 4;
/// The short date the scouting settings stand in with when they hold no date of their own.
const SCOUTING_DATE_PLACEHOLDER: &[u8] = b"\x01\x00\x6c\x07";
/// The person id a selector stores is the id plus this, as everywhere else in the format.
const SELECTOR_OFFSET: u32 = 1;

/// One numbered slot in the human manager's squad planner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadPlannerSlot {
    /// 0 for the current season, 1 for the next, 2 for the season after.
    pub season_offset: u32,
    /// The slot number, from 1 to 27, in stored order.
    pub slot: u32,
    /// Each selector's player uid, in depth order; None where no player record claims it.
    pub player_uids: Vec<Option<u32>>,
}

impl SquadPlannerSlot {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `SquadPlannerSlot`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(64 + self.player_uids.len() * 8);
        json::object(&mut out, |out| {
            out.number("season_offset", u64::from(self.season_offset));
            out.number("slot", u64::from(self.slot));
            out.array("player_uids", &self.player_uids, |out, uid| match uid {
                Some(uid) => out.push_str(&uid.to_string()),
                None => out.push_str("null"),
            });
        });
        out
    }
}

/// The squad planner of one save: three seasons of 27 slots.
pub struct SquadPlannerTable {
    pub slots: Vec<SquadPlannerSlot>,
    /// How many selectors the exposed sets hold.
    pub selectors: u64,
    /// How many of those a player record claimed.
    pub selectors_resolved: u64,
    pub section_ms: f64,
    pub walk_ms: f64,
}

impl SquadPlannerTable {
    pub fn json_lines(&self) -> Vec<String> {
        self.slots.iter().map(SquadPlannerSlot::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        format!(
            "{} squad-planner slots over {} seasons, {} selectors ({} resolved) in {:.1} ms: walk \
             {:.1} ms (humans section {:.1} ms)",
            self.slots.len(),
            EXPOSED_GROUPS,
            self.selectors,
            self.selectors_resolved,
            self.section_ms + self.walk_ms,
            self.walk_ms,
            self.section_ms,
        )
    }
}

/// The three layouts a squad planner read needs.
#[derive(Debug, Clone, Copy)]
pub struct PlannerLayouts {
    pub planner: &'static SquadPlannerLayout,
    pub humans: &'static HumansLayout,
    pub staff: &'static StaffLayout,
}

/// The layouts to read a squad planner with, or None when this reader carries none for the
/// save's build. The reference registers a planner layout for FM27's own build and for nothing
/// else, and raises where this returns None.
pub fn supported_layouts(info: &SaveInfo) -> Option<PlannerLayouts> {
    // This read was verified on a 27.2.1 club save. A 27.2.0 nation-only
    // save has no recognised planner footer; leave that build on the
    // explicit unsupported path, not an import-stopping partial walk.
    let measured = info.build == "27.2.1+2536568"
        && info.measured_272_read_game_db()
        && info.measured_272_read("humans", 24);
    if !(info.known_build || measured) || info.game != "FM27" {
        return None;
    }
    Some(PlannerLayouts {
        planner: &fm27::SQUAD_PLANNER,
        humans: &fm27::HUMANS,
        staff: &fm27::STAFF,
    })
}

/// What a build this reader carries no planner layout for reports: no rows, and why.
pub fn unsupported_read(info: &SaveInfo) -> TableRead {
    TableRead {
        rows: Vec::new(),
        summary: format!(
            "0 squad-planner slots: the squad planner layout is not registered for {} build {}, \
             so no row is read (the reference raises UnsupportedGameError here)",
            info.game, info.build,
        ),
    }
}

/// What a save with no human manager to hold a planner reports.
fn no_human_read() -> TableRead {
    TableRead {
        rows: Vec::new(),
        summary: "0 squad-planner slots: the save lists no human manager, so it holds no squad \
                  planner"
            .to_string(),
    }
}

fn layout_mismatch(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("section {HUMANS_SECTION:?}: {message}"))
}

/// A stored day of the year as a calendar date, as the reference's `decode_date` gives it.
fn date_at(humans: &[u8], at: i64) -> Option<Date> {
    usize::try_from(at)
        .ok()
        .and_then(|at| decode_date(humans, at as u64))
}

/// Whether the lead at `marker_at` is a planner's, from the bytes around it.
///
/// The lead marker alone is too common to trust: the neighbourhood is what says it is a planner.
/// The short date marker and a packed date sit in front of it, two more dates (or the scouting
/// placeholder) in front of those, and the set header's four zero bytes, one byte and four-byte
/// tail behind it.
fn qualified_lead(humans: &[u8], marker_at: i64, layout: &SquadPlannerLayout) -> bool {
    if !starts_with(humans, layout.lead_date_marker, marker_at - 14) {
        return false;
    }
    // The first scouting settings vary by career, and the block beside them uses the same short
    // marker, so the lead's own dates have to be there as well.
    if date_at(humans, marker_at - 12).is_none() {
        return false;
    }
    for at in [marker_at - 8, marker_at - 4] {
        if !starts_with(humans, SCOUTING_DATE_PLACEHOLDER, at) && date_at(humans, at).is_none() {
            return false;
        }
    }
    starts_with(humans, &[0u8; 4], marker_at + 16)
        && starts_with(humans, b"\x01", marker_at + 22)
        && starts_with(humans, layout.lead_tail, marker_at + 27)
}

/// Where the sets begin, which is 31 bytes past the one qualified lead.
fn planner_start(humans: &[u8], search_start: i64, layout: &SquadPlannerLayout) -> Result<i64> {
    let mut start: Option<i64> = None;
    let mut from = search_start + 14;
    while let Some(marker_at) = find_bytes(humans, layout.lead_marker, from, humans.len() as i64) {
        from = marker_at + 1;
        if !qualified_lead(humans, marker_at, layout) {
            continue;
        }
        if start.is_some() {
            return Err(layout_mismatch("the squad planner lead is ambiguous"));
        }
        start = Some(marker_at + 31);
    }
    start.ok_or_else(|| layout_mismatch("no squad planner lead was found"))
}

/// Every kept set's slots, in group order: three seasons of 27 slots, each a selector list.
///
/// A stored selector is a player pindex plus one, kept raw here so a save with no player record
/// to resolve it against reads the same slots with no uids.
#[derive(Debug)]
struct PlannerGroups {
    kept: Vec<Vec<Vec<u32>>>,
    /// How many selectors the kept sets hold.
    selectors: u64,
}

fn read_planner_groups(
    humans: &[u8],
    search_start: i64,
    layout: &SquadPlannerLayout,
    scouting_marker: &[u8],
) -> Result<PlannerGroups> {
    let mut offset = planner_start(humans, search_start, layout)?;
    let length = humans.len() as i64;
    let mut groups = PlannerGroups {
        kept: Vec::with_capacity(EXPOSED_GROUPS),
        selectors: 0,
    };
    for group in 0..GROUPS {
        for set_index in 0..SETS_PER_GROUP {
            let marker = if set_index == 0 {
                layout.group_marker
            } else {
                layout.set_marker
            };
            if !starts_with(humans, marker, offset) {
                return Err(layout_mismatch(
                    "a squad planner set header is missing, so the save layout differs from what \
                     this reader expects",
                ));
            }
            offset += marker.len() as i64;
            let keep = group < EXPOSED_GROUPS && set_index == 0;
            let mut slots: Vec<Vec<u32>> = Vec::with_capacity(SLOTS);
            for _ in 0..SLOTS {
                let Some(count) = byte_at(humans, offset) else {
                    return Err(Error::Corrupt(format!(
                        "section {HUMANS_SECTION:?}: squad planner slot count runs past the \
                         section"
                    )));
                };
                offset += 1;
                let count = i64::from(count);
                let end = offset + SELECTOR_BYTES * count;
                if end > length {
                    return Err(Error::Corrupt(format!(
                        "section {HUMANS_SECTION:?}: squad planner slot data runs past the section"
                    )));
                }
                if keep {
                    let mut selectors = Vec::with_capacity(count as usize);
                    for index in 0..count {
                        selectors.push(
                            u32_at(humans, offset + index * SELECTOR_BYTES).ok_or_else(|| {
                                layout_mismatch("a squad planner selector is not readable")
                            })?,
                        );
                    }
                    groups.selectors += count as u64;
                    slots.push(selectors);
                }
                offset = end;
            }
            if keep {
                groups.kept.push(slots);
            }
        }
    }
    // The following settings anchor the walk's end after the fourth group, which is the only
    // evidence that every set was read where the lead said they were.
    if !starts_with(humans, layout.footer_marker, offset + 26)
        || !starts_with(humans, scouting_marker, offset + 91)
    {
        return Err(layout_mismatch(
            "the squad planner footer is missing, so the save layout differs from what this \
             reader expects",
        ));
    }
    Ok(groups)
}

/// The first human manager's count and selector from the `humans` section.
///
/// None means the save lists no human manager. The selector is a person id plus one.
fn first_human(humans: &[u8], layout: &HumansLayout) -> Result<Option<(u16, u32)>> {
    let count = u16_at(humans, layout.human_count_offset).ok_or_else(|| {
        Error::Corrupt("section \"humans\": the section ends before the human count".into())
    })?;
    if count == 0 {
        return Ok(None);
    }
    let selector = u32_at(humans, layout.first_selector_offset).ok_or_else(|| {
        Error::Corrupt(
            "section \"humans\": the section ends before the first human's selector".into(),
        )
    })?;
    Ok(Some((count, selector)))
}

/// Whether exactly one human person header carries the selector's id.
///
/// The reference asks for a unique one here and fails the read otherwise, so the planner is never
/// attributed to a manager whose person record the section holds twice.
fn single_human_header(game_db: &[u8], selector: u32, layout: &StaffLayout) -> bool {
    let Some(person_id) = selector.checked_sub(SELECTOR_OFFSET) else {
        return false;
    };
    let needle = person_id.to_le_bytes();
    let mut found = 0;
    let mut from = 0;
    while let Some(at) = find_bytes(game_db, &needle, from, game_db.len() as i64) {
        from = at + 1;
        if header_kind(game_db, at, layout) == Some(layout.human_kind as u8) {
            found += 1;
            if found > 1 {
                return false;
            }
        }
    }
    found == 1
}

/// The object kind a sound person header at `header` carries, or None when it is not a header.
///
/// Both identity words must repeat and be neither zero nor the missing reference. The reference
/// reads a human header on those words alone — it passes no layout to the check there — so a
/// header whose two words differ is not the manager's.
fn header_kind(game_db: &[u8], header: i64, layout: &StaffLayout) -> Option<u8> {
    let uid = u32_at(game_db, header + layout.uid_offset)?;
    let uid_copy = u32_at(game_db, header + layout.uid_copy_offset)?;
    let kind = byte_at(game_db, header + layout.kind_offset)?;
    if uid == 0 || uid == MISSING_REFERENCE || uid_copy == 0 || uid_copy == MISSING_REFERENCE {
        return None;
    }
    (uid == uid_copy).then_some(kind)
}

/// Every slot, with each selector resolved to a player uid through the pindex map.
///
/// A player record is found by its pindex, and the map holds one uid per pindex, so a selector
/// that names no record stays null in its place.
fn build_slots(
    groups: &[Vec<Vec<u32>>],
    uids_by_pindex: Option<&HashMap<u32, u32>>,
) -> (Vec<SquadPlannerSlot>, u64) {
    let mut slots = Vec::with_capacity(groups.len() * SLOTS);
    let mut resolved = 0u64;
    for (season_offset, season) in groups.iter().enumerate() {
        for (index, selectors) in season.iter().enumerate() {
            let player_uids: Vec<Option<u32>> = selectors
                .iter()
                .map(|selector| {
                    let uid = uids_by_pindex.and_then(|map| {
                        selector
                            .checked_sub(SELECTOR_OFFSET)
                            .and_then(|pindex| map.get(&pindex).copied())
                    });
                    if uid.is_some() {
                        resolved += 1;
                    }
                    uid
                })
                .collect();
            slots.push(SquadPlannerSlot {
                season_offset: season_offset as u32,
                slot: index as u32 + 1,
                player_uids,
            });
        }
    }
    (slots, resolved)
}

/// Read the squad planner of one open save.
pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let info = session.info;
    let Some(layouts) = supported_layouts(info) else {
        return Ok(unsupported_read(info));
    };
    let started = Instant::now();
    let humans = session.container.section(HUMANS_SECTION)?;
    let section_ms = started.elapsed().as_secs_f64() * 1000.0;
    let Some((count, selector)) = first_human(&humans, layouts.humans)? else {
        return Ok(no_human_read());
    };
    if count != 1 {
        return Err(Error::Corrupt(format!(
            "section {HUMANS_SECTION:?}: the squad planner requires a single human manager and \
             this save lists {count}"
        )));
    }
    if selector == 0 || selector == MISSING_REFERENCE {
        return Err(layout_mismatch(
            "the squad planner owner has no person selector",
        ));
    }
    let started = Instant::now();
    let groups = read_planner_groups(
        &humans,
        layouts.humans.first_selector_offset + 4,
        layouts.planner,
        layouts.humans.scouting_budget_marker,
    )?;
    let walk_ms = started.elapsed().as_secs_f64() * 1000.0;
    let game_db = &session.game_db()?.bytes;
    if !single_human_header(game_db, selector, layouts.staff) {
        return Err(layout_mismatch(
            "the squad planner owner has no unique human person record",
        ));
    }
    // A planner whose every slot is empty needs no player records at all.
    let uids_by_pindex = if groups.selectors == 0 {
        None
    } else {
        let index = session.player_index()?;
        Some(
            index
                .records
                .pindexes
                .iter()
                .copied()
                .zip(index.records.uids.iter().copied())
                .collect::<HashMap<u32, u32>>(),
        )
    };
    let (slots, resolved) = build_slots(&groups.kept, uids_by_pindex.as_ref());
    let table = SquadPlannerTable {
        slots,
        selectors: groups.selectors,
        selectors_resolved: resolved,
        section_ms,
        walk_ms,
    };
    Ok(TableRead {
        rows: table.json_lines(),
        summary: table.summary(),
    })
}

/// Read the squad planner of a save from its container, without a shared session.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_from(&ReadSession::with_rules(container, info, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SELECTOR: u32 = 11;

    fn planners() -> PlannerLayouts {
        supported_layouts(&info(true, "27.0.0+2486695")).expect("the registered build")
    }

    fn date_words(day_of_year: u16, year: u16) -> [u8; 4] {
        let mut bytes = [0u8; 4];
        bytes[..2].copy_from_slice(&day_of_year.to_le_bytes());
        bytes[2..].copy_from_slice(&year.to_le_bytes());
        bytes
    }

    /// One set: its header, then 27 slots, each a count byte and that many selectors.
    fn write_set(buf: &mut Vec<u8>, marker: &[u8], slots: &[Vec<u32>]) {
        buf.extend_from_slice(marker);
        for slot in 0..SLOTS {
            let selectors = slots.get(slot).map(Vec::as_slice).unwrap_or(&[]);
            buf.push(selectors.len() as u8);
            for selector in selectors {
                buf.extend_from_slice(&selector.to_le_bytes());
            }
        }
    }

    /// The kept sets of three seasons, every slot empty but the ones `filled` names.
    fn kept(filled: &[(usize, usize, Vec<u32>)]) -> Vec<Vec<Vec<u32>>> {
        let mut groups = vec![vec![Vec::new(); SLOTS]; EXPOSED_GROUPS];
        for (group, slot, selectors) in filled {
            groups[*group][*slot] = selectors.clone();
        }
        groups
    }

    /// A synthetic `humans` section: the count and selector, the planner lead at 28, then four
    /// groups of three sets of 27 slots, then the footer the scouting settings anchor.
    ///
    /// Only the first set of each of the first three groups carries `kept`; every other set is
    /// empty, as the reader steps over it.
    fn humans_section(selector: u32, kept: &[Vec<Vec<u32>>]) -> Vec<u8> {
        let layouts = planners();
        let mut buf = vec![0u8; 14];
        buf[layouts.humans.human_count_offset as usize..][..2].copy_from_slice(&1u16.to_le_bytes());
        buf[layouts.humans.first_selector_offset as usize..][..4]
            .copy_from_slice(&selector.to_le_bytes());
        // The lead sits at 28, the earliest the search can reach: 14 bytes after the search
        // start, and the 14 bytes in front of it are the short marker and three dates.
        assert_eq!(buf.len(), 14);
        buf.extend_from_slice(layouts.planner.lead_date_marker);
        buf.extend_from_slice(&date_words(300, 2026));
        buf.extend_from_slice(&date_words(300, 2026));
        buf.extend_from_slice(&date_words(300, 2026));
        assert_eq!(buf.len(), 28);
        buf.extend_from_slice(layouts.planner.lead_marker);
        buf.extend_from_slice(&[0u8; 8]);
        buf.extend_from_slice(&[0u8; 4]);
        buf.extend_from_slice(&[0, 0]);
        buf.push(1);
        buf.extend_from_slice(&[0u8; 4]);
        buf.extend_from_slice(layouts.planner.lead_tail);
        assert_eq!(buf.len(), 28 + 31, "the sets begin 31 bytes past the lead");
        for group in 0..GROUPS {
            for set_index in 0..SETS_PER_GROUP {
                let marker = if set_index == 0 {
                    layouts.planner.group_marker
                } else {
                    layouts.planner.set_marker
                };
                let slots = if group < EXPOSED_GROUPS && set_index == 0 {
                    &kept[group]
                } else {
                    &no_slots()
                };
                write_set(&mut buf, marker, slots);
            }
        }
        buf.resize(buf.len() + 26, 0);
        buf.extend_from_slice(layouts.planner.footer_marker);
        buf.resize(buf.len() + 91 - 26 - layouts.planner.footer_marker.len(), 0);
        buf.extend_from_slice(layouts.humans.scouting_budget_marker);
        buf
    }

    fn no_slots() -> Vec<Vec<u32>> {
        vec![Vec::new(); SLOTS]
    }

    fn info(known_build: bool, build: &str) -> SaveInfo {
        SaveInfo {
            game: "FM27".to_string(),
            build: build.to_string(),
            build_number: 0,
            known_build,
            db_version: "27.0.0".to_string(),
            game_date: None,
            time_slot: 0,
            section_schemas: Vec::new(),
        }
    }

    fn read(humans: &[u8]) -> Result<PlannerGroups> {
        let layouts = planners();
        read_planner_groups(
            humans,
            layouts.humans.first_selector_offset + 4,
            layouts.planner,
            layouts.humans.scouting_budget_marker,
        )
    }

    #[test]
    fn the_walk_keeps_the_first_set_of_the_first_three_groups() {
        let humans = humans_section(
            SELECTOR,
            &kept(&[(0, 0, vec![3, 5]), (1, 3, vec![9]), (2, 26, vec![1])]),
        );
        let groups = read(&humans).expect("a planner");
        assert_eq!(groups.kept.len(), EXPOSED_GROUPS);
        assert_eq!(groups.kept[0][0], vec![3, 5]);
        assert_eq!(groups.kept[1][3], vec![9]);
        assert_eq!(groups.kept[2][26], vec![1]);
        // The selectors of the kept sets, and nothing from the sets stepped over.
        assert_eq!(groups.selectors, 4);
    }

    #[test]
    fn every_slot_is_a_row_even_where_it_is_empty() {
        let humans = humans_section(SELECTOR, &kept(&[(0, 0, vec![3, 5])]));
        let groups = read(&humans).expect("a planner");
        let uids: HashMap<u32, u32> = [(2, 900)].into_iter().collect();
        let (slots, resolved) = build_slots(&groups.kept, Some(&uids));
        assert_eq!(slots.len(), EXPOSED_GROUPS * SLOTS);
        assert_eq!((slots[0].season_offset, slots[0].slot), (0, 1));
        assert_eq!((slots[27].season_offset, slots[27].slot), (1, 1));
        assert_eq!((slots[54].season_offset, slots[54].slot), (2, 1));
        // The selector is the pindex plus one, so 3 names pindex 2, which resolves; 5 names
        // pindex 4, which no record claims and stays in place as a null.
        assert_eq!(slots[0].player_uids, vec![Some(900), None]);
        assert_eq!(resolved, 1);
        // With no player records at all every selector stays null, and the rows stay.
        let (slots, resolved) = build_slots(&groups.kept, None);
        assert_eq!(slots[0].player_uids, vec![None, None]);
        assert_eq!(resolved, 0);
        assert!(slots[1].player_uids.is_empty());
    }

    #[test]
    fn a_missing_lead_is_reported_and_two_qualified_leads_are_ambiguous() {
        let humans = humans_section(SELECTOR, &kept(&[]));
        // Wipe the lead's marker: nothing qualifies any more.
        let mut without = humans.clone();
        let lead = 28;
        without[lead..lead + 8].fill(0);
        let error = read(&without).unwrap_err().to_string();
        assert!(error.contains("no squad planner lead was found"), "{error}");
        // A second qualified lead, the whole lead block repeated, is two answers to one
        // question. The block is the 14 bytes in front of the marker and the 31 that follow it.
        let mut twice = humans.clone();
        let sets = 28 + 31;
        twice.splice(sets..sets, humans[14..sets].to_vec());
        let error = read(&twice).unwrap_err().to_string();
        assert!(error.contains("lead is ambiguous"), "{error}");
    }

    #[test]
    fn a_set_header_must_sit_where_the_walk_expects_it() {
        let mut humans = humans_section(SELECTOR, &kept(&[]));
        let first_set = 28 + 31;
        humans[first_set] = 0x7f;
        let error = read(&humans).unwrap_err().to_string();
        assert!(error.contains("set header is missing"), "{error}");
    }

    #[test]
    fn the_footer_anchors_the_end_of_the_walk() {
        // A slot count that claims selectors the section does not hold runs past it.
        let mut humans = humans_section(SELECTOR, &kept(&[]));
        let first_slot = 28 + 31 + 2;
        humans[first_slot] = 0xff;
        let error = read(&humans).unwrap_err().to_string();
        assert!(error.contains("slot data runs past the section"), "{error}");
        // A section cut short of its footer is a layout that does not fit, never a shorter read.
        let mut humans = humans_section(SELECTOR, &kept(&[]));
        humans.truncate(humans.len() - 1);
        let error = read(&humans).unwrap_err().to_string();
        assert!(error.contains("footer is missing"), "{error}");
    }

    #[test]
    fn a_save_with_no_human_manager_holds_no_planner() {
        let mut humans = humans_section(SELECTOR, &kept(&[]));
        humans[8..10].copy_from_slice(&0u16.to_le_bytes());
        let layouts = planners();
        assert_eq!(first_human(&humans, layouts.humans).unwrap(), None);
        // And a save whose section ends before the count is an error, not an empty table.
        assert!(first_human(&humans[..8], layouts.humans).is_err());
    }

    #[test]
    fn json_carries_the_models_three_keys_in_order() {
        let slot = SquadPlannerSlot {
            season_offset: 1,
            slot: 7,
            player_uids: vec![Some(900), None],
        };
        assert_eq!(
            slot.json_line(),
            r#"{"season_offset":1,"slot":7,"player_uids":[900,null]}"#
        );
        let empty = SquadPlannerSlot {
            season_offset: 2,
            slot: 27,
            player_uids: Vec::new(),
        };
        assert_eq!(
            empty.json_line(),
            r#"{"season_offset":2,"slot":27,"player_uids":[]}"#
        );
    }

    #[test]
    fn a_build_with_no_registered_layout_reports_no_rows_and_no_error() {
        // The live FM27 build is not registered, and neither is any FM26 save.
        let live = info(false, "27.0.0+2493426");
        assert!(supported_layouts(&live).is_none());
        let read = unsupported_read(&live);
        assert!(read.rows.is_empty());
        assert!(
            read.summary
                .contains("not registered for FM27 build 27.0.0+2493426"),
            "{}",
            read.summary
        );
        assert!(
            read.summary.contains("UnsupportedGameError"),
            "{}",
            read.summary
        );
        let mut fm26 = info(true, "26.3.2+2329565");
        fm26.game = "FM26".to_string();
        assert!(supported_layouts(&fm26).is_none());
        assert!(
            unsupported_read(&fm26)
                .summary
                .contains("not registered for FM26 build 26.3.2+2329565")
        );
        assert!(supported_layouts(&info(true, "27.0.0+2486695")).is_some());
    }

    /// One sound person header for person id 10 at `at`: the id, then both identity words
    /// repeating it, then the object kind.
    fn write_header(game_db: &mut [u8], at: usize, layout: &StaffLayout) {
        game_db[at..][..4].copy_from_slice(&10u32.to_le_bytes());
        game_db[at + layout.uid_offset as usize..][..4].copy_from_slice(&10u32.to_le_bytes());
        game_db[at + layout.uid_copy_offset as usize..][..4].copy_from_slice(&10u32.to_le_bytes());
        game_db[at + layout.kind_offset as usize] = layout.human_kind as u8;
    }

    #[test]
    fn the_human_header_must_be_unique() {
        let layouts = planners();
        let layout = layouts.staff;
        let mut game_db = vec![0u8; 512];
        write_header(&mut game_db, 100, layout);
        assert!(single_human_header(&game_db, SELECTOR, layout));
        assert_eq!(
            header_kind(&game_db, 100, layout),
            Some(layout.human_kind as u8)
        );
        // A second one makes the manager's own record ambiguous, which fails the read.
        write_header(&mut game_db, 300, layout);
        assert!(!single_human_header(&game_db, SELECTOR, layout));
        // A header whose identity words differ is not one at all.
        game_db[300 + layout.uid_copy_offset as usize] = 11;
        assert!(single_human_header(&game_db, SELECTOR, layout));
        assert_eq!(header_kind(&game_db, 300, layout), None);
        // A header holding the missing reference names nobody.
        game_db[100 + layout.uid_offset as usize..][..4]
            .copy_from_slice(&MISSING_REFERENCE.to_le_bytes());
        assert!(!single_human_header(&game_db, SELECTOR, layout));
    }
}
