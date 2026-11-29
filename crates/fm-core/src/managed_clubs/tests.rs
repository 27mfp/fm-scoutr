use super::*;
use crate::clubs::Team;

fn layouts() -> ManagedClubLayouts {
    managed_club_layouts(27).expect("FM27 registers the managed-club layouts")
}

/// A club with one team, so a chain record's team id resolves to it.
fn club(uid: u32, name: &str, short_name: &str, team_id: u32) -> Club {
    Club {
        uid,
        name: name.to_string(),
        short_name: short_name.to_string(),
        nation_id: None,
        fa_nation_id: 0,
        city_id: None,
        teams: vec![Team {
            team_id,
            slot: 1,
            club_uid: uid,
            is_affiliate: false,
        }],
        parent_club_uid: None,
        parent_club_name: None,
        reputation: None,
        last_league_position: None,
        unique_id: None,
        gender: None,
    }
}

/// One game date word: the day of the year and the year, as the save stores it.
fn date_word(day_of_year: u16, year: u16) -> [u8; 4] {
    let mut word = [0u8; 4];
    word[..2].copy_from_slice(&day_of_year.to_le_bytes());
    word[2..].copy_from_slice(&year.to_le_bytes());
    word
}

/// Write one length-prefixed string at `at`, and give the offset its text ends at.
fn write_string(buf: &mut [u8], at: i64, text: &str) -> i64 {
    let bytes = text.as_bytes();
    buf[at as usize..at as usize + 4].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf[at as usize + 4..at as usize + 4 + bytes.len()].copy_from_slice(bytes);
    at + 4 + bytes.len() as i64
}

/// A summary holding each string, then `uid` right after the last one.
fn summary_section(strings: &[&str], uid: u32, layout: &SummaryStringsLayout) -> Vec<u8> {
    let mut buf = vec![0u8; layout.strings_start_offset as usize + 256];
    let mut at = layout.strings_start_offset;
    for text in strings {
        at = write_string(&mut buf, at, text);
    }
    buf[at as usize..at as usize + 4].copy_from_slice(&uid.to_le_bytes());
    buf
}

/// The contract record tag, its selector at the layout's distance, a team id and a wage.
fn write_chain_record(
    buf: &mut [u8],
    at: i64,
    selector: u32,
    team_id: u32,
    layout: &ContractLayout,
) {
    buf[at as usize..at as usize + layout.tag.len()].copy_from_slice(layout.tag);
    let selector_at = (at + layout.selector_offset) as usize;
    buf[selector_at..selector_at + 4].copy_from_slice(&selector.to_le_bytes());
    let team_at = (at + layout.team_id_offset) as usize;
    buf[team_at..team_at + 4].copy_from_slice(&team_id.to_le_bytes());
    let wage_at = (at + layout.wage_offset) as usize;
    buf[wage_at..wage_at + 4].copy_from_slice(&1_000u32.to_le_bytes());
}

/// A parsed tail for the record at `at`, ending on `end`, and the tag offset it belongs to.
fn write_tail(
    buf: &mut [u8],
    tag_at: i64,
    event_count: u32,
    end: [u8; 4],
    layout: &ContractLayout,
) {
    let tail_at = tag_at - layout.tail_base_offset;
    buf[tail_at as usize] = 0;
    buf[tail_at as usize + 1] = 0;
    buf[(tail_at + layout.tail_sentinel_byte_offset) as usize] =
        layout.tail_sentinel_byte_value as u8;
    let word_at = (tail_at + layout.tail_sentinel_word_offset) as usize;
    buf[word_at..word_at + 4]
        .copy_from_slice(&(layout.tail_sentinel_word_value as u32).to_le_bytes());
    let count_at = (tail_at + layout.tail_event_count_offset) as usize;
    buf[count_at..count_at + 4].copy_from_slice(&event_count.to_le_bytes());
    let end_at = (tail_at + layout.tail_end_offset) as usize;
    buf[end_at..end_at + 4].copy_from_slice(&end);
}

#[test]
fn the_summary_scan_reads_non_overlapping_strings_and_skips_the_rest() {
    let layout = &layouts().summary_strings;
    let summary = summary_section(&["Carlos Silva", "Benfica"], 1487, layout);
    assert_eq!(
        scan_summary_strings(&summary, layout),
        vec![
            SummaryString {
                length_offset: 8,
                end_offset: 24,
                text: "Carlos Silva".to_string(),
            },
            SummaryString {
                length_offset: 24,
                end_offset: 35,
                text: "Benfica".to_string(),
            },
        ]
    );
    // A length outside the layout's range is no string, and the walk advances one byte.
    let mut wrong = vec![0u8; 64];
    wrong[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert!(scan_summary_strings(&wrong, layout).is_empty());
    // Bytes that are not UTF-8 or hold a character below the floor are no string either.
    let mut binary = vec![0u8; 64];
    binary[8..12].copy_from_slice(&3u32.to_le_bytes());
    binary[12..15].copy_from_slice(&[0xff, 0xfe, 0x7f]);
    assert!(scan_summary_strings(&binary, layout).is_empty());
}

#[test]
fn a_link_needs_the_club_uid_right_after_a_matching_short_name() {
    let layouts = layouts();
    let clubs = ClubIndex::for_tests(vec![
        club(1487, "SL Benfica", "Benfica", 500),
        club(20, "Chelsea", "Chelsea", 600),
    ]);
    let summary = summary_section(&["Carlos Silva", "Benfica"], 1487, layouts.summary_strings);
    let links = summary_links(&summary, layouts.summary_strings, &clubs);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].club.uid, 1487);
    assert_eq!(links[0].manager_name.as_deref(), Some("Carlos Silva"));

    // A name that does not touch the short name is not the manager's: here a stray word keeps
    // them apart.
    let mut apart = vec![0u8; layouts.summary_strings.strings_start_offset as usize + 128];
    let name_end = write_string(&mut apart, 8, "Carlos Silva");
    apart[name_end as usize] = 0xff;
    let short_end = write_string(&mut apart, 40, "Benfica");
    apart[short_end as usize..short_end as usize + 4].copy_from_slice(&1487u32.to_le_bytes());
    let links = summary_links(&apart, layouts.summary_strings, &clubs);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].manager_name, None);

    // A uid whose club has another short name links nothing.
    let mismatched = summary_section(&["Carlos Silva", "Benfica"], 20, layouts.summary_strings);
    assert!(summary_links(&mismatched, layouts.summary_strings, &clubs).is_empty());
}

#[test]
fn the_best_chain_record_wins_by_tail_then_end_then_file_order() {
    let layouts = layouts();
    let contract = layouts.contracts;
    let clubs = ClubIndex::for_tests(vec![
        club(10, "Alpha", "Alpha", 500),
        club(20, "Beta", "Beta", 600),
    ]);
    let clock = Date {
        year: 2026,
        month: 11,
        day: 10,
    };
    let selector = 4242u32;
    let mut buf = vec![0u8; 40_000];
    // A record with a tail ending in 2030, at team 500.
    let tailed = 4_000i64;
    write_chain_record(&mut buf, tailed, selector, 500, contract);
    write_tail(&mut buf, tailed, 0, date_word(60, 2030), contract);
    // A record with no tail at all, at team 600.
    let untailed = 20_000i64;
    write_chain_record(&mut buf, untailed, selector, 600, contract);

    let found =
        chain_record_club(&buf, selector, &clubs, clock, contract).expect("the buffer fits");
    assert_eq!(
        found.map(|found| found.uid),
        Some(10),
        "a tailed record wins"
    );

    // A later end beats an earlier one among tailed records.
    let later = 9_000i64;
    write_chain_record(&mut buf, later, selector, 600, contract);
    write_tail(&mut buf, later, 0, date_word(60, 2032), contract);
    let found =
        chain_record_club(&buf, selector, &clubs, clock, contract).expect("the buffer fits");
    assert_eq!(found.map(|found| found.uid), Some(20));

    // An end before the in-game date removes the record from the running, so the untailed one
    // at the other club is all that is left; a record whose team resolves to no club never
    // competes.
    let mut ended = buf.clone();
    write_tail(&mut ended, tailed, 0, date_word(60, 2020), contract);
    write_tail(&mut ended, later, 0, date_word(60, 2019), contract);
    let found =
        chain_record_club(&ended, selector, &clubs, clock, contract).expect("the buffer fits");
    assert_eq!(found.map(|found| found.uid), Some(20));
    let mut stranger = ended.clone();
    write_chain_record(&mut stranger, untailed, selector, 999, contract);
    assert_eq!(
        chain_record_club(&stranger, selector, &clubs, clock, contract)
            .expect("the buffer fits")
            .map(|found| found.uid),
        None
    );

    // A selector with no record leaves no club.
    assert_eq!(
        chain_record_club(&buf, 77, &clubs, clock, contract)
            .expect("the buffer fits")
            .map(|found| found.uid),
        None
    );
    // The tag has to sit exactly `selector_offset` bytes before the selector: the same word
    // elsewhere is not a record.
    let mut shifted = vec![0u8; 40_000];
    let at = 4_000usize;
    shifted[at + contract.selector_offset as usize..at + contract.selector_offset as usize + 4]
        .copy_from_slice(&selector.to_le_bytes());
    assert_eq!(
        chain_record_club(&shifted, selector, &clubs, clock, contract)
            .expect("the buffer fits")
            .map(|found| found.uid),
        None
    );
}

#[test]
fn a_matching_record_that_runs_past_the_section_is_an_error() {
    let layouts = layouts();
    let contract = layouts.contracts;
    let clubs = ClubIndex::for_tests(Vec::new());
    let clock = Date {
        year: 2026,
        month: 11,
        day: 10,
    };
    // The tag sits where the selector is found, so the record's own fields run past the end.
    let mut buf = vec![0u8; 40];
    let at = 30usize;
    buf[at..at + contract.tag.len()].copy_from_slice(contract.tag);
    let selector_at = at + contract.selector_offset as usize;
    buf[selector_at..selector_at + 4].copy_from_slice(&4242u32.to_le_bytes());
    assert!(chain_record_club(&buf, 4242, &clubs, clock, contract).is_err());
}

#[test]
fn the_manager_header_is_the_doubled_uid_or_else_the_only_human_one() {
    let layouts = layouts();
    let humans = layouts.humans;
    let staff = layouts.staff;
    let selector = 77u32;
    // One header for person 76, with the doubled uid and the human kind.
    let mut buf = vec![0u8; 512];
    let at = 100usize;
    buf[at..at + 4].copy_from_slice(&76u32.to_le_bytes());
    buf[at + humans.person_uid_offset as usize..at + humans.person_uid_offset as usize + 4]
        .copy_from_slice(&2_002_089_550u32.to_le_bytes());
    buf[at + humans.person_uid_copy_offset as usize
        ..at + humans.person_uid_copy_offset as usize + 4]
        .copy_from_slice(&2_002_089_550u32.to_le_bytes());
    buf[at + staff.kind_offset as usize] = staff.human_kind as u8;
    assert_eq!(
        manager_staff_uid(&buf, selector, humans, staff),
        Some(2_002_089_550)
    );

    // A second header with another uid leaves two candidates, so only the human one answers.
    let mut two = buf.clone();
    let other = 300usize;
    two[other..other + 4].copy_from_slice(&76u32.to_le_bytes());
    two[other + humans.person_uid_offset as usize..other + humans.person_uid_offset as usize + 4]
        .copy_from_slice(&11u32.to_le_bytes());
    two[other + humans.person_uid_copy_offset as usize
        ..other + humans.person_uid_copy_offset as usize + 4]
        .copy_from_slice(&11u32.to_le_bytes());
    assert_eq!(
        manager_staff_uid(&two, selector, humans, staff),
        Some(2_002_089_550)
    );

    // A header whose two words differ is not a header, and one whose uid is a sentinel names
    // nobody; with neither left, the answer is None.
    let mut odd = buf.clone();
    odd[at + humans.person_uid_copy_offset as usize] = 5;
    assert_eq!(manager_staff_uid(&odd, selector, humans, staff), None);
    let mut sentinel = buf;
    let at_uid = at + humans.person_uid_offset as usize;
    sentinel[at_uid..at_uid + 4].copy_from_slice(&MISSING_REFERENCE.to_le_bytes());
    sentinel[at_uid + 4..at_uid + 8].copy_from_slice(&MISSING_REFERENCE.to_le_bytes());
    assert_eq!(manager_staff_uid(&sentinel, selector, humans, staff), None);
}

#[test]
fn the_first_human_names_the_selector_and_nothing_when_there_is_none() {
    let layouts = layouts();
    let humans = layouts.humans;
    let mut buf = vec![0u8; 64];
    assert_eq!(
        first_human(&buf, humans).expect("the section is long enough"),
        None
    );
    buf[humans.human_count_offset as usize..humans.human_count_offset as usize + 2]
        .copy_from_slice(&1u16.to_le_bytes());
    buf[humans.first_selector_offset as usize..humans.first_selector_offset as usize + 4]
        .copy_from_slice(&77u32.to_le_bytes());
    assert_eq!(
        first_human(&buf, humans).expect("the section is long enough"),
        Some((1, 77))
    );
    // A section that ends before the count cannot be answered.
    assert!(first_human(&buf[..4], humans).is_err());
}

#[test]
fn the_scouting_budget_is_the_one_candidate_that_passes_its_bounds() {
    let layouts = layouts();
    let humans = layouts.humans;
    assert!(!humans.scouting_budget_marker.is_empty(), "FM27 places one");
    /// Write one candidate marker, its date and its pair of budgets at `at`.
    fn write_candidate(
        buf: &mut [u8],
        at: i64,
        layout: &HumansLayout,
        budget: u32,
        remaining: u32,
    ) {
        let date = date_word(60, 2030);
        let date_at = (at + layout.scouting_date_offset) as usize;
        buf[date_at..date_at + 4].copy_from_slice(&date);
        buf[at as usize..at as usize + layout.scouting_budget_marker.len()]
            .copy_from_slice(layout.scouting_budget_marker);
        let budget_at = (at + layout.scouting_budget_offset) as usize;
        buf[budget_at..budget_at + 4].copy_from_slice(&budget.to_le_bytes());
        let remaining_at = (at + layout.scouting_remaining_offset) as usize;
        buf[remaining_at..remaining_at + 4].copy_from_slice(&remaining.to_le_bytes());
    }
    let mut buf = vec![0u8; 512];
    write_candidate(&mut buf, 100, humans, 5_000_000, 4_000_000);
    assert_eq!(scouting_budget(&buf, humans), Some((5_000_000, 4_000_000)));
    // A budget of zero is no candidate at all.
    let mut zero = vec![0u8; 512];
    write_candidate(&mut zero, 100, humans, 0, 0);
    assert_eq!(scouting_budget(&zero, humans), None);
    // Two candidates holding money make the answer ambiguous.
    let mut two = buf.clone();
    write_candidate(&mut two, 300, humans, 1_000, 500);
    assert_eq!(scouting_budget(&two, humans), None);
    // What is left cannot exceed the season's budget.
    let mut overspent = vec![0u8; 512];
    write_candidate(&mut overspent, 100, humans, 1_000, 2_000);
    assert_eq!(scouting_budget(&overspent, humans), None);
    // A marker whose words do not all fit inside the section is not a candidate.
    let mut cut = vec![0u8; 512];
    let last = 420i64;
    write_candidate(&mut cut, last, humans, 1_000_000, 1);
    assert_eq!(
        scouting_budget(
            &cut[..(last + humans.scouting_remaining_offset) as usize],
            humans
        ),
        None
    );
    // A build whose layout places no marker reads no budget.
    let no_marker = &fm26::HUMANS;
    assert!(no_marker.scouting_budget_marker.is_empty());
    assert_eq!(scouting_budget(&buf, no_marker), None);
}

#[test]
fn json_carries_every_key_and_null_where_a_value_is_absent() {
    let row = ManagedClub {
        club_uid: 1487,
        club_name: "SL Benfica".to_string(),
        club_short_name: "Benfica".to_string(),
        manager_name: None,
        manager_staff_uid: None,
        balance: None,
        scouting_budget: None,
        scouting_budget_remaining: None,
    };
    assert_eq!(
        row.json_line(),
        "{\"club_uid\":1487,\"club_name\":\"SL Benfica\",\"club_short_name\":\"Benfica\",\
         \"manager_name\":null,\"manager_staff_uid\":null,\"balance\":null,\
         \"scouting_budget\":null,\"scouting_budget_remaining\":null}"
    );
    let full = ManagedClub {
        manager_name: Some("Carlos Silva".to_string()),
        manager_staff_uid: Some(2_002_089_550),
        balance: Some(-91_685_949),
        scouting_budget: Some(5_000_000),
        scouting_budget_remaining: Some(4_000_000),
        ..row
    };
    assert_eq!(
        full.json_line(),
        "{\"club_uid\":1487,\"club_name\":\"SL Benfica\",\"club_short_name\":\"Benfica\",\
         \"manager_name\":\"Carlos Silva\",\"manager_staff_uid\":2002089550,\
         \"balance\":-91685949,\"scouting_budget\":5000000,\
         \"scouting_budget_remaining\":4000000}"
    );
}
