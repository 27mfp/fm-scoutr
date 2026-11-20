use super::*;
use super::calendar::{Continuation, FixtureScan, collect_fixture_records, read_record};
use super::results::{ResultScan, collect_results, summary_header_is_sound, walk_summary_object};

fn layout() -> &'static FixtureCalendarLayout {
    &fm27::FIXTURE_CALENDAR
}

fn scan() -> FixtureScan<'static> {
    FixtureScan::new(layout(), 2028).expect("the layout describes two sentinels")
}

/// Writes fields at record-relative offsets, so a test states a record the way the layout
/// describes it rather than counting bytes by hand.
struct Record {
    buf: Vec<u8>,
    at: i64,
}

impl Record {
    fn new() -> Self {
        // Long enough for an anchor, its presence byte and a following record at 82.
        Record {
            buf: vec![0u8; 320],
            at: 16,
        }
    }

    fn at(mut self, at: i64) -> Self {
        self.at = at;
        self
    }

    fn u8(mut self, offset: i64, value: u8) -> Self {
        self.buf[(self.at + offset) as usize] = value;
        self
    }

    fn u16(mut self, offset: i64, value: u16) -> Self {
        let at = (self.at + offset) as usize;
        self.buf[at..at + 2].copy_from_slice(&value.to_le_bytes());
        self
    }

    fn u32(mut self, offset: i64, value: u32) -> Self {
        let at = (self.at + offset) as usize;
        self.buf[at..at + 4].copy_from_slice(&value.to_le_bytes());
        self
    }

    fn bytes(mut self, offset: i64, value: &[u8]) -> Self {
        let at = (self.at + offset) as usize;
        self.buf[at..at + value.len()].copy_from_slice(value);
        self
    }

    /// The bytes every accepted record needs: the marker, both sentinels, the kick-off date
    /// and both team ids.
    fn accepted(self, year: u16) -> Self {
        let first_sentinel_offset = layout().sentinel_offsets[0].0;
        let second_sentinel_offset = layout().sentinel_offsets[1].0;
        let first_value = layout().sentinel_offsets[0].1 as u8;
        let second_value = layout().sentinel_offsets[1].1 as u8;
        self.u8(layout().marker_byte_offset, layout().marker_byte_value as u8)
            .u8(first_sentinel_offset, first_value)
            .u8(second_sentinel_offset, second_value)
            .u16(layout().kick_off_date_offset, 1)
            .u16(layout().kick_off_date_offset + 2, year)
            .u32(layout().home_team_id_offset, 41_100)
            .u32(layout().away_team_id_offset, 41_245)
            .u8(layout().played_offset, 1)
    }
}

fn raw_at(span_offset: i64) -> RawFixture {
    RawFixture {
        span_offset,
        stage_id: Some(1),
        stadium_ordinal: None,
        home_team_id: 10,
        away_team_id: 20,
        packed_kick_off: 1,
        kick_off_year: 2027,
        season_start_year: Some(2026),
        referee_id: None,
        round_index: 0,
        played: true,
        date2: 0,
        phase: 0,
        leg: 0,
        r39_42: 0,
        match_rules_template: [1, 56, 0],
        r47_54: 0,
    }
}

#[test]
fn a_record_reads_its_stored_fields() {
    let record = Record::new()
        .accepted(2027)
        .u32(layout().stage_id_offset, MISSING_REFERENCE)
        .u32(layout().stadium_ordinal_offset, 5)
        .u16(layout().season_start_year_offset, 0)
        .u32(layout().referee_id_offset, 0)
        .bytes(layout().match_rules_template_offset, b"\x01\x38\x00");
    let raw = read_record(&record.buf, record.at, record.at, true, layout()).expect("fits");
    // A stored ground ordinal is one above the table ordinal a fixture joins through.
    assert_eq!(raw.stadium_ordinal, Some(4));
    assert_eq!(raw.stage_id, None);
    assert_eq!(raw.season_start_year, None);
    assert_eq!(raw.referee_id, None);
    assert_eq!(raw.match_rules_template, [1, 56, 0]);
    // A stored zero ground ordinal names no ground.
    let zero = Record::new()
        .accepted(2027)
        .u32(layout().stadium_ordinal_offset, 0);
    assert_eq!(
        read_record(&zero.buf, zero.at, zero.at, true, layout())
            .expect("fits")
            .stadium_ordinal,
        None
    );
}

#[test]
fn the_strict_scan_accepts_only_a_record_inside_the_year_window() {
    let scan = scan();
    let record = Record::new().accepted(2027);
    let mut considered = -1;
    let mut fixtures = Vec::new();
    let candidates =
        collect_fixture_records(&record.buf, 0, 0, &scan, &mut considered, &mut fixtures);
    assert_eq!(candidates, 1);
    assert_eq!(fixtures.len(), 1);
    assert_eq!(fixtures[0].span_offset, record.at);
    // The same window again finds nothing: the record now sits behind the high-water mark.
    collect_fixture_records(&record.buf, 0, 0, &scan, &mut considered, &mut fixtures);
    assert_eq!(fixtures.len(), 1);
    // A record dated before the clock's window is not a candidate at all.
    let old = Record::new().accepted(2019);
    let mut considered = -1;
    let mut fixtures = Vec::new();
    assert_eq!(
        collect_fixture_records(&old.buf, 0, 0, &scan, &mut considered, &mut fixtures),
        0
    );
    assert!(fixtures.is_empty());
}

#[test]
fn a_presence_byte_states_whether_the_next_record_was_played() {
    let scan = scan();
    let anchor = Record::new().accepted(2027);
    let anchor_raw = read_record(&anchor.buf, anchor.at, anchor.at, false, layout())
        .expect("the anchor fits");
    // A zero presence byte after the anchor's core states that the *following* record was
    // not played, whatever that record stores itself.
    let following_at = anchor.at + scan.core_end + 1 - layout().marker_byte_offset;
    let following = Record::new()
        .at(following_at)
        .accepted(2027);
    let mut buf = following.buf;
    let presence_at = (anchor.at + scan.core_end) as usize;
    buf[..presence_at].copy_from_slice(&anchor.buf[..presence_at]);
    buf[presence_at] = 0;
    let mut continuation = Continuation::EMPTY;
    continuation.reset(Some(&anchor_raw));
    let closed = continuation.advance(
        &buf,
        0,
        &scan,
        layout(),
        2028,
        Some(following_at),
    );
    assert!(closed);
    assert!(continuation.pending.is_empty(), "no middle record was framed");
    assert_eq!(continuation.pending_presence.len(), 1);
    assert!(!continuation.pending_presence[0].played);
    assert!(continuation.pending_scores.is_empty());
}

#[test]
fn a_counted_packet_scores_the_record_after_it() {
    let scan = scan();
    let anchor = Record::new().accepted(2027);
    let anchor_raw = read_record(&anchor.buf, anchor.at, anchor.at, false, layout())
        .expect("the anchor fits");
    let presence_at = anchor.at + scan.core_end;
    let header_at = presence_at + 1;
    let following_at = header_at + layout().secondary_header_bytes - layout().marker_byte_offset;
    let following = Record::new().at(following_at).accepted(2027);
    let mut buf = following.buf;
    buf[..presence_at as usize].copy_from_slice(&anchor.buf[..presence_at as usize]);
    buf[presence_at as usize] = 1;
    buf[header_at as usize] = layout().secondary_marker as u8;
    // A count of zero event rows, a basic score of 2-1 and the "no optional score" pair.
    buf[(header_at + layout().secondary_home_goals_offset) as usize] = 2;
    buf[(header_at + layout().secondary_away_goals_offset) as usize] = 1;
    buf[(header_at + layout().secondary_optional_home_goals_offset) as usize] =
        layout().secondary_missing_goals as u8;
    buf[(header_at + layout().secondary_optional_away_goals_offset) as usize] =
        layout().secondary_missing_goals as u8;
    let mut continuation = Continuation::EMPTY;
    continuation.reset(Some(&anchor_raw));
    let closed = continuation.advance(&buf, 0, &scan, layout(), 2028, Some(following_at));
    assert!(closed);
    assert_eq!(continuation.pending_presence.len(), 1);
    assert!(continuation.pending_presence[0].played);
    assert_eq!(continuation.pending_scores.len(), 1);
    assert_eq!(continuation.pending_scores[0].goals, Some((2, 1)));
}

#[test]
fn the_calendar_keeps_the_largest_run_and_counts_the_rest() {
    let fixtures: Vec<RawFixture> = [0, 10, 20, 1000, 1010, 2000]
        .into_iter()
        .map(raw_at)
        .collect();
    let bounds = cluster_bounds(&fixtures, 100);
    assert_eq!(bounds, vec![(0, 3), (3, 5), (5, 6)]);
    let split = split_span(&fixtures, 100, &HashSet::new());
    assert_eq!(split.clusters, 3);
    assert_eq!(split.kept.len(), 3);
    assert_eq!(split.strays.len(), 3);
    // Two runs of the same length leave the earlier one, so record order never decides.
    let tied: Vec<RawFixture> = [0, 10, 1000, 1010].into_iter().map(raw_at).collect();
    let split = split_span(&tied, 100, &HashSet::new());
    assert_eq!(
        split.kept.iter().map(|r| r.span_offset).collect::<Vec<_>>(),
        vec![0, 10]
    );
    // A cache record between calendar records belongs to neither and does not vote.
    let excluded: HashSet<i64> = [10].into_iter().collect();
    let split = split_span(&tied, 100, &excluded);
    assert_eq!(split.clusters, 2);
    assert_eq!(
        split.kept.iter().map(|r| r.span_offset).collect::<Vec<_>>(),
        vec![1000, 1010]
    );
    assert_eq!(split.strays.len(), 1);
    assert_eq!(split.strays[0].span_offset, 0);
}

#[test]
fn a_dropped_record_that_repeats_a_kept_one_costs_nothing() {
    let mut kept = raw_at(0);
    kept.home_team_id = 1;
    kept.away_team_id = 2;
    kept.packed_kick_off = 5;
    kept.kick_off_year = 2027;
    let mut copy = kept.clone();
    copy.span_offset = 100;
    let mut other = kept.clone();
    other.span_offset = 200;
    other.away_team_id = 3;
    assert_eq!(
        strays_without_a_copy(&[kept], &[copy, other]),
        1
    );
}

#[test]
fn a_ground_vote_needs_its_minimum_and_ties_go_to_the_lower_ordinal() {
    let mut counts: HashMap<(u32, Option<u16>), HashMap<u32, i64>> = HashMap::new();
    counts.insert((1, Some(2026)), [(3, 2), (5, 2)].into_iter().collect());
    counts.insert((2, Some(2026)), [(4, 1)].into_iter().collect());
    let modal = modal_ordinals(&counts, 5);
    assert!(modal.is_empty(), "below the minimum, no ground is a home ground");
    let modal = modal_ordinals(&counts, 2);
    assert_eq!(modal.get(&(1, Some(2026))), Some(&3));
    assert_eq!(modal.get(&(2, Some(2026))), None);
}

#[test]
fn the_sort_puts_undated_last_and_no_time_first() {
    let dated = DecodedFixture {
        raw: raw_at(0),
        date: Some(Date {
            year: 2027,
            month: 1,
            day: 1,
        }),
        kick_off_time: Some(0),
        home_club: None,
        away_club: None,
    };
    let later = DecodedFixture {
        kick_off_time: Some(60),
        ..DecodedFixture {
            raw: raw_at(0),
            date: dated.date,
            kick_off_time: None,
            home_club: None,
            away_club: None,
        }
    };
    let undated = DecodedFixture {
        raw: raw_at(0),
        date: None,
        kick_off_time: None,
        home_club: None,
        away_club: None,
    };
    assert!(sort_key(&dated) < sort_key(&later));
    assert!(sort_key(&later) < sort_key(&undated));
}

#[test]
fn a_kick_off_slot_past_midnight_names_no_time() {
    // Day one at slot zero is the first slot after midnight.
    assert_eq!(kick_off_minutes(1, layout()), Some(345));
    // The slot whose minutes reach a whole day names no time of day.
    let past_midnight = ((MINUTES_PER_DAY / layout().kick_off_slot_minutes
        - layout().kick_off_slot_offset) as u16)
        << TIME_SLOT_SHIFT;
    assert_eq!(kick_off_minutes(past_midnight, layout()), None);
}

#[test]
fn game_dates_decode_the_stored_day_of_the_year() {
    assert_eq!(
        date_from_words(1, 2027),
        Some(Date {
            year: 2027,
            month: 1,
            day: 1
        })
    );
    // Day 60 of a leap year is the 29th of February.
    assert_eq!(
        date_from_words(60, 2028),
        Some(Date {
            year: 2028,
            month: 2,
            day: 29
        })
    );
    assert_eq!(date_from_words(0, 2027), None);
    assert_eq!(date_from_words(1, 1900), None);
    assert_eq!(date_from_words(366, 2027), None);
}

#[test]
fn round_labels_name_only_the_codes_the_reference_names() {
    assert_eq!(round_label(7), "third_round");
    assert_eq!(round_label(16), "quarter_final");
    assert_eq!(round_label(19), "final");
    assert_eq!(round_label(3), "unknown");
}

fn result_record(home_goals: u8, away_goals: u8) -> Vec<u8> {
    let layout = &fm27::STAGE_RESULTS;
    let mut buf = vec![0u8; 64];
    let at = 4i64;
    let put_u8 = |buf: &mut Vec<u8>, offset: i64, value: u8| {
        buf[(at + offset) as usize] = value;
    };
    put_u8(&mut buf, layout.lead_byte_offset, layout.lead_byte_value as u8);
    put_u8(&mut buf, layout.home_goals_offset, home_goals);
    put_u8(&mut buf, layout.away_goals_offset, away_goals);
    put_u8(&mut buf, layout.r22_offset, 9);
    let at_index = |buf: &mut Vec<u8>, offset: i64, bytes: [u8; 4]| {
        let start = (at + offset) as usize;
        buf[start..start + 4].copy_from_slice(&bytes);
    };
    let date = [1u8, 0, 0xEB, 0x07]; // day one of 2027
    at_index(&mut buf, layout.date_offset, date);
    at_index(&mut buf, layout.stage_id_offset, 265u32.to_le_bytes());
    at_index(&mut buf, layout.home_team_id_offset, 41_100u32.to_le_bytes());
    at_index(&mut buf, layout.away_team_id_offset, 41_245u32.to_le_bytes());
    let sentinel = (layout.sentinel_value as u16).to_le_bytes();
    buf[(at + layout.sentinel_offset) as usize] = sentinel[0];
    buf[(at + layout.sentinel_offset + 1) as usize] = sentinel[1];
    buf[(at + layout.zero_byte_offset) as usize] = 0;
    buf
}

#[test]
fn a_result_record_needs_its_lead_byte_and_a_goal_within_the_ceiling() {
    let layout = &fm27::STAGE_RESULTS;
    let scan = ResultScan::new(layout).expect("the sentinel fits a u16");
    let mut results = Vec::new();
    let mut considered = -1;
    let candidates =
        collect_results(&result_record(2, 1), 0, 0, &scan, &mut considered, &mut results);
    assert_eq!(candidates, 1);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].home_goals, 2);
    assert_eq!(results[0].stage_id, 265);
    assert_eq!(results[0].r22, 9);
    assert_eq!(
        results[0].date,
        Date {
            year: 2027,
            month: 1,
            day: 1
        }
    );
    let mut results = Vec::new();
    let mut considered = -1;
    assert_eq!(
        collect_results(
            &result_record(layout.goals_maximum as u8 + 1, 0),
            0,
            0,
            &scan,
            &mut considered,
            &mut results
        ),
        1,
        "the candidate is judged, and turned away"
    );
    assert!(results.is_empty());
}

#[test]
fn a_result_counts_only_inside_the_calendar_and_the_stage_table() {
    let result = RawStageResult {
        date: Date {
            year: 2027,
            month: 3,
            day: 1,
        },
        stage_id: 265,
        home_team_id: 1,
        away_team_id: 2,
        home_goals: 0,
        away_goals: 0,
        r22: 0,
    };
    let stages: HashMap<u32, StageInfo> = [(265, StageInfo {
        competition_id: Some(1),
        round_code: None,
    })]
    .into_iter()
    .collect();
    let (earliest, latest) = (
        Date {
            year: 2027,
            month: 1,
            day: 1,
        },
        Date {
            year: 2027,
            month: 12,
            day: 31,
        },
    );
    assert!(result_in_scope(&result, &stages, earliest, latest));
    let other_stage: HashMap<u32, StageInfo> = HashMap::new();
    assert!(!result_in_scope(&result, &other_stage, earliest, latest));
    let late = Date {
        year: 2028,
        month: 1,
        day: 1,
    };
    assert!(!result_in_scope(&result, &stages, late, latest));
}

fn fixture_for_tests(home: u32, away: u32, played: bool) -> Fixture {
    Fixture {
        stage_id: Some(265),
        competition_id: Some(6_980),
        date: Some(Date {
            year: 2027,
            month: 1,
            day: 1,
        }),
        home_team_id: home,
        away_team_id: away,
        played,
        match_rules_template: [1, 56, 0],
        ..Fixture::for_home_ground(None, None, 0)
    }
}

fn raw_result(home: u32, away: u32, home_goals: u8, away_goals: u8) -> RawStageResult {
    RawStageResult {
        date: Date {
            year: 2027,
            month: 1,
            day: 1,
        },
        stage_id: 265,
        home_team_id: home,
        away_team_id: away,
        home_goals,
        away_goals,
        r22: 7,
    }
}

fn no_summaries() -> SummaryScores {
    SummaryScores {
        scores: HashMap::new(),
        lists_found: 0,
        lists_decoded: 0,
        records: 0,
        invalid_scores: 0,
    }
}

#[test]
fn a_contradicted_score_is_dropped_and_an_ambiguous_key_is_never_scored() {
    let fixtures = vec![
        fixture_for_tests(1, 2, true),
        fixture_for_tests(3, 4, true),
        fixture_for_tests(5, 6, false),
    ];
    let results = vec![
        raw_result(1, 2, 1, 0),
        // A second copy that disagrees leaves the match unscored rather than letting the
        // first or the second arrival settle it.
        raw_result(1, 2, 2, 0),
        raw_result(3, 4, 1, 1),
        // A match the calendar does not mark played never receives a score.
        raw_result(5, 6, 1, 1),
    ];
    let mut counts = ScoreCounts::default();
    let scored = apply_results(
        &fixtures,
        &results,
        &no_summaries(),
        &HashMap::new(),
        &mut counts,
    );
    assert_eq!(scored[0].home_goals, None);
    assert_eq!(scored[1].home_goals, Some(1));
    assert_eq!(scored[1].result_r22, Some(7));
    assert_eq!(scored[2].home_goals, None);
    assert_eq!(counts.disagreements, 1);
    assert_eq!(counts.for_unplayed, 1);

    // The same key twice in the calendar makes the join ambiguous, so neither is scored.
    let fixtures = vec![fixture_for_tests(1, 2, true), fixture_for_tests(1, 2, true)];
    let mut counts = ScoreCounts::default();
    let scored = apply_results(
        &fixtures,
        &[raw_result(1, 2, 1, 0)],
        &no_summaries(),
        &HashMap::new(),
        &mut counts,
    );
    assert_eq!(scored[0].home_goals, None);
    assert_eq!(scored[1].home_goals, None);
    assert_eq!(counts.ambiguous, 1);
}

#[test]
fn a_summary_fills_only_a_missing_score_and_a_poisoned_key_outranks_a_packet() {
    let key = (
        date_key(Date {
            year: 2027,
            month: 1,
            day: 1,
        }),
        6_980,
        1,
        2,
    );
    let mut summaries = no_summaries();
    summaries.scores.insert(key, Some((3, 2)));
    let fixtures = vec![fixture_for_tests(1, 2, true)];
    let mut counts = ScoreCounts::default();
    let scored = apply_results(&fixtures, &[], &summaries, &HashMap::new(), &mut counts);
    assert_eq!((scored[0].home_goals, scored[0].away_goals), (Some(3), Some(2)));
    assert_eq!(counts.summaries_used, 1);

    // A key the summaries disagreed about is poisoned, so a packet cannot revive it.
    let mut poisoned = no_summaries();
    poisoned.scores.insert(key, None);
    let packets: HashMap<usize, Option<ScorePair>> = [(0, Some((4, 4)))].into_iter().collect();
    let mut counts = ScoreCounts::default();
    let scored = apply_results(&fixtures, &[], &poisoned, &packets, &mut counts);
    assert_eq!(scored[0].home_goals, None);
    assert_eq!(counts.packets_used, 0);
}

/// A run of `rows` stage rows, numbered from one, with the fields the walk recognises.
fn stage_table(rows: u32) -> Vec<u8> {
    let layout = &fm27::STAGE_TABLE;
    let mut buf = vec![0u8; (i64::from(rows) * layout.row_bytes + 64) as usize];
    for step in 0..i64::from(rows) {
        let at = (step * layout.row_bytes) as usize;
        let stage_id = (step + 1) as u32;
        let put = |buf: &mut Vec<u8>, offset: i64, bytes: [u8; 4]| {
            let start = at + offset as usize;
            buf[start..start + 4].copy_from_slice(&bytes);
        };
        put(&mut buf, layout.previous_stage_id_offset, (stage_id - 1).to_le_bytes());
        put(&mut buf, layout.stage_id_offset, stage_id.to_le_bytes());
        put(&mut buf, layout.stage_id_copy_offset, stage_id.to_le_bytes());
        put(
            &mut buf,
            layout.competition_id_offset,
            (stage_id + 100).to_le_bytes(),
        );
        put(&mut buf, layout.round_offset, 7u32.to_le_bytes());
    }
    buf
}

#[test]
fn the_stage_table_is_found_by_a_chain_and_walked_row_by_row() {
    let layout = &fm27::STAGE_TABLE;
    let game_db = stage_table(layout.chain_rows as u32);
    assert_eq!(find_stage_table_start(&game_db, layout), Some(0));
    let index = read_stage_index(&game_db, layout).expect("the table reads");
    assert_eq!(index.stage_by_id.len(), layout.chain_rows as usize);
    assert_eq!(
        index.stage_by_id.get(&1),
        Some(&StageInfo {
            competition_id: Some(101),
            round_code: Some(7),
        })
    );
    // A row that does not decode resynchronises to the next one, and the gap is counted
    // rather than silently skipped.
    let mut holed = stage_table(layout.chain_rows as u32 + 1);
    let hole_at = (layout.row_bytes * 40 + layout.stage_id_copy_offset) as usize;
    for byte in &mut holed[hole_at..hole_at + 4] {
        *byte = 0xFF;
    }
    let (rows, gaps) = walk_stage_rows(&holed, 0, layout);
    // The one row the hole covers is stepped over, and every row after it is still read.
    assert_eq!(rows.len(), layout.chain_rows as usize);
    assert_eq!(gaps, 1);
}

#[test]
fn a_summary_object_states_its_rows_and_their_grammar() {
    let layout = &fm27::MATCH_SUMMARIES;
    let mut game_db = vec![0u8; 256];
    let at = 0i64;
    let header = at + layout.header_bytes;
    game_db[(at + layout.uid_offset) as usize..(at + layout.uid_offset + 4) as usize]
        .copy_from_slice(&9u32.to_le_bytes());
    game_db[(at + layout.uid_copy_offset) as usize..(at + layout.uid_copy_offset + 4) as usize]
        .copy_from_slice(&9u32.to_le_bytes());
    game_db[(at + layout.header_word_offset) as usize
        ..(at + layout.header_word_offset + 4) as usize]
        .copy_from_slice(&0u32.to_le_bytes());
    assert!(summary_header_is_sound(&game_db, at, layout));
    // A uid that disagrees with its copy is not a header.
    game_db[(at + layout.uid_copy_offset) as usize..(at + layout.uid_copy_offset + 4) as usize]
        .copy_from_slice(&10u32.to_le_bytes());
    assert!(!summary_header_is_sound(&game_db, at, layout));
    game_db[(at + layout.uid_copy_offset) as usize..(at + layout.uid_copy_offset + 4) as usize]
        .copy_from_slice(&9u32.to_le_bytes());

    // One row: the lead byte, the date, the competition and both teams, then a goal pair.
    game_db[(header + layout.lead_byte_offset) as usize] =
        layout.lead_byte_value as u8;
    let date = [1u8, 0, 0xEB, 0x07];
    game_db[(header + layout.date_offset) as usize..(header + layout.date_offset + 4) as usize]
        .copy_from_slice(&date);
    let word_at = |offset: i64, value: u32, game_db: &mut Vec<u8>| {
        let start = (header + offset) as usize;
        game_db[start..start + 4].copy_from_slice(&value.to_le_bytes());
    };
    word_at(layout.competition_id_offset, 6_980, &mut game_db);
    word_at(layout.home_team_id_offset, 41_100, &mut game_db);
    word_at(layout.away_team_id_offset, 41_245, &mut game_db);
    game_db[(header + layout.home_goals_offset) as usize] = 2;
    game_db[(header + layout.away_goals_offset) as usize] = 1;
    // The two trailing arrays are empty, and the object closes on a decodable date.
    let mut after = header + layout.record_bytes;
    for _ in 0..layout.trailing_array_count {
        game_db[after as usize..(after + 4) as usize].copy_from_slice(&0u32.to_le_bytes());
        after += 4;
    }
    game_db[after as usize..(after + 4) as usize].copy_from_slice(&date);
    let (rows, end) = walk_summary_object(&game_db, at, 1, layout).expect("the object closes");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, (2, 1));
    assert_eq!(end, after + 4);
    // A row whose lead byte is wrong ends the object rather than being read as a score.
    game_db[(header + layout.lead_byte_offset) as usize] = 2;
    assert!(walk_summary_object(&game_db, at, 1, layout).is_none());
}
