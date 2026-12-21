use super::*;
use crate::clubs::{Club, Team};
use crate::layouts::fm27;

fn synthetic_game_db(record_base: usize, with_marker: bool) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(fm27::NAME_POOLS.signature);
    buf.extend_from_slice(&2u32.to_le_bytes());
    for (id, name) in [(0u32, b"John".as_slice()), (1, b"Jane".as_slice())] {
        buf.extend_from_slice(&id.to_le_bytes());
        buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
        buf.extend_from_slice(name);
    }
    buf.extend_from_slice(&1u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&5u32.to_le_bytes());
    buf.extend_from_slice(b"Smith");
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.resize(record_base, 0);
    buf.resize(record_base + 1024, 0);
    write_record(&mut buf, record_base);
    if !with_marker {
        buf[record_base + 102..record_base + 106].fill(0);
    }
    buf
}

fn write_record(buf: &mut [u8], base: usize) {
    let write_u16 = |buf: &mut [u8], at: usize, value: u16| {
        buf[at..at + 2].copy_from_slice(&value.to_le_bytes());
    };
    buf[base - 19..base + 122].fill(0);
    buf[base - 19..base - 15].copy_from_slice(&777u32.to_le_bytes());
    buf[base - 15..base - 11].copy_from_slice(&1000u32.to_le_bytes());
    buf[base - 11..base - 7].copy_from_slice(&1000u32.to_le_bytes());
    buf[base - 7] = 2;
    write_u16(buf, base - 6, 8000);
    write_u16(buf, base - 4, 9000);
    write_u16(buf, base - 2, 8500);
    write_u16(buf, base, 140);
    write_u16(buf, base + 2, 160);
    buf[base + 8] = 155;
    buf[base + 16..base + 20].copy_from_slice(&555u32.to_le_bytes());
    for (index, rating) in [20, 17, 15, 14, 18, 10, 11, 12, 13, 9, 8, 7, 6, 5, 4]
        .into_iter()
        .enumerate()
    {
        buf[base + 24 + index] = rating;
    }
    for (index, byte) in buf[base + 39..base + 93].iter_mut().enumerate() {
        *byte = (index as u8 % 40) + 1;
    }
    buf[base + 39 + 24] = 8;
    buf[base + 39 + 25] = 60;
    buf[base + 93..base + 97].copy_from_slice(&1500000u32.to_le_bytes());
    buf[base + 98..base + 102].copy_from_slice(&(60u32 | (2000u32 << 16)).to_le_bytes());
    buf[base + 102..base + 106].copy_from_slice(b"\x01\x00l\x07");
    write_u16(buf, base + 106, 9800);
    write_u16(buf, base + 110, 9900);
    buf[base + 121] = 181;
}

fn write_person_block(buf: &mut [u8], birth: usize, trait_bits: u64, with_relations: bool) {
    let name_block = birth - 27;
    buf[name_block..birth - 4].fill(0);
    buf[name_block..name_block + 8].copy_from_slice(&trait_bits.to_le_bytes());
    buf[name_block + 8..name_block + 12].copy_from_slice(&0u32.to_le_bytes());
    buf[name_block + 13..name_block + 17].copy_from_slice(&0u32.to_le_bytes());
    buf[name_block + 18..name_block + 22].copy_from_slice(&MISSING_REFERENCE.to_le_bytes());
    buf[birth - 4..birth].copy_from_slice(&0u32.to_le_bytes());
    buf[birth..birth + 4].copy_from_slice(&(60u32 | (2000u32 << 16)).to_le_bytes());
    buf[birth + 15..birth + 22].fill(0);
    buf[birth + 14..birth + 16].copy_from_slice(&12u16.to_le_bytes());
    buf[birth + 22..birth + 30].copy_from_slice(&[10, 20, 5, 15, 16, 11, 13, 8]);
    if with_relations {
        buf[birth + 38] = 1;
        buf[birth + 39] = 3;
        // Entry 0: second nation 700, qualifier 15, sentinel 255.
        buf[birth + 40..birth + 44].copy_from_slice(&700u32.to_le_bytes());
        buf[birth + 50..birth + 52].copy_from_slice(&0x0908u16.to_le_bytes());
        buf[birth + 52] = 15;
        buf[birth + 55] = 255;
        // Entry 1: second nation 700 again (deduplicated).
        buf[birth + 56..birth + 60].copy_from_slice(&700u32.to_le_bytes());
        buf[birth + 66..birth + 68].copy_from_slice(&0x0908u16.to_le_bytes());
        buf[birth + 68] = 100;
        buf[birth + 71] = 255;
        // Entry 2: home-grown nation 800.
        buf[birth + 72..birth + 76].copy_from_slice(&800u32.to_le_bytes());
        buf[birth + 82..birth + 84].copy_from_slice(&0x4608u16.to_le_bytes());
        buf[birth + 84] = 15;
        buf[birth + 87] = 255;
        // Entry 3: home-grown club index 0, which resolves to club uid 555. Entry 4 is
        // the same index again, which the reference deduplicates.
        for entry in [3usize, 4] {
            let at = birth + 40 + entry * 16;
            buf[at..at + 4].copy_from_slice(&0u32.to_le_bytes());
            buf[at + 10..at + 12].copy_from_slice(&0x4801u16.to_le_bytes());
            buf[at + 12] = 15;
            buf[at + 15] = 255;
        }
        buf[birth + 39] = 5;
    } else {
        buf[birth + 38] = 0;
        buf[birth + 39] = 0;
    }
}

/// One club whose only team is 555, the team the synthetic player is registered with.
fn test_clubs() -> ClubIndex {
    ClubIndex::for_tests(vec![Club {
        uid: 555,
        name: "Synthetic FC".into(),
        short_name: "Synthetic".into(),
        nation_id: Some(12),
        fa_nation_id: 12,
        city_id: Some(34),
        teams: vec![Team {
            team_id: 555,
            slot: 0,
            club_uid: 555,
            is_affiliate: false,
        }],
        parent_club_uid: None,
        parent_club_name: None,
        reputation: Some(4321),
        last_league_position: Some(7),
        unique_id: Some(99),
        gender: Some(0),
    }])
}

fn decoder<'a>(pools: &'a NamePools, clubs: &'a ClubIndex) -> PlayerDecoder<'a> {
    PlayerDecoder::new(
        &fm27::PLAYER_RECORDS,
        &fm27::PERSON_BLOCKS,
        pools,
        Date {
            year: 2026,
            month: 6,
            day: 15,
        },
        clubs,
    )
}

fn decode_synthetic(with_relations: bool) -> (Vec<u8>, Player) {
    let mut buf = synthetic_game_db(4096, true);
    write_person_block(&mut buf, 4096 + 200, 0b101, with_relations);
    let pools = crate::scan::locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
    let records =
        crate::scan::locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS).unwrap();
    assert_eq!(records.record_offsets.len(), 1);
    let clubs = test_clubs();
    let decoder = decoder(&pools, &clubs);
    let player = decoder
        .decode(&buf, records.record_offsets[0], buf.len() as u64, true)
        .unwrap();
    (buf, player)
}

#[test]
fn a_synthetic_player_decodes_end_to_end() {
    let (buf, player) = decode_synthetic(true);
    let _ = &buf;
    assert_eq!(player.uid, 1000);
    assert_eq!(player.unique_id, None);
    assert_eq!(player.name.as_deref(), Some("John Smith"));
    assert_eq!(player.first_name.as_deref(), Some("John"));
    assert_eq!(player.last_name.as_deref(), Some("Smith"));
    assert_eq!(player.common_name, None);
    assert_eq!(player.full_name.as_deref(), Some("John Smith"));
    assert_eq!(player.legal_name, None);
    // Day 60 of the leap year 2000 is 29 February.
    assert_eq!(
        player.birth_date,
        Some(Date {
            year: 2000,
            month: 2,
            day: 29
        })
    );
    assert_eq!(player.age, Some(26));
    assert_eq!(player.nation_id, Some(12));
    assert_eq!(player.second_nation_ids, vec![700]);
    assert_eq!(player.home_grown_nation_ids, vec![800]);
    assert_eq!(player.height_cm, 181);
    assert_eq!(
        player.ability,
        Ability {
            current: 140,
            potential: Some(160),
            potential_range_code: None
        }
    );
    assert_eq!(
        player.reputation,
        Reputation {
            bucket: 155,
            home: 8000,
            current: 9000,
            world: 8500
        }
    );
    assert_eq!(player.home_grown_club_uids, vec![Some(555)]);
    assert_eq!(
        player.home_grown_club_names,
        vec![Some("Synthetic FC".to_owned())]
    );
    assert_eq!(player.team_id, Some(555));
    assert_eq!(player.club_uid, Some(555));
    assert_eq!(player.club_name.as_deref(), Some("Synthetic FC"));
    assert_eq!(player.club_short_name.as_deref(), Some("Synthetic"));
    assert_eq!(player.club_nation_id, Some(12));
    assert_eq!(player.club_fa_nation_id, Some(12));
    assert_eq!(player.club_reputation, Some(4321));
    assert_eq!(player.club_last_league_position, Some(7));
    assert_eq!(player.team_slot, Some(0));
    assert_eq!(player.team_club_uid, None);
    assert_eq!(player.team_club_name, None);
    assert_eq!(
        player.club_join_date,
        Some(Date {
            year: 2000,
            month: 2,
            day: 29
        })
    );
    assert_eq!(player.natural_positions, vec!["GK", "DR"]);
    assert_eq!(player.accomplished_positions, vec!["SW", "DL"]);
    let personality = player.personality.unwrap();
    assert_eq!(personality.values, [10, 20, 5, 15, 16, 11, 13, 8]);
    assert_eq!(player.raw_left_foot, 8);
    assert_eq!(player.raw_right_foot, 60);
    assert_eq!(player.left_foot, 2); // (8 + 2) / 5
    assert_eq!(player.right_foot, 12); // (60 + 2) / 5
    assert_eq!(player.positions.values[0], 20);
    assert_eq!(player.transfer_value, Some(1500000));
    assert_eq!(player.transfer_value_state, "ok");
    assert_eq!(player.raw_condition, 9900);
    assert_eq!(player.raw_match_sharpness, 9800);
    assert_eq!(player.trait_bits, Some(0b101));
    assert_eq!(
        player.traits,
        vec![
            TraitCode {
                label: "runs_with_ball_down_left",
                code: 0
            },
            TraitCode {
                label: "runs_with_ball_through_centre",
                code: 2
            },
        ]
    );
}

#[test]
fn the_json_line_matches_the_reference_shape() {
    let (_, player) = decode_synthetic(false);
    let json = player.json_line(&fm27::PLAYER_RECORDS);
    // Spot-check the exact reference key names, including absent out-of-scope keys.
    assert!(json.starts_with("{\"uid\":1000,\"unique_id\":null,"));
    assert!(json.contains("\"birth_date\":\"2000-02-29\""));
    assert!(
        json.contains(
            "\"ability\":{\"current\":140,\"potential\":160,\"potential_range_code\":null}"
        )
    );
    assert!(json.contains("\"transfer_value_state\":\"ok\""));
    assert!(json.contains("\"traits\":[\"runs_with_ball_down_left\",\"runs_with_ball_through_centre\"],\"traits_code\":[0,2],\"trait_bits\":5"));
    assert!(json.contains("\"personality\":{"));
    // This player's person block holds no relation list, so both lists are empty.
    assert!(json.contains(
        "\"home_grown_nation_ids\":[],\"home_grown_club_uids\":[],\"home_grown_club_names\":[]"
    ));
    assert!(json.contains(
        "\"club_uid\":555,\"club_name\":\"Synthetic FC\",\"club_short_name\":\"Synthetic\",\
         \"club_nation_id\":12,\"club_fa_nation_id\":12,\"club_reputation\":4321,\
         \"club_last_league_position\":7,\"team_id\":555,\"team_slot\":0,\
         \"team_club_uid\":null,\"team_club_name\":null"
    ));
    assert!(json.contains(
        "\"on_loan\":null,\"loan_parent_club_uid\":null,\"loan_parent_club_name\":null,\
         \"loan_start\":null,\"loan_end\":null,\"contract\":{\"player_uid\":null"
    ));
    assert!(json.ends_with("\"suspensions\":[]}"));
}

#[test]
fn a_missing_person_block_leaves_person_fields_empty() {
    let buf = synthetic_game_db(4096, true);
    let pools = crate::scan::locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
    let records =
        crate::scan::locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS).unwrap();
    let clubs = test_clubs();
    let decoder = decoder(&pools, &clubs);
    let player = decoder
        .decode(&buf, records.record_offsets[0], buf.len() as u64, true)
        .unwrap();
    assert_eq!(player.name, None);
    assert!(player.home_grown_club_uids.is_empty());
    assert!(player.home_grown_club_names.is_empty());
    // The team id is independent of the person block, so the club join still holds.
    assert_eq!(player.club_uid, Some(555));
    assert_eq!(player.personality, None);
    assert_eq!(player.trait_bits, None);
    assert!(player.traits.is_empty());
    assert!(player.second_nation_ids.is_empty());
    let json = player.json_line(&fm27::PLAYER_RECORDS);
    assert!(json.contains("\"adaptability\":null,\"ambition\":null"));
    assert!(json.contains("\"trait_bits\":null"));
}

#[test]
fn the_scale_table_rounds_the_reference_way() {
    assert_eq!(scale_attribute(0), 1);
    assert_eq!(scale_attribute(1), 1);
    assert_eq!(scale_attribute(2), 1);
    assert_eq!(scale_attribute(7), 1);
    assert_eq!(scale_attribute(8), 2);
    assert_eq!(scale_attribute(13), 3);
    assert_eq!(scale_attribute(100), 20);
    assert_eq!(scale_attribute(125), 25);
}

#[test]
fn transfer_values_map_to_their_states() {
    assert_eq!(
        transfer_value(MISSING_REFERENCE, 300000000),
        (None, "unset")
    );
    assert_eq!(transfer_value(300000000, 300000000), (None, "placeholder"));
    assert_eq!(transfer_value(0, 300000000), (None, "zero"));
    assert_eq!(transfer_value(1500000, 300000000), (Some(1500000), "ok"));
}

#[test]
fn positions_derive_best_first_and_keep_array_order_on_ties() {
    let ratings = [18, 18, 17, 15, 14, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
    let codes = &fm27::PLAYER_RECORDS.position_codes;
    let (natural, accomplished) = derived_positions(&ratings, codes);
    assert_eq!(natural, vec!["GK", "SW"]);
    assert_eq!(accomplished, vec!["DL", "DC"]);
}

#[test]
fn a_negative_potential_ability_is_a_range_code() {
    let mut buf = synthetic_game_db(4096, true);
    buf[4096 + 2..4096 + 4].copy_from_slice(&(-8i16).to_le_bytes());
    let pools = crate::scan::locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
    let records =
        crate::scan::locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS).unwrap();
    let clubs = test_clubs();
    let decoder = decoder(&pools, &clubs);
    let player = decoder
        .decode(&buf, records.record_offsets[0], buf.len() as u64, true)
        .unwrap();
    assert_eq!(
        player.ability,
        Ability {
            current: 140,
            potential: None,
            potential_range_code: Some(-8)
        }
    );
    let json = player.json_line(&fm27::PLAYER_RECORDS);
    assert!(json.contains("\"potential\":null,\"potential_range_code\":-8"));
}

#[test]
fn projected_player_import_chunks_preserve_every_row_and_column() {
    let (_, sample) = decode_synthetic(true);
    let mut players = vec![sample; 513];
    for (i, player) in players.iter_mut().enumerate() {
        player.uid = i as u32;
        player.name = (i % 3 != 0).then(|| format!("Jogador {i}"));
    }
    for (size, want) in [(usize::MAX, vec![513]), (256, vec![256, 256, 1])] {
        let mut batches = Vec::new();
        let mut idx = 0;
        write_projected_batches(&players, &fm27::PLAYER_RECORDS, size, |batch| {
            batches.push(batch.json.len());
            assert_eq!(batch.width, PLAYER_COLUMNS);
            assert_eq!(batch.columns.len(), batch.width * batch.json.len());
            for (json, cols) in batch
                .json
                .iter()
                .zip(batch.columns.chunks_exact(batch.width))
            {
                let player = &players[idx];
                assert_eq!(json, &player.json_line(&fm27::PLAYER_RECORDS));
                assert_eq!(cols, player.columns());
                idx += 1;
            }
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(batches, want);
        assert_eq!(idx, players.len());
    }
    for rows in [&players[..], &[]] {
        let mut calls = 0;
        let result = write_projected_batches(rows, &fm27::PLAYER_RECORDS, 256, |_| {
            calls += 1;
            Err("stop")
        });
        assert_eq!(result, Err("stop"));
        assert_eq!(calls, 1);
    }
}

#[test]
fn a_synthetic_player_with_non_monotonic_closing_header_recovers_unique_id_and_person_block() {
    let write_header = |buf: &mut [u8], at: usize, id: u32, uid: u32| {
        buf[at..at + 4].copy_from_slice(&id.to_le_bytes());
        buf[at + 4..at + 8].copy_from_slice(&uid.to_le_bytes());
        buf[at + 8..at + 12].copy_from_slice(&uid.to_le_bytes());
    };

    for (first_uid, closing_uid, next_uid) in [
        // Descending NewGen: closing unique_id == uid - 1 and next_uid < uid.
        (2_100_000_100u32, 2_100_000_099u32, 2_100_000_050u32),
        // Non-monotonic ceiling: next_uid > uid, yet closing unique_id > next_uid.
        (2_100_000_100u32, 2_100_000_500u32, 2_100_000_150u32),
    ] {
        let base_a = 4096usize;
        let base_b = 4096 + 1024;
        let mut buf = synthetic_game_db(base_a, true);
        buf.resize(base_b + 1024, 0);
        // Set Player A's header (pindex 777, uid = first_uid) and person block.
        write_header(&mut buf, base_a - 19, 777, first_uid);
        write_person_block(&mut buf, base_a + 200, 0b101, false);
        // Close Player A with pindex 778 and non-monotonic closing_uid, followed by an
        // intervening non-player person block before Player B.
        write_header(&mut buf, base_a + 360, 778, closing_uid);
        buf[base_a + 372] = 1; // non-player object kind
        write_person_block(&mut buf, base_a + 560, 0b101, false);
        // Player B starts at base_b (pindex 779, uid = next_uid).
        write_record(&mut buf, base_b);
        write_header(&mut buf, base_b - 19, 779, next_uid);
        write_person_block(&mut buf, base_b + 200, 0b101, false);

        let pools = crate::scan::locate_name_pools(&buf, &fm27::NAME_POOLS).unwrap();
        let records =
            crate::scan::locate_player_records(&buf, pools.end_offset, &fm27::PLAYER_RECORDS)
                .unwrap();
        assert_eq!(records.record_offsets, vec![base_a as u64, base_b as u64]);
        let clubs = test_clubs();
        let decoder = decoder(&pools, &clubs);
        let (player_a, window_a) = decoder
            .decode_record(&buf, base_a as u64, base_b as u64, false)
            .unwrap();
        assert_eq!(player_a.uid, first_uid);
        assert_eq!(player_a.unique_id, Some(closing_uid));
        assert_eq!(window_a.object_end, Some((base_a + 360) as i64));
        // Bounding person_window_end to the closing header prevents the intervening person
        // block from making FM27's unique-candidate person decode return None.
        assert_eq!(player_a.name.as_deref(), Some("John Smith"));
        assert!(player_a.birth_date.is_some());
    }
}

#[test]
#[ignore = "release microbenchmark; no real save needed"]
fn benchmark_projected_player_import_buffers() {
    use std::{hint::black_box, time::Instant};
    let (_, sample) = decode_synthetic(true);
    let mut players = vec![sample; 8192];
    for (n, player) in players.iter_mut().enumerate() {
        player.uid = n as u32;
        player.name = Some(format!("Jogador {n}"));
    }
    let mut samples = [Vec::new(), Vec::new()];
    let mut peaks = [0usize; 2];
    let mut totals = [0usize; 2];
    for round in 0..8 {
        for which in [round % 2, 1 - round % 2] {
            let size = [usize::MAX, 256][which];
            let mut total = 0;
            let start = Instant::now();
            write_projected_batches(&players, &fm27::PLAYER_RECORDS, size, |batch| {
                let mut held =
                    std::mem::size_of_val(batch.json) + std::mem::size_of_val(batch.columns);
                for json in batch.json {
                    total += black_box(json).len();
                    held += json.capacity();
                }
                peaks[which] = peaks[which].max(held);
                Ok::<_, ()>(())
            })
            .unwrap();
            totals[which] = total;
            if round > 0 {
                samples[which].push(start.elapsed());
            }
        }
    }
    assert_eq!(totals[0], totals[1]);
    for (i, times) in samples.iter_mut().enumerate() {
        times.sort_unstable();
        eprintln!(
            "batch={} total={} archive_and_projection_peak={} median={:?}",
            [usize::MAX, 256][i],
            totals[i],
            peaks[i],
            times[times.len() / 2]
        );
    }
}
