use super::*;
use super::export::job_label;
use crate::clubs::Club;

/// The fm27 layouts: the ones the saves on this machine are read with.
fn layouts() -> StaffLayouts {
    staff_layouts(27).expect("fm27 carries staff layouts")
}

/// Write a sound header at `at` whose identity words both hold `uid`.
fn write_header(buf: &mut [u8], at: usize, uid: u32, kind: u8) {
    let layout = layouts().staff;
    let at = at as i64;
    for (offset, value) in [
        (layout.uid_offset, uid),
        (layout.uid_copy_offset, uid),
    ] {
        let start = (at + offset) as usize;
        buf[start..start + 4].copy_from_slice(&value.to_le_bytes());
    }
    buf[(at + layout.kind_offset) as usize] = kind;
}

/// Write an accepted ability block for a header at `at`, with `entry_count` entries.
fn write_ability_block(buf: &mut [u8], at: usize, entry_count: u8, current: u16, potential: i16) {
    let layout = layouts().staff;
    let at = at as i64;
    buf[(at + layout.entry_count_offset) as usize] = entry_count;
    let ability_at =
        at + layout.ability_base_offset + layout.entry_bytes * entry_count as i64;
    let put_u16 = |buf: &mut [u8], at: i64, value: u16| {
        let start = at as usize;
        buf[start..start + 2].copy_from_slice(&value.to_le_bytes());
    };
    put_u16(buf, ability_at + layout.current_ability_offset, current);
    put_u16(
        buf,
        ability_at + layout.potential_ability_offset,
        potential as u16,
    );
    buf[(ability_at + layout.sentinel_offset) as usize] = layout.sentinel_value as u8;
    buf[(ability_at + layout.r4_offset) as usize] = 16;
    let codes_at = (ability_at + layout.codes_offset) as usize;
    for (index, &code) in layout.code_set.iter().enumerate().take(layout.code_count as usize) {
        buf[codes_at + index] = code as u8;
    }
    let preferences_at = (ability_at + layout.preferences_offset) as usize;
    for slot in 0..layout.preference_count as usize {
        buf[preferences_at + slot] = 10;
    }
    // The one preference slot whose sentinel value the layout allows.
    for &(slot, value) in layout.preference_slot_sentinels {
        buf[preferences_at + slot as usize] = value as u8;
    }
    let further_at = (ability_at + layout.block_40_offset) as usize;
    for byte in &mut buf[further_at..further_at + layout.block_40_count as usize] {
        *byte = 50;
    }
}

#[test]
fn job_labels_match_the_reference_member_names() {
    assert_eq!(job_label(2), "coach");
    assert_eq!(job_label(16), "manager");
    assert_eq!(job_label(20), "assistant_manager");
    assert_eq!(job_label(88), "technical_director");
    // A code no screen has labelled keeps its raw number and reads as UNKNOWN.
    assert_eq!(job_label(70), "unknown");
    assert_eq!(job_label(0), "unknown");
    assert_eq!(job_label(255), "unknown");
}

#[test]
fn header_values_accept_only_sound_headers() {
    let layouts = layouts();
    let mut buf = vec![0u8; 4200];
    write_header(&mut buf, 4000, 77, 1);
    assert_eq!(
        header_values(&buf, 4000, layouts.staff, true),
        Some(HeaderValues { uid: 77, kind: 1 })
    );
    // A zero uid, or the missing-reference word, is not an identity.
    let mut zero = buf.clone();
    zero[4000 + 4..4000 + 8].copy_from_slice(&0u32.to_le_bytes());
    zero[4000 + 8..4000 + 12].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(header_values(&zero, 4000, layouts.staff, true), None);
    let mut missing = buf.clone();
    missing[4000 + 8..4000 + 12].copy_from_slice(&MISSING_REFERENCE.to_le_bytes());
    assert_eq!(header_values(&missing, 4000, layouts.staff, true), None);
    // Identity words that differ need an allocated uid, the staff kind and a block.
    let mut allocated = buf.clone();
    allocated[4000 + 8..4000 + 12].copy_from_slice(&78u32.to_le_bytes());
    allocated[4000 + 4..4000 + 8].copy_from_slice(&2_000_000_001u32.to_le_bytes());
    assert_eq!(
        header_values(&allocated, 4000, layouts.staff, true),
        None,
        "no ability block behind an allocated header"
    );
    write_ability_block(&mut allocated, 4000, 0, 100, 120);
    assert_eq!(
        header_values(&allocated, 4000, layouts.staff, true),
        Some(HeaderValues {
            uid: 2_000_000_001,
            kind: 1
        })
    );
    // The human search checks the identity words alone, so a header whose two words
    // differ is not one however well its block reads.
    assert_eq!(header_values(&allocated, 4000, layouts.staff, false), None);
    // A header whose uid pair differs and whose kind is not the staff kind is not one.
    let mut wrong_kind = allocated.clone();
    wrong_kind[4000 + 12] = 9;
    assert_eq!(header_values(&wrong_kind, 4000, layouts.staff, true), None);
    // A header that does not fit the section is not one either.
    assert_eq!(header_values(&buf, 4199, layouts.staff, true), None);
}

#[test]
fn the_ability_block_needs_its_signature_and_ranges() {
    let layouts = layouts();
    let mut buf = vec![0u8; 4200];
    write_header(&mut buf, 4000, 900, 1);
    write_ability_block(&mut buf, 4000, 0, 140, 160);
    let (block, slots_ok, codes_ok, further_ok) =
        read_ability_block(&buf, 4000, layouts.staff);
    let block = block.expect("the block reads");
    assert_eq!(block.current, 140);
    assert_eq!(block.potential, 160);
    assert_eq!(block.entry_count, 0);
    assert_eq!(block.r4, 16);
    assert!(slots_ok && codes_ok && further_ok);

    // An entry count moves the block, so a header claiming entries has none here.
    let mut shifted = buf.clone();
    shifted[(4000 + layouts.staff.entry_count_offset) as usize] = 3;
    assert!(read_ability_block(&shifted, 4000, layouts.staff).0.is_none());

    // An ability outside the range, or a wrong sentinel, is no block at all.
    let ability_at = 4000 + layouts.staff.ability_base_offset;
    let mut weak = buf.clone();
    weak[ability_at as usize..][..2].copy_from_slice(&0u16.to_le_bytes());
    let (block, _slots, _codes, further) = read_ability_block(&weak, 4000, layouts.staff);
    assert!(block.is_none());
    assert!(further);
    let mut unsentineled = buf.clone();
    unsentineled[(ability_at + layouts.staff.sentinel_offset) as usize] = 11;
    assert!(read_ability_block(&unsentineled, 4000, layouts.staff).0.is_none());

    // A preference slot out of range and a code outside the set are reported, not fatal.
    let preferences_at = (ability_at + layouts.staff.preferences_offset) as usize;
    let mut bad_slots = buf.clone();
    bad_slots[preferences_at] = 21;
    let (block, slots_ok, _codes, _further) =
        read_ability_block(&bad_slots, 4000, layouts.staff);
    assert!(block.is_some());
    assert!(!slots_ok);
    let mut bad_codes = buf.clone();
    bad_codes[(ability_at + layouts.staff.codes_offset) as usize] = 200;
    assert!(!read_ability_block(&bad_codes, 4000, layouts.staff).2);
    // A code list of zeros is allowed where the layout says an unset list is.
    let mut unset_codes = buf.clone();
    let codes_at = (ability_at + layouts.staff.codes_offset) as usize;
    unset_codes[codes_at..codes_at + layouts.staff.code_count as usize].fill(0);
    assert!(read_ability_block(&unset_codes, 4000, layouts.staff).2);

    // A block running past the section cannot be read.
    assert!(read_ability_block(&buf[..4010], 4000, layouts.staff).0.is_none());
}

#[test]
fn staff_lists_parse_only_when_all_of_them_fit_the_record() {
    let layouts = layouts();
    let layout = layouts.staff;
    // A club with two teams and no affiliates, then three lists of one person each.
    let mut buf = vec![0u8; 256];
    let team_list_end = 10i64;
    buf[team_list_end as usize] = 0;
    let mut cursor = team_list_end + 1;
    for value in [11u32, 12, 13] {
        // fm27 stores a two-byte count.
        buf[cursor as usize..cursor as usize + 2]
            .copy_from_slice(&(1u16).to_le_bytes());
        cursor += 2;
        buf[cursor as usize..cursor as usize + 4].copy_from_slice(&value.to_le_bytes());
        cursor += 4;
    }
    let record_end = cursor + 8;
    let lists = parse_staff_lists(&buf, team_list_end, record_end, layout)
        .expect("three lists fit");
    assert_eq!(lists, vec![vec![11], vec![12], vec![13]]);

    // A third list that runs past the record drops the whole club's lists.
    assert_eq!(
        parse_staff_lists(&buf, team_list_end, cursor - 4, layout),
        None
    );
    // A value outside the person range drops them too; zero names nobody and is kept.
    let mut out_of_range = buf.clone();
    out_of_range[cursor as usize - 4..cursor as usize]
        .copy_from_slice(&(layout.list_value_range.1 as u32 + 1).to_le_bytes());
    assert_eq!(
        parse_staff_lists(&out_of_range, team_list_end, record_end, layout),
        None
    );
    let mut zero = buf.clone();
    zero[cursor as usize - 4..cursor as usize].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        parse_staff_lists(&zero, team_list_end, record_end, layout),
        Some(vec![vec![11], vec![12], vec![0]])
    );
    // A team-list end past the record cannot frame anything.
    assert_eq!(
        parse_staff_lists(&buf, record_end, record_end, layout),
        None
    );
}

#[test]
fn the_latest_started_record_wins_and_ties_go_to_the_first_stored() {
    let record = |start: Option<Date>, wage: u32| {
        (
            0i64,
            ChainRecord {
                club_uid: Some(1),
                team_id: 1,
                wage,
                start,
                end: None,
                tail: None,
                contract_type: None,
            },
        )
    };
    let date = |month: u8| Date {
        year: 2025,
        month,
        day: 1,
    };
    // The later start wins even when it is stored second.
    let records = vec![record(Some(date(1)), 100), record(Some(date(6)), 200)];
    assert_eq!(latest_started(&records).1.wage, 200);
    // A tie goes to the one stored first, which is the lower tag offset.
    let tied = vec![
        (40i64, record(Some(date(1)), 100).1),
        (10i64, record(Some(date(1)), 200).1),
    ];
    assert_eq!(latest_started(&tied).1.wage, 200);
    // An unreadable start sorts below every readable one.
    let undated = vec![record(None, 100), record(Some(date(1)), 200)];
    assert_eq!(latest_started(&undated).1.wage, 200);
}

#[test]
fn name_block_windows_stop_at_the_next_header() {
    let layouts = layouts();
    let layout = layouts.staff;
    let buf = vec![0u8; 100_000];
    // A contracted person's window starts just past his own record's tag.
    let (start, end) = person_block_window(&buf, 1000, Some(2000), None, layout);
    assert_eq!(start as i64, 2000 + layout.person_block_offset_after_tag);
    assert_eq!(end as i64, 2000 + layout.person_block_search_bytes);
    // A person with no record has his block in front of whatever follows his header.
    let (start, end) = person_block_window(&buf, 1000, None, None, layout);
    assert_eq!(start as i64, 1000 + layout.kind_offset);
    assert_eq!(end as i64, 1000 + layout.list_only_block_search_bytes);
    // Either way the next header ends the window, and so does the section.
    let (_, end) = person_block_window(&buf, 1000, Some(2000), Some(2500), layout);
    assert_eq!(end, 2500);
    let (start, end) = person_block_window(&buf[..3000], 1000, Some(2900), None, layout);
    assert_eq!(end, 3000);
    assert!(end >= start);
}

#[test]
fn a_staff_json_line_matches_the_reference_shape() {
    let staff = Staff {
        uid: 40,
        unique_id: Some(44),
        is_human_manager: false,
        name: Some("Jan Michaelsen".into()),
        first_name: Some("Jan".into()),
        last_name: Some("Michaelsen".into()),
        common_name: None,
        full_name: Some("Jan Michaelsen".into()),
        legal_name: Some("Jan Munch Michaelsen".into()),
        birth_date: Some(Date {
            year: 1970,
            month: 11,
            day: 28,
        }),
        age: Some(57),
        nation_id: Some(138),
        club_uid: 4400014,
        club_name: "Vancouver Whitecaps FC".into(),
        team_id: Some(7423),
        team_slot: Some(0),
        job_code: Some(20),
        listed_club_uid: Some(4400014),
        listed_club_name: Some("Vancouver Whitecaps FC".into()),
        in_club_lists: true,
        list_indexes: vec![1],
        has_contract: true,
        wage: Some(2331),
        contract_start: Some(Date {
            year: 2025,
            month: 1,
            day: 21,
        }),
        contract_end: Some(Date {
            year: 2028,
            month: 12,
            day: 31,
        }),
        ability: Some(Ability {
            current: 97,
            potential: Some(125),
            potential_range_code: None,
        }),
        personality: Some(Personality {
            values: [12, 15, 12, 15, 14, 11, 10, 11],
        }),
        attributes: Some({
            let mut attributes = vec![("adaptability", Some(12))];
            for name in ATTRIBUTE_NAMES {
                attributes.push((name, Some(5)));
            }
            attributes
        }),
        preferences: Some(
            PREFERENCE_NAMES
                .iter()
                .map(|&name| (name, 7u32))
                .collect(),
        ),
        unknown: {
            let mut values = vec![Some(1); UNKNOWN_KEYS.len()];
            values[22] = Some(0);
            values[26] = None;
            values
        },
    };
    let json = staff.json_line();
    assert!(json.starts_with(
        "{\"uid\":40,\"unique_id\":44,\"is_human_manager\":false,\
         \"name\":\"Jan Michaelsen\",\"first_name\":\"Jan\",\"last_name\":\"Michaelsen\",\
         \"common_name\":null,\"full_name\":\"Jan Michaelsen\",\
         \"legal_name\":\"Jan Munch Michaelsen\",\"birth_date\":\"1970-11-28\",\"age\":57,\
         \"nation_id\":138,\"club_uid\":4400014,\
         \"club_name\":\"Vancouver Whitecaps FC\",\"team_id\":7423,\"team_slot\":0,\
         \"job\":\"assistant_manager\",\"job_code\":20,\"listed_club_uid\":4400014,\
         \"listed_club_name\":\"Vancouver Whitecaps FC\",\"in_club_lists\":true,\
         \"list_indexes\":[1],\"has_contract\":true,\"wage\":2331,\
         \"contract_start\":\"2025-01-21\",\"contract_end\":\"2028-12-31\""
    ));
    assert!(json.contains(
        "\"ability\":{\"current\":97,\"potential\":125,\"potential_range_code\":null}"
    ));
    assert!(json.contains(
        "\"personality\":{\"adaptability\":12,\"ambition\":15,\"loyalty\":12,\
         \"pressure\":15,\"professionalism\":14,\"sportsmanship\":11,\"temperament\":10,\
         \"controversy\":11}"
    ));
    assert!(json.contains(
        "\"attributes\":{\"adaptability\":12,\"goalkeeping\":5,\"judging_player_ability\":5"
    ));
    assert!(json.contains(
        "\"preferences\":{\"attacking\":7,\"business\":7,\"directness\":7,\
         \"interference\":7,\"patience\":7,\"trigger_press\":7,\"resources\":7,\
         \"buying_players\":7,\"mind_games\":7,\"flexibility\":7,\
         \"hardness_of_training\":7,\"squad_rotation\":7,\"tempo\":7,\"width\":7}"
    ));
    assert!(json.contains(
        "\"unknown\":{\"entry_count\":1,\"r4\":1,\"r5\":1,\"r6\":1,\"r7\":1,\"r8\":1,\
         \"r9\":1,\"r10\":1,\"r11\":1,\"r12\":1,\"preference_slot_2\":1,\
         \"preference_slot_4\":1,\"preference_slot_5\":1,\"preference_slot_7\":1,\
         \"preference_slot_8\":1,\"preference_slot_12\":1,\"preference_slot_13\":1,\
         \"preference_slot_16\":1,\"preference_slot_17\":1,\"preference_slot_18\":1,\
         \"preference_slot_19\":1,\"preference_slot_20\":1,\"contract_e36\":0,\
         \"contract_e37\":1,\"contract_e38\":1,\"contract_e39\":1,\"contract_type\":null}"
    ));
    assert!(json.ends_with("}}"));
}

#[test]
fn a_row_without_a_block_or_a_record_exports_null_groups() {
    let staff = Staff {
        uid: 2002089550,
        unique_id: Some(2002089551),
        is_human_manager: true,
        name: None,
        first_name: None,
        last_name: None,
        common_name: None,
        full_name: None,
        legal_name: None,
        birth_date: None,
        age: None,
        nation_id: None,
        club_uid: 1487,
        club_name: String::new(),
        team_id: None,
        team_slot: None,
        job_code: None,
        listed_club_uid: None,
        listed_club_name: None,
        in_club_lists: false,
        list_indexes: Vec::new(),
        has_contract: false,
        wage: None,
        contract_start: None,
        contract_end: None,
        ability: None,
        personality: None,
        attributes: None,
        preferences: None,
        unknown: vec![None; UNKNOWN_KEYS.len()],
    };
    let json = staff.json_line();
    assert!(json.contains("\"club_name\":\"\",\"team_id\":null,\"team_slot\":null,\"job\":null,\"job_code\":null"));
    assert!(json.contains("\"list_indexes\":[],\"has_contract\":false,\"wage\":null"));
    assert!(json.contains(
        "\"ability\":{\"current\":null,\"potential\":null,\"potential_range_code\":null}"
    ));
    assert!(json.contains("\"personality\":{\"adaptability\":null,\"ambition\":null"));
    assert!(json.contains(
        "\"attributes\":{\"adaptability\":null,\"goalkeeping\":null,\"judging_player_ability\":null"
    ));
    assert!(json.contains(
        "\"preferences\":{\"attacking\":null,\"business\":null,\"directness\":null"
    ));
    assert!(json.contains(
        "\"unknown\":{\"entry_count\":null,\"r4\":null,\"r5\":null"
    ));
    assert!(json.contains("\"contract_e39\":null,\"contract_type\":null}}"));
}

/// A club with no teams, for the list rows a list pass and a club index build together.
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

/// A decoded person as a list row sees him: a uid and, when given, his name block.
fn listed_person(uid: u32, name: Option<&str>) -> PersonObject {
    PersonObject {
        header: 0,
        uid,
        unique_id: None,
        is_human_manager: false,
        person: name.map(|name| PersonBlock {
            start_offset: 0,
            name: Some(name.to_string()),
            first_name: None,
            last_name: None,
            common_name: None,
            full_name: None,
            legal_name: None,
            birth_date: None,
            age: None,
            nation_id: None,
            second_nation_ids: Vec::new(),
            home_grown_nation_ids: Vec::new(),
            home_grown_club_uids: Vec::new(),
            home_grown_club_names: Vec::new(),
            personality: Personality { values: [0; 8] },
            trait_bits: 0,
            traits: Vec::new(),
        }),
        block: None,
    }
}

#[test]
fn a_list_value_is_a_person_id_plus_one_with_zeros_and_players_dropped() {
    let pindexes: HashSet<u32> = [5u32].into_iter().collect();
    let mut counts = ListCounts::default();
    // Three lists: one holding person 10 beside a zero and player 5, one naming person 10
    // again, and one empty. A person two lists both name keeps both list numbers.
    let stored = vec![vec![11, 0, 6], vec![11], Vec::new()];
    let (lists, mut pairs) = split_lists(&stored, &pindexes, &mut counts);
    assert_eq!(lists, vec![vec![10u32], vec![10], Vec::new()]);
    pairs.sort();
    assert_eq!(pairs, vec![(10u32, vec![0u32, 1])]);
    assert_eq!(counts.list_values, 4);
    assert_eq!(counts.unset_list_values, 1);
    assert_eq!(counts.player_values_in_lists, 1);
}

#[test]
fn a_club_list_row_keeps_its_empty_lists_and_pairs_names_with_uids() {
    let clubs = ClubIndex::for_tests(vec![
        club(77, "Argentinos Juniors"),
        club(79, "CA Banfield"),
        club(90, "No Lists"),
    ]);
    let objects: HashMap<u32, PersonObject> = [
        (11u32, listed_person(14022241, Some("Javier Vilamitjana"))),
        // A person whose name block did not read keeps a null name, never a uid as a name.
        (12u32, listed_person(2002097796, None)),
        (13u32, listed_person(953921, Some("Mauro Adragna"))),
    ]
    .into_iter()
    .collect();
    let lists_by_club: HashMap<u32, Vec<Vec<u32>>> = [
        // Person 10 in the first list and the last, one person in the middle.
        (77u32, vec![vec![11, 12], vec![13], vec![11]]),
        // Person 14 has no staff object, so his list is emptied but still gets its rows.
        (79u32, vec![vec![14], Vec::new(), Vec::new()]),
        // A club that lists nobody has no rows at all.
        (90u32, vec![Vec::new(), Vec::new(), Vec::new()]),
    ]
    .into_iter()
    .collect();

    let rows = build_list_rows(&lists_by_club, &objects, &clubs);
    assert_eq!(rows.len(), 6, "three rows per club that lists somebody");
    let summary: Vec<(u32, u32, Vec<u32>, Vec<Option<String>>)> = rows
        .iter()
        .map(|row| {
            (
                row.club_uid,
                row.list_index,
                row.staff_uids.clone(),
                row.staff_names.clone(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                77,
                0,
                vec![14022241, 2002097796],
                vec![Some("Javier Vilamitjana".to_string()), None],
            ),
            (
                77,
                1,
                vec![953921],
                vec![Some("Mauro Adragna".to_string())],
            ),
            (
                77,
                2,
                vec![14022241],
                vec![Some("Javier Vilamitjana".to_string())],
            ),
            (79, 0, Vec::new(), Vec::new()),
            (79, 1, Vec::new(), Vec::new()),
            (79, 2, Vec::new(), Vec::new()),
        ]
    );
    assert_eq!(rows[0].club_name, "Argentinos Juniors");
    assert_eq!(rows[3].club_name, "CA Banfield");
    assert_eq!(
        rows[0].json_line(),
        "{\"club_uid\":77,\"club_name\":\"Argentinos Juniors\",\"list_index\":0,\
         \"staff_uids\":[14022241,2002097796],\
         \"staff_names\":[\"Javier Vilamitjana\",null]}"
    );
}
