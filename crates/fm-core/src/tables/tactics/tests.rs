use super::*;
use crate::clubs::{Club, Team};
use crate::layouts::fm27;

fn layout() -> &'static TacticsLayout {
    &fm27::TACTICS
}

/// The 19 team-instruction bytes of a fixture record, with `mentality` where the layout puts it.
fn instructions(mentality: u8) -> Vec<u8> {
    let mut bytes = vec![0u8; layout().team_instruction_bytes as usize];
    bytes[layout().mentality_index as usize] = mentality;
    bytes
}

/// One 24-byte setting unit: its lead bytes, head byte, two bit fields and separator.
fn setting_unit(head_byte: u8, first_bits: u64, second_bits: [u8; 12]) -> Vec<u8> {
    let fixture = layout();
    let mut out = Vec::new();
    out.extend_from_slice(fixture.unit_lead);
    out.push(head_byte);
    out.extend_from_slice(&first_bits.to_le_bytes()[..7]);
    out.push(fixture.unit_separator as u8);
    out.extend_from_slice(&second_bits);
    out
}

/// One slot block: its tag, position mask, constant, unit count, role bits, units and trail.
fn slot_block(mask: u32, index: Option<u8>, units: &[Vec<u8>]) -> Vec<u8> {
    let fixture = layout();
    let mut out = Vec::new();
    out.extend_from_slice(fixture.slot_tag);
    out.extend_from_slice(&mask.to_le_bytes());
    out.extend_from_slice(fixture.slot_constant);
    out.extend_from_slice(&(units.len() as u32).to_le_bytes());
    out.extend_from_slice(&1u64.to_le_bytes());
    for unit in units {
        out.extend_from_slice(unit);
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    if let Some(index) = index {
        out.push(index);
    }
    out
}

/// One tactic record, with the layout's in-possession gap between each pair of slot blocks.
fn tactic_record(
    signature: &[u8],
    name: &str,
    mentality: u8,
    style: &str,
    style_code: u32,
    masks: &[(u32, u32)],
) -> Vec<u8> {
    let fixture = layout();
    let mut out = Vec::new();
    out.extend_from_slice(signature);
    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&vec![0u8; fixture.name_zero_bytes as usize]);
    out.extend_from_slice(&instructions(mentality));
    out.extend_from_slice(&(style.len() as u32).to_le_bytes());
    out.extend_from_slice(style.as_bytes());
    out.extend_from_slice(&style_code.to_le_bytes());
    for (number, &(in_possession, out_of_possession)) in masks.iter().enumerate() {
        out.extend_from_slice(&slot_block(in_possession, None, &[]));
        out.extend_from_slice(&vec![0u8; fixture.in_possession_gap_bytes as usize]);
        out.extend_from_slice(&slot_block(out_of_possession, Some(number as u8), &[]));
    }
    out
}

/// The masks of a fixture record's eleven slots: slot 1 differs in and out of possession.
fn masks() -> Vec<(u32, u32)> {
    let mut masks = vec![(1u32, 1u32); layout().slot_count as usize];
    masks[1] = (4, 0x0a04);
    masks
}

/// One selector list: its count and that many lead byte plus selector pairs.
fn selector_list(selectors: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(selectors.len() as u32).to_le_bytes());
    for &selector in selectors {
        out.push(layout().list_item_lead_byte as u8);
        out.extend_from_slice(&selector.to_le_bytes());
    }
    out
}

/// The header of a section with `block_count` team blocks after it.
fn header(selector: u32, block_count: u32) -> Vec<u8> {
    let fixture = layout();
    let mut out = vec![0u8; fixture.first_block_offset as usize];
    out[fixture.header_marker_offset as usize] = fixture.header_marker as u8;
    let at = fixture.selector_offset as usize;
    out[at..at + 4].copy_from_slice(&selector.to_le_bytes());
    let at = fixture.block_count_offset as usize;
    out[at..at + 4].copy_from_slice(&block_count.to_le_bytes());
    out
}

/// One team block's selection part, up to and including its tactic count.
fn selection_part(
    team_id: u32,
    label: &str,
    places: &[u32],
    tactic_count: u16,
    tactics_value: u32,
) -> Vec<u8> {
    let fixture = layout();
    let mut out = Vec::new();
    out.extend_from_slice(&team_id.to_le_bytes());
    out.extend_from_slice(fixture.block_marker);
    out.extend_from_slice(&(label.len() as u32).to_le_bytes());
    out.extend_from_slice(label.as_bytes());
    assert_eq!(places.len(), fixture.selection_slot_count as usize);
    for &place in places {
        out.extend_from_slice(&place.to_le_bytes());
    }
    out.extend_from_slice(fixture.selection_end_marker);
    out.extend_from_slice(&selector_list(&[]));
    out.extend_from_slice(&selector_list(&[]));
    out.push(fixture.list_item_lead_byte as u8);
    out.extend_from_slice(&777u32.to_le_bytes());
    out.extend_from_slice(fixture.taker_markers[0]);
    for _ in 0..fixture.taker_list_count {
        out.extend_from_slice(&selector_list(&[]));
    }
    out.extend_from_slice(fixture.order_marker);
    for _ in 0..fixture.order_list_count {
        out.extend_from_slice(&selector_list(&[]));
    }
    out.push(fixture.tactic_count_lead_byte as u8);
    out.extend_from_slice(&tactics_value.to_le_bytes());
    out.extend_from_slice(&tactic_count.to_le_bytes());
    out
}

/// One routine: a length-prefixed name, a tail flag byte, four code bytes and a trailer byte.
fn routine(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    out.push(1);
    out.extend_from_slice(b"AAAA");
    out.push(0);
    out
}

/// A block's routine area: its marker and undecoded header, then a run of default routines
/// followed by that many counted groups, each group empty.
fn routine_area(names: &[&str]) -> Vec<u8> {
    let fixture = layout();
    let mut out = Vec::new();
    out.extend_from_slice(fixture.routine_area_marker);
    out.extend_from_slice(&vec![0u8; fixture.routine_area_header_bytes as usize - 3]);
    let mut next = 0usize;
    for &group_size in fixture.routine_group_sizes {
        for _ in 0..group_size {
            out.extend_from_slice(&routine(names.get(next).copied().unwrap_or("")));
            next += 1;
        }
        for _ in 0..group_size {
            out.extend_from_slice(&0u32.to_le_bytes());
        }
    }
    out
}

/// A whole team block: its selection part, its records and its routine area.
fn block(
    team_id: u32,
    places: &[u32],
    records: &[Vec<u8>],
    tactic_count: u16,
    tactics_value: u32,
    names: &[&str],
) -> Vec<u8> {
    let mut out = selection_part(team_id, "Tactic", places, tactic_count, tactics_value);
    for record in records {
        out.extend_from_slice(record);
    }
    out.extend_from_slice(&routine_area(names));
    out
}

/// The stored places of a block that picks nobody.
fn empty_places() -> Vec<u32> {
    vec![MISSING_REFERENCE; layout().selection_slot_count as usize]
}

fn section_of(blocks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = header(9001, blocks.len() as u32);
    for block in blocks {
        out.extend_from_slice(block);
    }
    out
}

fn club(uid: u32, name: &str, teams: &[u32]) -> Club {
    Club {
        uid,
        name: name.to_string(),
        short_name: name.to_string(),
        nation_id: None,
        fa_nation_id: 0,
        city_id: None,
        teams: teams
            .iter()
            .enumerate()
            .map(|(slot, &team_id)| Team {
                team_id,
                slot: slot as u32,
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

fn empty_players() -> PlayerTable {
    PlayerTable {
        players: Vec::new(),
        markerless: 0,
        layout: crate::scan::player_layouts(27)
            .expect("FM27 player layouts")
            .0,
        section_ms: 0.0,
        locate_ms: 0.0,
        clubs_ms: 0.0,
        suspensions_ms: 0.0,
        decode_ms: 0.0,
    }
}

fn no_records() -> PlayerRecords {
    PlayerRecords {
        record_offsets: Vec::new(),
        pindexes: Vec::new(),
        uids: Vec::new(),
        markerless_count: 0,
    }
}

/// Walk `section` and build the three tables against one club and no player records.
fn tables_of(
    section: &[u8],
    club_team_ids: &[u32],
) -> (Vec<Tactic>, Vec<SetPieceRoutine>, Vec<Selection>) {
    let clubs = ClubIndex::for_tests(vec![club(1487, "SL Benfica", club_team_ids)]);
    let players = empty_players();
    let records = no_records();
    let (blocks, counts) = walk_tactic_blocks(section, club_team_ids, layout()).expect("a walk");
    let (tactics, routines, selections, _stats) =
        build_tables(blocks, &clubs, &players, &records, 1487, layout(), counts);
    (tactics, routines, selections)
}

#[test]
fn the_header_and_one_block_yield_one_tactic_with_its_joined_team() {
    let record = tactic_record(
        layout().user_signature,
        "Positive 4-2-3-1",
        5,
        "Custom Gegenpress",
        0x1234,
        &masks(),
    );
    let section = section_of(&[block(42, &empty_places(), &[record], 1, 0, &[])]);
    let (blocks, counts) = walk_tactic_blocks(&section, &[42], layout()).expect("a walk");
    assert_eq!(counts.header_blocks, 1);
    assert_eq!(counts.blocks_found, 1);
    assert_eq!(counts.stored_blocks, 1);
    assert_eq!(counts.stored_club_blocks, 1);
    assert_eq!(counts.tactic_blocks, 1);
    assert_eq!(counts.tactic_blocks_count_matching, 1);
    assert_eq!(counts.missing_tactics, 0);
    assert_eq!(blocks[0].team_id, 42);
    assert_eq!(blocks[0].tactics.len(), 1);
    let tactic = &blocks[0].tactics[0];
    assert_eq!(tactic.name, "Positive 4-2-3-1");
    assert_eq!(tactic.style_name, "Custom Gegenpress");
    assert_eq!(tactic.style_code, 0x1234);
    assert_eq!(tactic.mentality_raw, 5);
    assert_eq!(tactic.team_instructions.len(), 19);
    assert!(tactic.walk_complete);
    assert!(tactic.oop_index_permutation);
    assert_eq!(tactic.slots.len(), 11);
    // The mask's low bit is the position; the column flags above it are not.
    assert_eq!(tactic.slots[1].in_possession_positions, [2]);
    assert_eq!(tactic.slots[1].in_possession_mask, 4);
    assert_eq!(tactic.slots[1].out_of_possession_positions, [2, 9, 11]);
    assert_eq!(tactic.slots[1].out_of_possession_mask, 0x0a04);
    assert_eq!(
        tactic.slots[2].unknown.out_of_possession_position_index,
        Some(2)
    );

    let (tactics, _, _) = tables_of(&section, &[42]);
    assert_eq!(tactics.len(), 1);
    assert_eq!(tactics[0].club_uid, Some(1487));
    assert_eq!(tactics[0].club_name.as_deref(), Some("SL Benfica"));
    assert_eq!(tactics[0].team_slot, Some(0));
    assert_eq!(tactics[0].index, 0);
    let line = tactics[0].json_line();
    // Every key the model declares, in the order `record_to_dict` writes them.
    let mut at = 0;
    for key in [
        "\"club_uid\"",
        "\"club_name\"",
        "\"team_id\"",
        "\"team_slot\"",
        "\"index\"",
        "\"name\"",
        "\"style_name\"",
        "\"mentality\":\"positive\"",
        "\"mentality_code\":5",
        "\"slots\"",
        "\"unknown\":{\"team_instruction_00\"",
        "\"team_instruction_18\"",
        "\"style_code\":4660}",
    ] {
        let found = line[at..]
            .find(key)
            .unwrap_or_else(|| panic!("{key} in {line}"));
        at += found;
    }
}

#[test]
fn a_slot_reads_as_the_models_key_order_with_its_units_raw() {
    let unit = setting_unit(2, 0x01020304050607, [1, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0]);
    let in_possession = SlotBlock {
        mask: 1,
        setting_count: 1,
        settings: vec![decode_setting_unit(&unit, layout())],
        role_bits: 1,
        trail_bits: 0,
        position_index: None,
        end: 0,
    };
    let out_of_possession = SlotBlock {
        mask: 3,
        setting_count: 0,
        settings: Vec::new(),
        role_bits: 2,
        trail_bits: 5,
        position_index: Some(5),
        end: 0,
    };
    let slot = slot_from_pair(0, &in_possession, &out_of_possession, layout());
    let mut line = String::new();
    slot.push_json(&mut line);
    assert_eq!(
        line,
        concat!(
            r#"{"number":0,"#,
            r#""in_possession_positions":["goalkeeper"],"#,
            r#""in_possession_positions_code":[0],"#,
            r#""in_possession_mask":1,"in_possession_setting_count":1,"#,
            r#""in_possession_settings":[{"head_byte":2,"first_bits":283686952306183,"#,
            r#""second_bits_low":1,"second_bits_middle":16777216,"second_bits_high":1}],"#,
            r#""out_of_possession_positions":["goalkeeper","unknown"],"#,
            r#""out_of_possession_positions_code":[0,1],"#,
            r#""out_of_possession_mask":3,"out_of_possession_setting_count":0,"#,
            r#""out_of_possession_settings":[],"#,
            r#""unknown":{"in_possession_role_bits":1,"in_possession_trail_bits":0,"#,
            r#""out_of_possession_role_bits":2,"out_of_possession_trail_bits":5,"#,
            r#""out_of_possession_position_index":5}}"#,
        )
    );
}

#[test]
fn eleven_position_bits_carry_a_label_and_every_other_reads_unknown() {
    let labels: Vec<&str> = (0..15).map(position_label).collect();
    assert_eq!(
        labels,
        [
            "goalkeeper",
            "unknown",
            "defender_right",
            "defender_left",
            "defender_centre",
            "unknown",
            "unknown",
            "defensive_midfielder",
            "midfielder_right",
            "midfielder_left",
            "unknown",
            "attacking_midfielder_right",
            "attacking_midfielder_left",
            "attacking_midfielder_centre",
            "striker_centre",
        ]
    );
    // The seven mentalities the game offers carry their word; any other code reads unknown.
    assert_eq!(
        (1..=8).map(mentality_label).collect::<Vec<_>>(),
        [
            "very_defensive",
            "defensive",
            "cautious",
            "balanced",
            "positive",
            "attacking",
            "very_attacking",
            "unknown",
        ]
    );
    assert_eq!(mentality_label(0), "unknown");
    // A mask's flags are kept in the mask and left out of the positions.
    let block = SlotBlock {
        mask: 0x8001,
        setting_count: 0,
        settings: Vec::new(),
        role_bits: 0,
        trail_bits: 0,
        position_index: None,
        end: 0,
    };
    assert_eq!(mask_positions(block.mask, layout()), [0]);
}

#[test]
fn a_block_carrying_the_no_tactics_value_claims_no_record() {
    let record = tactic_record(layout().user_signature, "Unused", 4, "", 0, &masks());
    let section = section_of(&[block(
        42,
        &empty_places(),
        &[record],
        3,
        layout().no_tactics_value as u32,
        &[],
    )]);
    let (blocks, counts) = walk_tactic_blocks(&section, &[42], layout()).expect("a walk");
    assert_eq!(blocks[0].tactics.len(), 0);
    assert_eq!(counts.tactic_blocks, 0);
    assert_eq!(counts.empty_tactic_blocks, 1);
    assert_eq!(counts.flagged_tactic_counts, 1);
    assert_eq!(counts.missing_tactics, 0);
    // The routine slots are still read: one row per slot of the layout's ten runs.
    assert_eq!(blocks[0].routine_names.len(), 10);
}

#[test]
fn a_record_under_an_unlisted_signature_is_read_only_by_a_whole_retry() {
    // The layout's signatures differ in their last byte; 03 is one it does not list.
    let mut unlisted = layout().user_signature.to_vec();
    *unlisted.last_mut().expect("a signature byte") = 3;
    let record = tactic_record(&unlisted, "Variant", 6, "", 0, &masks());
    let section = section_of(&[block(42, &empty_places(), &[record.clone()], 1, 0, &[])]);
    let (blocks, counts) = walk_tactic_blocks(&section, &[42], layout()).expect("a walk");
    assert_eq!(blocks[0].tactics.len(), 1);
    assert_eq!(blocks[0].tactics[0].name, "Variant");
    assert_eq!(counts.unlisted_records_read, 1);
    assert!(blocks[0].tactics[0].walk_complete);

    // The same record with its last slot block cut off decodes short, so the retry is refused
    // and the block keeps the strict result: no record at all.
    let mut cut = record.clone();
    cut.truncate(record.len() - (layout().slot_tag.len() as usize + 4 + 8 + 4 + 1));
    let section = section_of(&[block(42, &empty_places(), &[cut], 1, 0, &[])]);
    let (blocks, counts) = walk_tactic_blocks(&section, &[42], layout()).expect("a walk");
    assert_eq!(blocks[0].tactics.len(), 0);
    assert_eq!(counts.unlisted_records_read, 0);
    assert_eq!(counts.missing_tactics, 1);
}

#[test]
fn the_routines_are_decoded_backwards_and_an_unnamed_slot_stays_empty() {
    let places = empty_places();
    let section = section_of(&[block(
        42,
        &places,
        &[],
        0,
        layout().no_tactics_value as u32,
        &["Near post", "", "Far post"],
    )]);
    let (blocks, counts) = walk_tactic_blocks(&section, &[42], layout()).expect("a walk");
    assert_eq!(counts.routine_blocks_complete, 1);
    assert_eq!(
        blocks[0].routine_names,
        [
            Some("Near post".to_string()),
            None,
            Some("Far post".to_string()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ]
    );
}

#[test]
fn selections_split_at_the_starter_count_and_skip_empty_places() {
    let mut places = empty_places();
    places[0] = 11;
    places[2] = 13;
    places[11] = 17;
    places[25] = 19;
    let section = section_of(&[block(
        42,
        &places,
        &[],
        0,
        layout().no_tactics_value as u32,
        &[],
    )]);
    let (_, _, selections) = tables_of(&section, &[42]);
    assert_eq!(selections.len(), 4);
    // The first eleven places are the starters, and a starter's place is the tactic slot.
    assert!(!selections[0].substitute);
    assert_eq!(selections[0].slot, 0);
    assert!(!selections[1].substitute);
    assert_eq!(selections[1].slot, 2);
    // The rest are the stored substitutes, counted from zero again.
    assert!(selections[2].substitute);
    assert_eq!(selections[2].slot, 0);
    assert!(selections[3].substitute);
    assert_eq!(selections[3].slot, 14);
    // No player record claims these selectors, so the join stays empty and the row stays.
    assert_eq!(selections[0].player_uid, None);
    assert_eq!(selections[0].player_name, None);
    assert_eq!(selections[0].club_uid, Some(1487));
    assert_eq!(
        selections[2].json_line(),
        r#"{"club_uid":1487,"club_name":"SL Benfica","team_id":42,"team_slot":0,"substitute":true,"slot":0,"player_uid":null,"player_name":null}"#
    );
}

#[test]
fn a_selector_resolves_through_the_record_pindex() {
    let position_by_pindex = HashMap::from([(7u32, 0usize)]);
    let uids = [1234u32];
    assert_eq!(
        resolve_selector(8, &position_by_pindex, &uids),
        Some((1234, 0))
    );
    // A selector is a pindex plus one, so 0 names no record rather than wrapping round.
    assert_eq!(resolve_selector(0, &position_by_pindex, &uids), None);
    assert_eq!(resolve_selector(5, &position_by_pindex, &uids), None);
}

#[test]
fn a_block_ends_where_the_next_stored_block_begins() {
    let record = tactic_record(layout().user_signature, "First team", 4, "", 0, &masks());
    // The second block belongs to a team no club lists, such as a national side: it still ends
    // the first block, so the first block's records cannot reach its bytes.
    let club_block = block(42, &empty_places(), &[record], 1, 0, &[]);
    let other_block = block(
        77,
        &empty_places(),
        &[],
        0,
        layout().no_tactics_value as u32,
        &[],
    );
    let section = section_of(&[club_block, other_block]);
    let (blocks, counts) = walk_tactic_blocks(&section, &[42], layout()).expect("a walk");
    assert_eq!(counts.stored_blocks, 2);
    assert_eq!(counts.stored_club_blocks, 1);
    assert_eq!(counts.blocks_found, 1);
    assert_eq!(blocks[0].team_id, 42);
    assert_eq!(blocks[0].tactics.len(), 1);
}

#[test]
fn a_team_listed_twice_by_the_section_gets_no_block() {
    // The six locator bytes must match once: a second match is a guess, not a block.
    let block = block(
        42,
        &empty_places(),
        &[],
        0,
        layout().no_tactics_value as u32,
        &[],
    );
    let mut section = section_of(&[block.clone()]);
    section.extend_from_slice(&block);
    let (blocks, counts) = walk_tactic_blocks(&section, &[42], layout()).expect("a walk");
    assert_eq!(blocks.len(), 0);
    assert_eq!(counts.blocks_found, 0);
    // The structure still finds both, which is what the reference's block coverage counts.
    assert_eq!(counts.stored_blocks, 2);
    assert_eq!(counts.stored_club_blocks, 2);
}
