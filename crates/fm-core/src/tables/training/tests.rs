//! Fixtures for the training walk: sections built byte by byte from the layout's own offsets.

use super::*;
use crate::clubs::{Club, Team};

fn layout() -> &'static TrainingLayout {
    &fm27::TRAINING
}

fn fm26_layout() -> &'static TrainingLayout {
    &fm26::TRAINING
}

/// The four bytes a stored date takes: the day of the year, with no time slot, then the year.
fn stored_date(date: Date) -> [u8; 4] {
    let mut day_of_year = u16::from(date.day);
    for month in 1..date.month {
        day_of_year += super::super::finances::days_in_month(date.year, month);
    }
    let mut out = [0u8; 4];
    out[..2].copy_from_slice(&day_of_year.to_le_bytes());
    out[2..].copy_from_slice(&date.year.to_le_bytes());
    out
}

fn date(year: u16, month: u8, day: u8) -> Date {
    Date { year, month, day }
}

/// One weekly record, with a week's seven days of session codes.
fn week(
    layout: &TrainingLayout,
    start: Option<Date>,
    name: &str,
    codes: &[[u16; 3]; 7],
) -> Vec<u8> {
    let mut buf = vec![0u8; (layout.week_name_offset + WORD_BYTES) as usize];
    buf[0] = layout.week_lead_byte as u8;
    buf[layout.week_marker_offset as usize] = layout.week_marker_value as u8;
    if let Some(start) = start {
        let at = layout.week_date_offset as usize;
        buf[at..at + 4].copy_from_slice(&stored_date(start));
    }
    for (day_index, day_codes) in codes.iter().enumerate() {
        let offset =
            (layout.day_blocks_offset + day_index as i64 * layout.day_block_bytes) as usize;
        buf[offset] = layout.day_block_lead_byte as u8;
        for (at, code) in day_codes.iter().enumerate() {
            let sessions = offset + layout.day_sessions_offset as usize + at * 2;
            buf[sessions..sessions + 2].copy_from_slice(&code.to_le_bytes());
        }
    }
    let name_offset = layout.week_name_offset as usize;
    buf[name_offset..name_offset + 4].copy_from_slice(&(name.len() as u32).to_le_bytes());
    buf.extend_from_slice(name.as_bytes());
    buf.extend(std::iter::repeat_n(
        0u8,
        week_trailer_bytes(layout) as usize,
    ));
    buf
}

/// One mentoring group: its lead byte, number, optional label marker, label and members.
fn group(layout: &TrainingLayout, number: u32, label: &str, members: &[u32]) -> Vec<u8> {
    let mut buf = vec![layout.group_lead_byte as u8];
    buf.extend_from_slice(&number.to_le_bytes());
    if let Some(marker) = layout.group_label_marker {
        buf.push(marker as u8);
    }
    buf.extend_from_slice(&(label.len() as u32).to_le_bytes());
    buf.extend_from_slice(label.as_bytes());
    buf.extend_from_slice(&(members.len() as u32).to_le_bytes());
    for member in members {
        buf.extend_from_slice(&member.to_le_bytes());
    }
    buf
}

/// One team block: its team id, lead byte, entries, weeks, tail, groups and terminator.
fn block(
    layout: &TrainingLayout,
    team_id: u32,
    entry_count: u32,
    weeks: &[Vec<u8>],
    groups: &[Vec<u8>],
) -> Vec<u8> {
    let mut buf = team_id.to_le_bytes().to_vec();
    buf.push(layout.block_lead_byte as u8);
    buf.extend_from_slice(&entry_count.to_le_bytes());
    for _ in 0..entry_count {
        let mut entry = vec![0u8; layout.block_entry_bytes as usize];
        entry[0] = layout.block_entry_lead_byte as u8;
        buf.extend(entry);
    }
    buf.extend_from_slice(&(weeks.len() as u32).to_le_bytes());
    for week in weeks {
        buf.extend_from_slice(week);
    }
    buf.extend(std::iter::repeat_n(0u8, layout.block_tail_bytes as usize));
    buf.extend_from_slice(&(groups.len() as u32).to_le_bytes());
    for group in groups {
        buf.extend_from_slice(group);
    }
    // The trailer, where the layout has one, is the next group number the game would issue:
    // one past the highest stored, or 0 when the block holds none.
    if layout.block_trailer_bytes == WORD_BYTES {
        let next = groups
            .iter()
            .map(|group| u32::from_le_bytes(group[1..5].try_into().unwrap()) + 1)
            .max()
            .unwrap_or(0);
        buf.extend_from_slice(&next.to_le_bytes());
    } else {
        buf.extend(std::iter::repeat_n(
            0u8,
            layout.block_trailer_bytes as usize,
        ));
    }
    buf.push(layout.block_terminator as u8);
    buf
}

/// A whole section: the header list, the blocks, then whatever the caller puts after them.
fn section(layout: &TrainingLayout, blocks: &[Vec<u8>], tail: &[u8]) -> Vec<u8> {
    let mut buf = vec![0u8; layout.header_list_offset as usize];
    let count_at = layout.header_count_offset as usize;
    buf[count_at..count_at + 4].copy_from_slice(&0u32.to_le_bytes());
    buf.extend(std::iter::repeat_n(0u8, layout.header_gap_bytes as usize));
    for block in blocks {
        buf.extend_from_slice(block);
    }
    buf.extend_from_slice(tail);
    buf
}

/// One entry of the schedule library, at the layout's own offsets.
fn library_entry(layout: &TrainingLayout, folder: &str, schedule_id: u32, name: &str) -> Vec<u8> {
    let mut buf = vec![0u8; layout.library_folder_offset as usize];
    buf[0] = layout.library_entry_lead_byte as u8;
    let word_at = layout.library_entry_word_offset as usize;
    buf[word_at..word_at + 4]
        .copy_from_slice(&(layout.library_entry_word_value as u32).to_le_bytes());
    buf[layout.library_entry_marker_offset as usize] = layout.library_entry_marker_value as u8;
    for day_index in 0..layout.day_block_count {
        let at = layout.library_day_blocks_offset + day_index * layout.day_block_bytes;
        buf[at as usize] = layout.day_block_lead_byte as u8;
    }
    buf.extend_from_slice(&(folder.len() as u32).to_le_bytes());
    buf.extend_from_slice(folder.as_bytes());
    buf.extend_from_slice(&schedule_id.to_le_bytes());
    buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
    buf.extend_from_slice(name.as_bytes());
    buf
}

/// A group of the library: the layout's prefix, the entry count, then the entries.
fn library_group_of(layout: &TrainingLayout, entries: &[Vec<u8>]) -> Vec<u8> {
    let mut buf = layout.library_group_prefix.to_vec();
    buf.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for entry in entries {
        buf.extend_from_slice(entry);
    }
    buf
}

fn codes_all(code: u16) -> [[u16; 3]; 7] {
    [[code; 3]; 7]
}

fn teams(ids: &[u32]) -> HashSet<u32> {
    ids.iter().copied().collect()
}

#[test]
fn the_walk_reads_every_block_of_the_club_and_stops_on_other_bytes() {
    let section = section(
        layout(),
        &[
            block(layout(), 7, 1, &[], &[]),
            block(layout(), 8, 2, &[], &[]),
        ],
        &[0xff, 0xff, 0xff, 0xff],
    );
    let (blocks, counts) = walk_blocks(&section, &teams(&[7, 8, 9]), layout()).unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].team_id, 7);
    assert_eq!(blocks[1].team_id, 8);
    assert_eq!(counts.blocks, 2);
    // The walk stops on the last block's terminator, which is the byte before the other data.
    assert_eq!(counts.blocks_end, section.len() as i64 - 5);

    // A team the club does not field never starts a block, so the walk reads none of it.
    let (blocks, _) = walk_blocks(&section, &teams(&[99]), layout()).unwrap();
    assert!(blocks.is_empty());
    // And a team already read does not start a second block.
    let (blocks, _) = walk_blocks(&section, &teams(&[7]), layout()).unwrap();
    assert_eq!(blocks.len(), 1);
}

#[test]
fn a_block_without_its_terminator_ends_the_walk_without_raising() {
    let mut one = block(layout(), 7, 0, &[], &[]);
    one.pop();
    let section = section(layout(), &[one], &[]);
    let (blocks, _) = walk_blocks(&section, &teams(&[7]), layout()).unwrap();
    assert_eq!(blocks.len(), 1);
}

#[test]
fn a_week_reads_its_own_date_its_days_and_its_session_codes() {
    let codes = [
        [302, 0, 4],
        [303, 1, 5],
        [304, 2, 6],
        [200, 3, 7],
        [201, 202, 203],
        [300, 500, 300],
        [301, 300, 300],
    ];
    let week = week(
        layout(),
        Some(date(2027, 7, 26)),
        "Pre-Season - Mid",
        &codes,
    );
    let section = section(layout(), &[block(layout(), 1206, 0, &[week], &[])], &[]);
    let (blocks, counts) = walk_blocks(&section, &teams(&[1206]), layout()).unwrap();
    let week = &blocks[0].weeks[0];
    assert_eq!(week.week_start, Some(date(2027, 7, 26)));
    assert_eq!(week.schedule_name, "Pre-Season - Mid");
    assert_eq!(week.days.len(), 7);
    assert_eq!(week.days[6].day, Some(date(2027, 8, 1)));
    let labels: Vec<&str> = week.days[0].sessions.iter().map(|one| one.label).collect();
    assert_eq!(labels, ["light_conditioning", "passing_style", "unknown"]);
    let raw: Vec<u16> = week.days[0].sessions.iter().map(|one| one.code).collect();
    assert_eq!(raw, [302, 0, 4]);
    // A code the game has not been seen naming keeps its number and reads unknown.
    assert_eq!(week.days[3].sessions[1].label, "unknown");
    assert_eq!(week.days[3].sessions[1].code, 3);
    assert_eq!(counts.weeks, 1);
    assert_eq!(counts.undated_weeks, 0);
}

#[test]
fn a_week_whose_date_does_not_decode_keeps_its_days_undated() {
    let week = week(layout(), None, "S", &codes_all(300));
    let section = section(layout(), &[block(layout(), 7, 0, &[week], &[])], &[]);
    let (blocks, counts) = walk_blocks(&section, &teams(&[7]), layout()).unwrap();
    assert_eq!(blocks[0].weeks[0].week_start, None);
    assert!(blocks[0].weeks[0].days.iter().all(|day| day.day.is_none()));
    assert_eq!(counts.undated_weeks, 1);
}

#[test]
fn consecutive_weeks_a_week_apart_are_counted_as_stepping_seven_days() {
    let first = week(layout(), Some(date(2027, 7, 26)), "A", &codes_all(300));
    let second = week(layout(), Some(date(2027, 8, 2)), "B", &codes_all(301));
    let section = section(
        layout(),
        &[block(layout(), 7, 0, &[first, second], &[])],
        &[],
    );
    let (_, counts) = walk_blocks(&section, &teams(&[7]), layout()).unwrap();
    assert_eq!((counts.week_steps, counts.seven_day_steps), (1, 1));
}

#[test]
fn a_weekly_record_that_loses_its_lead_byte_is_a_layout_that_moved() {
    let mut broken = week(layout(), Some(date(2027, 7, 26)), "A", &codes_all(300));
    broken[0] = 0;
    let section = section(layout(), &[block(layout(), 7, 0, &[broken], &[])], &[]);
    assert!(walk_blocks(&section, &teams(&[7]), layout()).is_err());
}

#[test]
fn the_two_editions_label_sessions_differently() {
    // FM27 names the codes its Training screen showed; FM26's codes are not those codes, so
    // every one of them reads unknown with its number kept.
    assert_eq!(session_label(500, true), "match");
    assert_eq!(session_label(500, false), "unknown");
    assert_eq!(session_label(103, true), "unknown");

    let week = week(fm26_layout(), Some(date(2026, 7, 26)), "S", &codes_all(500));
    let section = section(
        fm26_layout(),
        &[block(fm26_layout(), 7, 0, &[week], &[])],
        &[],
    );
    let (blocks, _) = walk_blocks(&section, &teams(&[7]), fm26_layout()).unwrap();
    let sessions = &blocks[0].weeks[0].days[0].sessions;
    assert!(sessions.iter().all(|one| one.label == "unknown"));
    assert_eq!(sessions[0].code, 500);
}

#[test]
fn a_mentoring_group_carries_its_label_and_its_members() {
    // FM27 stores no label marker; FM26 does.
    let stored = group(layout(), 1, "Mentoring 1", &[3, 4]);
    let bytes = section(layout(), &[block(layout(), 7, 0, &[], &[stored])], &[]);
    let (blocks, _) = walk_blocks(&bytes, &teams(&[7]), layout()).unwrap();
    assert_eq!(blocks[0].groups.len(), 1);
    assert_eq!(blocks[0].groups[0].0, 1);
    assert_eq!(blocks[0].groups[0].1, "Mentoring 1");
    assert_eq!(blocks[0].groups[0].2, [3, 4]);

    let stored = group(fm26_layout(), 2, "L", &[9]);
    let bytes = section(
        fm26_layout(),
        &[block(fm26_layout(), 7, 0, &[], &[stored])],
        &[],
    );
    let (blocks, _) = walk_blocks(&bytes, &teams(&[7]), fm26_layout()).unwrap();
    assert_eq!(blocks[0].groups[0].0, 2);
    assert_eq!(blocks[0].groups[0].2, [9]);
}

#[test]
fn a_group_claiming_more_members_than_its_cap_is_an_error() {
    let mut stored = group(layout(), 1, "L", &[]);
    let count_at = (1 + WORD_BYTES + WORD_BYTES + 1) as usize;
    stored[count_at..count_at + 4]
        .copy_from_slice(&(layout().most_members_per_group as u32 + 1).to_le_bytes());
    let bytes = section(layout(), &[block(layout(), 7, 0, &[], &[stored])], &[]);
    assert!(walk_blocks(&bytes, &teams(&[7]), layout()).is_err());
}

/// A block whose trailer word, the four bytes before the terminator, holds `next`.
fn with_next_group_number(mut stored: Vec<u8>, next: u32) -> Vec<u8> {
    let trailer_at = stored.len() - 1 - WORD_BYTES as usize;
    stored[trailer_at..trailer_at + 4].copy_from_slice(&next.to_le_bytes());
    stored
}

#[test]
fn a_block_whose_team_never_had_a_group_stores_a_zero_next_group_number() {
    let bytes = section(layout(), &[block(layout(), 7, 0, &[], &[])], &[]);
    let (blocks, _) = walk_blocks(&bytes, &teams(&[7]), layout()).unwrap();
    assert_eq!(blocks[0].next_group_number, Some(0));
}

#[test]
fn the_trailer_is_the_next_mentoring_group_number_and_the_walk_reads_past_it() {
    // The Arsenal save of 2026-07-31: group 1 with three members, the word 2 after it, and the
    // reserves' block behind it still read.
    let stored = group(layout(), 1, "", &[4820, 7616, 16561]);
    let first = with_next_group_number(block(layout(), 456, 0, &[], &[stored]), 2);
    let second = block(layout(), 23283, 0, &[], &[]);
    let bytes = section(layout(), &[first, second], &[]);
    let (blocks, counts) = walk_blocks(&bytes, &teams(&[456, 23283]), layout()).unwrap();
    assert_eq!(counts.blocks, 2);
    assert_eq!(blocks[0].next_group_number, Some(2));
    assert_eq!(blocks[0].groups[0].0, 1);
    assert_eq!(blocks[0].groups[0].2, [4820, 7616, 16561]);
    assert_eq!(blocks[1].team_id, 23283);
    assert_eq!(blocks[1].next_group_number, Some(0));
}

#[test]
fn a_dissolved_group_leaves_its_number_issued() {
    // scoutr-dogfood-small: group 1 was created and dissolved, so no group is left and the
    // next number is still 2.
    let stored = with_next_group_number(block(layout(), 7, 0, &[], &[]), 2);
    let bytes = section(layout(), &[stored], &[]);
    let (blocks, _) = walk_blocks(&bytes, &teams(&[7]), layout()).unwrap();
    assert!(blocks[0].groups.is_empty());
    assert_eq!(blocks[0].next_group_number, Some(2));

    // scoutr-dogfood-small-end-2030: groups 1 and 2, next 3.
    let groups = [
        group(layout(), 1, "", &[1, 2]),
        group(layout(), 2, "", &[3, 4]),
    ];
    let stored = with_next_group_number(block(layout(), 7, 0, &[], &groups), 3);
    let bytes = section(layout(), &[stored], &[]);
    let (blocks, _) = walk_blocks(&bytes, &teams(&[7]), layout()).unwrap();
    assert_eq!(blocks[0].groups.len(), 2);
    assert_eq!(blocks[0].next_group_number, Some(3));
}

#[test]
fn a_group_numbered_at_or_past_the_next_group_number_is_an_error() {
    let stored = group(layout(), 2, "", &[1]);
    let stored = with_next_group_number(block(layout(), 7, 0, &[], &[stored]), 2);
    let bytes = section(layout(), &[stored], &[]);
    let error = match walk_blocks(&bytes, &teams(&[7]), layout()) {
        Err(error) => error,
        Ok(_) => panic!("a group the counter has not issued is not a block this layout knows"),
    };
    assert!(
        error
            .to_string()
            .contains("not below the block's next group number 2")
    );

    // A zero counter says no group was ever made, so a stored group contradicts it.
    let stored = group(layout(), 1, "", &[1]);
    let stored = with_next_group_number(block(layout(), 7, 0, &[], &[stored]), 0);
    let bytes = section(layout(), &[stored], &[]);
    assert!(walk_blocks(&bytes, &teams(&[7]), layout()).is_err());
}

#[test]
fn fm26_stores_no_next_group_number() {
    let stored = group(fm26_layout(), 1, "L", &[9]);
    let bytes = section(
        fm26_layout(),
        &[block(fm26_layout(), 7, 0, &[], &[stored])],
        &[],
    );
    let (blocks, _) = walk_blocks(&bytes, &teams(&[7]), fm26_layout()).unwrap();
    assert_eq!(blocks[0].next_group_number, None);
}

#[test]
fn a_section_too_short_for_its_blocks_is_an_error_rather_than_a_shorter_table() {
    let mut short = section(layout(), &[], &[]);
    let count_at = layout().header_count_offset as usize;
    // A header list of two million entries is far past the section's own end.
    short[count_at..count_at + 4].copy_from_slice(&2_000_000u32.to_le_bytes());
    assert!(walk_blocks(&short, &teams(&[7]), layout()).is_err());
}

#[test]
fn the_schedule_library_is_found_by_shape_after_the_last_block() {
    let fm26 = fm26_layout();
    let week = week(fm26, Some(date(2026, 7, 26)), "S", &codes_all(300));
    let one = library_entry(fm26, "Mine", 41, "High Press");
    let two = library_entry(fm26, "Mine", 42, "Low Block");
    let library = [
        b"some unrelated bytes".to_vec(),
        library_group_of(fm26, &[one, two]),
        b"more bytes".to_vec(),
    ]
    .concat();
    let bytes = section(fm26, &[block(fm26, 7, 0, &[week.clone()], &[])], &library);
    let (_, counts) = walk_blocks(&bytes, &teams(&[7]), fm26).unwrap();
    let schedules = locate_schedule_library(&bytes, counts.blocks_end, fm26);
    assert_eq!(schedules.len(), 2);
    assert_eq!(schedules[0].folder, "Mine");
    assert_eq!(schedules[0].name, "High Press");
    assert_eq!(schedules[0].schedule_id, 41);
    assert_eq!(schedules[1].schedule_id, 42);

    // Nothing after the blocks has that shape, so the library is simply absent.
    let bytes = section(fm26, &[block(fm26, 7, 0, &[week], &[])], &[0u8; 64]);
    let (_, counts) = walk_blocks(&bytes, &teams(&[7]), fm26).unwrap();
    assert!(locate_schedule_library(&bytes, counts.blocks_end, fm26).is_empty());
}

#[test]
fn a_library_group_whose_count_is_absurd_is_skipped_a_byte_at_a_time() {
    let fm26 = fm26_layout();
    let mut too_many = fm26.library_group_prefix.to_vec();
    too_many.extend_from_slice(&(fm26.most_library_entries as u32 + 1).to_le_bytes());
    let one = library_entry(fm26, "F", 7, "N");
    let library = [too_many, library_group_of(fm26, &[one])].concat();
    let bytes = section(fm26, &[], &library);
    let schedules = locate_schedule_library(&bytes, 0, fm26);
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].schedule_id, 7);
}

fn club(uid: u32, name: &str, teams: &[(u32, u32)]) -> Club {
    Club {
        uid,
        name: name.to_string(),
        short_name: name.to_string(),
        nation_id: None,
        fa_nation_id: 0,
        city_id: None,
        teams: teams
            .iter()
            .map(|&(team_id, slot)| Team {
                team_id,
                slot,
                club_uid: uid,
                is_affiliate: false,
            })
            .collect(),
        parent_club_uid: None,
        parent_club_name: None,
        reputation: None,
        last_league_position: None,
        unique_id: None,
        gender: None,
    }
}

fn raw_block(team_id: u32, groups: Vec<(u32, String, Vec<u32>)>) -> RawBlock {
    RawBlock {
        team_id,
        next_group_number: Some(groups.iter().map(|group| group.0 + 1).max().unwrap_or(0)),
        weeks: Vec::new(),
        groups,
    }
}

#[test]
fn a_team_maps_to_the_club_that_fields_it_or_to_the_club_that_controls_it() {
    let mut clubs = ClubIndex::for_tests(vec![
        club(10, "Managed", &[(100, 0), (101, 1)]),
        club(11, "Other", &[(200, 0)]),
    ]);
    // A team the managed club fields at a club it controls maps to the managed club.
    clubs.affiliate_team_to_club.insert(300, (10, 2));
    let blocks = vec![
        raw_block(100, Vec::new()),
        raw_block(200, Vec::new()),
        raw_block(300, Vec::new()),
        raw_block(400, Vec::new()),
    ];
    let pindexes = HashMap::new();
    let players = HashMap::new();
    let (training, mentoring, _) =
        build_tables(blocks, None, &clubs, &[], &players, &[], &pindexes, 10);
    assert!(mentoring.is_empty());
    let rows: Vec<(Option<u32>, Option<&str>, Option<u32>)> = training
        .iter()
        .map(|row| (row.club_uid, row.club_name.as_deref(), row.team_slot))
        .collect();
    assert_eq!(
        rows,
        [
            (Some(10), Some("Managed"), Some(0)),
            (Some(11), Some("Other"), Some(0)),
            (Some(10), Some("Managed"), Some(2)),
            (None, None, None),
        ]
    );
    assert!(training.iter().all(|row| row.schedule_library.is_none()));
}

#[test]
fn a_member_selector_resolves_to_a_record_and_its_uid_is_kept() {
    let clubs = ClubIndex::for_tests(vec![club(10, "Managed", &[(100, 0)])]);
    let mut pindexes = HashMap::new();
    pindexes.insert(0u32, 0usize);
    pindexes.insert(1u32, 1usize);
    let record_uids = [555u32, 666];
    let blocks = vec![raw_block(
        100,
        vec![
            (1, "Mentoring 1".to_string(), vec![1, 2, 9]),
            (2, "Mentoring 2".to_string(), vec![]),
        ],
    )];
    // The player batch is empty here, so a resolved record keeps its uid with no name — the
    // reference names only what its player pass decoded.
    let players = HashMap::new();
    let (_, mentoring, members) = build_tables(
        blocks,
        None,
        &clubs,
        &[],
        &players,
        &record_uids,
        &pindexes,
        10,
    );
    assert_eq!(mentoring.len(), 2);
    assert_eq!(mentoring[0].team_id, 100);
    assert_eq!(mentoring[0].club_uid, Some(10));
    assert_eq!(mentoring[0].club_name.as_deref(), Some("Managed"));
    assert_eq!(mentoring[0].team_slot, Some(0));
    assert_eq!(mentoring[0].group_number, 1);
    assert_eq!(mentoring[0].label, "Mentoring 1");
    // The third selector names no record: it keeps its place with a null uid and name.
    assert_eq!(mentoring[0].member_uids, [Some(555), Some(666), None]);
    assert_eq!(mentoring[0].member_names, [None, None, None]);
    assert_eq!((members.members, members.resolved), (3, 2));
    assert!(mentoring[1].member_uids.is_empty());
}

#[test]
fn a_team_row_ships_every_declared_key_in_the_reference_order() {
    let week = Week {
        week_start: Some(date(2027, 7, 26)),
        schedule_name: "Pre-Season".to_string(),
        days: vec![Day {
            day: Some(date(2027, 7, 26)),
            sessions: vec![
                Session {
                    code: 302,
                    label: "light_conditioning",
                },
                Session {
                    code: 7,
                    label: "unknown",
                },
            ],
        }],
    };
    let row = TeamTraining {
        team_id: 1206,
        club_uid: Some(1487),
        club_name: Some("SL Benfica".to_string()),
        team_slot: Some(0),
        weeks: vec![week.clone()],
        schedule_library: None,
        next_mentoring_group_number: Some(2),
    };
    assert_eq!(
        row.json_line(),
        r#"{"team_id":1206,"club_uid":1487,"club_name":"SL Benfica","team_slot":0,"weeks":[{"week_start":"2027-07-26","schedule_name":"Pre-Season","days":[{"day":"2027-07-26","sessions":["light_conditioning","unknown"],"sessions_code":[302,7]}]}],"schedule_library":null}"#
    );

    // An empty library is an observed empty library and stays a list; no club and no slot are
    // nulls rather than absent keys.
    let row = TeamTraining {
        team_id: 7,
        club_uid: None,
        club_name: None,
        team_slot: None,
        weeks: Vec::new(),
        schedule_library: Some(vec![Schedule {
            folder: "F".to_string(),
            name: "N".to_string(),
            schedule_id: 9,
        }]),
        next_mentoring_group_number: None,
    };
    assert_eq!(
        row.json_line(),
        r#"{"team_id":7,"club_uid":null,"club_name":null,"team_slot":null,"weeks":[],"schedule_library":[{"folder":"F","name":"N","unknown":{"schedule_id":9}}]}"#
    );

    // A week whose date does not decode keeps its days, undated.
    let week = Week {
        week_start: None,
        schedule_name: "S".to_string(),
        days: vec![Day {
            day: None,
            sessions: Vec::new(),
        }],
    };
    let mut out = String::new();
    week.push_json(&mut out);
    assert_eq!(
        out,
        r#"{"week_start":null,"schedule_name":"S","days":[{"day":null,"sessions":[],"sessions_code":[]}]}"#
    );
}

#[test]
fn a_mentoring_row_ships_every_declared_key_in_the_reference_order() {
    let row = MentoringGroup {
        team_id: 1,
        club_uid: Some(2),
        club_name: Some("C".to_string()),
        team_slot: Some(3),
        group_number: 4,
        label: "L".to_string(),
        member_uids: vec![Some(5), None],
        member_names: vec![Some("n".to_string()), None],
    };
    assert_eq!(
        row.json_line(),
        r#"{"team_id":1,"club_uid":2,"club_name":"C","team_slot":3,"group_number":4,"label":"L","member_uids":[5,null],"member_names":["n",null]}"#
    );
}

#[test]
fn a_save_whose_manager_runs_no_club_holds_no_calendar() {
    let tables = TrainingTables::unmanaged();
    assert!(tables.training_json_lines().is_empty());
    assert!(tables.mentoring_json_lines().is_empty());
    assert!(tables.training_summary().starts_with("0 team calendars"));
}

#[test]
fn a_day_six_days_after_a_week_start_crosses_the_month_and_the_year() {
    assert_eq!(add_days(date(2027, 7, 30), 6), date(2027, 8, 5));
    assert_eq!(add_days(date(2027, 12, 29), 6), date(2028, 1, 4));
    assert_eq!(add_days(date(2028, 2, 25), 6), date(2028, 3, 2));
    assert_eq!(add_days(date(2027, 1, 1), 0), date(2027, 1, 1));
}

#[test]
fn both_registered_editions_carry_a_training_layout() {
    assert_eq!(training_layout(26).unwrap().week_record_fixed_bytes, 73);
    assert_eq!(training_layout(27).unwrap().week_record_fixed_bytes, 80);
    // The trailer is the record's fixed part past the name's own length word.
    assert_eq!(week_trailer_bytes(&fm26::TRAINING), 14);
    assert_eq!(week_trailer_bytes(&fm27::TRAINING), 14);
    assert!(training_layout(25).is_none());
}

mod bug_history;

#[test]
fn the_2721_weeks_leave_the_walk_at_the_next_mentoring_group_and_team() {
    let measured = training_layout_for(&crate::info::fixture_2721()).unwrap();
    assert_eq!(
        (
            measured.week_lead_byte,
            measured.week_record_fixed_bytes,
            measured.block_tail_bytes
        ),
        (12, 81, 33)
    );
    let weeks = [
        week(measured, Some(date(2026, 7, 6)), "A", &codes_all(300)),
        week(measured, Some(date(2026, 7, 13)), "B", &codes_all(301)),
    ];
    let groups = [group(measured, 1, "A", &[12, 34])];
    let one = block(measured, 7, 0, &weeks, &groups);
    let two = block(measured, 8, 0, &[], &[]);
    let data = section(measured, &[one, two], &[]);
    let (blocks, counts) = walk_blocks(&data, &teams(&[7, 8]), measured).unwrap();
    assert_eq!(counts.seven_day_steps, 1);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].groups[0].2, [12, 34]);
    assert!(walk_blocks(&data, &teams(&[7, 8]), layout()).is_err());
}
