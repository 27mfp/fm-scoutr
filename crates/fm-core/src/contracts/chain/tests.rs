use super::*;
use crate::layouts::fm27;

/// A chain tail with its signature and stored event count, at `at`.
fn write_tail(buf: &mut [u8], at: usize, event_count: u32, contract_type: u8) {
    let layout = &fm27::CONTRACTS;
    let at = at as i64;
    buf[(at + layout.tail_sentinel_byte_offset) as usize] = 3;
    buf[(at + layout.tail_sentinel_word_offset) as usize..][..4]
        .copy_from_slice(&4u32.to_le_bytes());
    buf[(at + layout.tail_event_count_offset) as usize..][..4]
        .copy_from_slice(&event_count.to_le_bytes());
    // A readable end date (day 60 of 2030) and the tail's codes.
    buf[(at + layout.tail_end_offset) as usize..][..4]
        .copy_from_slice(&(60u32 | (2030u32 << 16)).to_le_bytes());
    buf[(at + layout.tail_squad_status_offset) as usize] = 0;
    buf[(at + layout.tail_e37_offset) as usize] = 1;
    buf[(at + layout.tail_e38_offset) as usize] = 2;
    buf[(at + layout.tail_e39_offset) as usize] = 3;
    // The clause table's marker for zero clauses, then the head's gate and type.
    let base = at;
    write_clause_table(buf, base, 0, contract_type);
}

/// A clause table with `count` clauses whose marker holds the all-FF form, and a head.
fn write_clause_table(buf: &mut [u8], base: i64, count: u8, contract_type: u8) {
    let layout = &fm27::CONTRACTS;
    let ff_at = (base + layout.clause_ff_offset) as usize;
    buf[ff_at..ff_at + layout.clause_ff_count as usize].fill(0xff);
    buf[(base + layout.clause_count_offset) as usize] = count;
    let head_at = (base + layout.head_gate_offset) as usize;
    buf[head_at..head_at + 2].copy_from_slice(&(layout.head_gate_value as u16).to_le_bytes());
    buf[head_at + 2] = contract_type;
}

/// An index with no clubs, for the decoders that only need a team-to-club join.
fn empty_club_index() -> ClubIndex {
    ClubIndex::for_tests(Vec::new())
}

#[test]
fn the_tail_locator_walks_counts_and_rejects_a_wrong_stored_count() {
    let layout = &fm27::CONTRACTS;
    let decoder = ContractDecoder::new(layout, &empty_club_index());
    let tag = 20000usize;
    // A tail whose event count is zero sits directly behind the tag.
    let mut buf = vec![0u8; 40000];
    write_tail(&mut buf, tag - layout.tail_base_offset as usize, 0, 1);
    assert_eq!(
        decoder.locate_tail(&buf, tag as i64),
        Some(tag as i64 - layout.tail_base_offset)
    );
    // A stored count that disagrees with the candidate's distance is not a tail.
    let mut wrong = buf.clone();
    let tail_at = tag as i64 - layout.tail_base_offset;
    wrong[(tail_at + layout.tail_event_count_offset) as usize..][..4]
        .copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(decoder.locate_tail(&wrong, tag as i64), None);
    // With no zero-count tail, the right tail one step further back is found.
    let mut stepped = vec![0u8; 40000];
    let second = tail_at - layout.tail_step_bytes;
    write_tail(&mut stepped, second as usize, 1, 1);
    // The clause marker written by write_tail belongs to the tail it frames, so the
    // second tail's own block is what the locator must find.
    assert_eq!(decoder.locate_tail(&stepped, tag as i64), Some(second));
    // A tag that leaves no room for a tail has none.
    assert_eq!(decoder.locate_tail(&buf, 10), None);
}

#[test]
fn a_chain_record_reads_its_terms_and_contract_type() {
    let layout = &fm27::CONTRACTS;
    let decoder = ContractDecoder::new(layout, &empty_club_index());
    let tag = 20000usize;
    let mut buf = vec![0u8; 40000];
    let tail_at = tag - layout.tail_base_offset as usize;
    write_tail(&mut buf, tail_at, 0, 7);
    // The record's own fields: selector word, team id, wage and start date.
    let team_id = 4242u32;
    buf[tag + layout.team_id_offset as usize..][..4]
        .copy_from_slice(&team_id.to_le_bytes());
    buf[tag + layout.wage_offset as usize..][..4].copy_from_slice(&1000u32.to_le_bytes());
    buf[(tag as i64 + layout.start_offset) as usize..][..4]
        .copy_from_slice(&(1u32 | (2025u32 << 16)).to_le_bytes());
    let record = decoder
        .decode_chain_record(&buf, tag as i64)
        .expect("the record fits");
    assert_eq!(record.team_id, team_id);
    assert_eq!(record.wage, 1000);
    assert_eq!(
        record.start,
        Some(Date {
            year: 2025,
            month: 1,
            day: 1
        })
    );
    // Day 60 of 2030 is 1 March.
    assert_eq!(
        record.end,
        Some(Date {
            year: 2030,
            month: 3,
            day: 1
        })
    );
    assert_eq!(
        record.tail,
        Some(ContractTail {
            squad_status: 0,
            e37: 1,
            e38: 2,
            e39: 3,
            at: tail_at as i64,
            clauses: Some((tail_at as i64, 0)),
        })
    );
    assert_eq!(record.contract_type, Some(7));
    assert_eq!(record.club_uid, None, "no club index maps the team");
    assert!(record.has_terms());

    // A record with no tail has no terms and no type.
    let mut untailed = vec![0u8; 40000];
    untailed[tag + layout.team_id_offset as usize..][..4]
        .copy_from_slice(&team_id.to_le_bytes());
    let record = decoder
        .decode_chain_record(&untailed, tag as i64)
        .expect("the record fits");
    assert!(!record.has_terms());
    assert_eq!(record.contract_type, None);
    assert_eq!(record.end, None);

    // A head whose gate word is not the layout's leaves the type unread.
    let mut no_head = vec![0u8; 40000];
    write_tail(&mut no_head, tail_at, 0, 7);
    no_head[(tail_at as i64 + layout.head_gate_offset) as usize] = 0;
    let record = decoder
        .decode_chain_record(&no_head, tag as i64)
        .expect("the record fits");
    assert!(record.has_terms());
    assert_eq!(record.contract_type, None);
}

#[test]
fn the_fallback_clause_locator_frames_a_table_with_bonus_lists() {
    let layout = &fm27::CONTRACTS;
    let decoder = ContractDecoder::new(layout, &empty_club_index());
    // One clause, an award list holding one award, and the trailer: the fast locator
    // cannot see this table because its marker is not where a table with empty bonus
    // lists would sit.
    let tail_at = 30000i64;
    let mut buf = vec![0u8; 40000];
    buf[tail_at as usize..][..4]
        .copy_from_slice(&(60u32 | (2030u32 << 16)).to_le_bytes());
    let trailer_start = tail_at - layout.clause_trailer_bytes;
    buf[trailer_start as usize..][..layout.clause_trailer_bytes as usize].fill(0);
    let award_flag_at = trailer_start - layout.clause_award_item_bytes * 1
        - layout.clause_award_count_bytes
        - layout.clause_award_flag_bytes;
    buf[(award_flag_at + layout.clause_award_flag_bytes - 1) as usize] = 1;
    let award_count_at = award_flag_at + layout.clause_award_flag_bytes;
    buf[award_count_at as usize..][..4].copy_from_slice(&1u32.to_le_bytes());
    let award_item_at = award_count_at + layout.clause_award_count_bytes;
    buf[award_item_at as usize..award_item_at as usize + 2].copy_from_slice(b"\x01\x00");
    // The competition list holds nothing, so its count byte sits right before the award
    // list's flag, and one clause ends just before that.
    let entries_end = award_flag_at - layout.clause_competition_count_bytes;
    buf[entries_end as usize] = 0;
    let base = entries_end - layout.clause_entries_offset - layout.clause_entry_bytes;
    let ff_at = (base + layout.clause_ff_offset) as usize;
    buf[ff_at..ff_at + layout.clause_ff_count as usize].fill(0xff);
    buf[(base + layout.clause_count_offset) as usize] = 1;
    // The clause entries themselves, which the locator only steps over. Their second
    // word is nonzero so that a table with one fewer clause cannot frame itself in
    // front of this one: such a table would need its count byte there to be zero.
    buf[(base + layout.clause_entries_offset) as usize..entries_end as usize].fill(0x11);
    // The fast locator finds nothing here.
    assert_eq!(decoder.locate_clause_base(&buf, tail_at), None);
    assert_eq!(
        decoder.locate_clause_base_fallback(&buf, tail_at),
        Some((base, 1))
    );
}

