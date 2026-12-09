use super::*;
use crate::layouts::fm27;
use crate::scan::fixtures::{synthetic_game_db, write_record};

/// A `GameDb` over one synthetic record, found by the same scan a real save goes through: the
/// record's marker, ranges and kinds are what the scan accepts, so a patch here writes into a
/// record a reader would also accept.
fn one_record(base: usize) -> GameDb {
    let mut bytes = synthetic_game_db(base);
    bytes.resize(base + 256, 0);
    write_record(&mut bytes, base);
    let records = &fm27::PLAYER_RECORDS;
    let offsets = player_offsets(&bytes, records, &fm27::NAME_POOLS).unwrap();
    assert_eq!(offsets.len(), 1, "the synthetic record was not located");
    GameDb::from_located(bytes, &offsets, records).unwrap()
}

#[test]
fn a_record_reads_its_ability_the_way_the_player_reader_does() {
    let db = one_record(4096);
    assert_eq!(
        db.ability(1000).unwrap(),
        Ability {
            current: 140,
            potential: Some(160),
        }
    );
}

#[test]
fn writing_ability_changes_the_two_bytes_it_reports_and_nothing_else() {
    let mut db = one_record(4096);
    let before = db.bytes().to_vec();
    let edit = db.set_ability_current(1000, 180).unwrap();

    assert_eq!((edit.section, edit.width), (SECTION, 2));
    assert_eq!(edit.before, 140u16.to_le_bytes());
    assert_eq!(edit.after, 180u16.to_le_bytes());
    assert_eq!(db.ability(1000).unwrap().current, 180);
    assert_eq!(db.ability(1000).unwrap().potential, Some(160));

    // Exactly the bytes the edit names moved, which is what a rewritten save is checked against.
    let changed: Vec<u64> = before
        .iter()
        .zip(db.bytes())
        .enumerate()
        .filter(|(_, (old, new))| old != new)
        .map(|(at, _)| at as u64)
        .collect();
    // Both bytes belong to the field, but only the low one moved: 140 and 180 share a high byte.
    assert_eq!(changed, [edit.offset]);
    assert!(
        changed.iter().all(|at| edit.range().contains(at)),
        "a byte outside the reported range moved"
    );
    assert_eq!(edit.range(), edit.offset..edit.offset + 2);
    assert_eq!(
        edit.offset,
        4096 + fm27::PLAYER_RECORDS.current_ability_offset as u64
    );
}

#[test]
fn a_negative_potential_is_a_range_code_and_writing_a_number_replaces_it() {
    let mut db = one_record(4096);
    // The record's potential sits where the layout says; a negative word there is the game's
    // "potential in a range" code, which the reader reports as no number.
    let at = 4096 + fm27::PLAYER_RECORDS.potential_ability_offset as usize;
    db.bytes[at..at + 2].copy_from_slice(&(-3i16).to_le_bytes());
    assert_eq!(db.ability(1000).unwrap().potential, None);

    db.set_ability_potential(1000, 200).unwrap();
    assert_eq!(db.ability(1000).unwrap().potential, Some(200));
}

#[test]
fn an_attribute_reads_and_writes_in_the_levels_a_profile_shows() {
    let mut db = one_record(4096);
    let name = fm27::PLAYER_RECORDS.attribute_field_order[0];
    // The synthetic record fills its stored attribute bytes with 1..=40 in layout order, so the
    // first one holds raw 1, which displays as 1.
    assert_eq!(db.attribute(1000, name).unwrap(), 1);

    let edit = db.set_attribute(1000, name, 20).unwrap();
    // Asked for 20, stored as the byte that displays as 20, and read back as 20.
    assert_eq!(edit.width, 1);
    // The stored byte for a displayed 20 is 98: five per level, less the two the scale adds.
    assert_eq!(edit.after, [98]);
    assert_eq!(db.attribute(1000, name).unwrap(), 20);

    // The neighbouring attribute is untouched, still displaying what it displayed before.
    let next = fm27::PLAYER_RECORDS.attribute_field_order[1];
    let next_raw = db.bytes[4096 + fm27::PLAYER_RECORDS.attributes_offset as usize + 1];
    assert_eq!(
        db.attribute(1000, next).unwrap(),
        displayed_attribute(next_raw)
    );
}

#[test]
fn an_attribute_after_the_two_foot_bytes_is_written_where_the_reader_reads_it() {
    let mut db = one_record(4096);
    let layout = &fm27::PLAYER_RECORDS;
    // `acceleration` sits past the left and right foot bytes, which the layout keeps inside the
    // same run: the reader skips them, so the writer must shift the stored offset by two.
    let index = layout
        .attribute_field_order
        .iter()
        .position(|name| *name == "acceleration")
        .expect("the layout names acceleration");
    assert!(index as i64 > layout.left_foot_index.min(layout.right_foot_index));

    let edit = db.set_attribute(1000, "acceleration", 20).unwrap();
    assert_eq!(
        edit.offset,
        (4096 + layout.attributes_offset + index as i64 + 2) as u64,
        "an attribute past the foot bytes was written at the unshifted offset"
    );
    assert_eq!(db.attribute(1000, "acceleration").unwrap(), 20);
    // The foot bytes themselves are not attributes and were not touched.
    let feet = layout.attributes_offset as usize;
    assert_eq!(db.bytes[4096 + feet + 24], 8);
    assert_eq!(db.bytes[4096 + feet + 25], 60);
}

#[test]
fn values_a_field_cannot_hold_are_refused_before_anything_is_written() {
    let mut db = one_record(4096);
    let before = db.bytes().to_vec();
    let limit = fm27::PLAYER_RECORDS.edited_ability_maximum.unwrap() as u32;

    for value in [0, limit + 1] {
        assert!(
            matches!(db.set_ability_current(1000, value), Err(Error::Patch(_))),
            "current ability {value} was accepted"
        );
    }
    for value in [0, crate::patch::ATTRIBUTE_DISPLAY_MAX + 1] {
        assert!(
            matches!(
                db.set_attribute(1000, "crossing", value),
                Err(Error::Patch(_))
            ),
            "an attribute of {value} was accepted"
        );
    }
    assert_eq!(db.bytes(), before, "a refused write touched the section");
}

#[test]
fn a_patch_naming_nothing_the_save_holds_is_an_error() {
    let mut db = one_record(4096);
    assert!(matches!(
        db.set_ability_current(7, 100),
        Err(Error::Patch(message)) if message.contains("uid 7")
    ));
    assert!(matches!(
        db.set_attribute(1000, "shooting", 10),
        Err(Error::Patch(message)) if message.contains("shooting")
    ));
}

/// The machine's live save, when it has one: the same fields the synthetic test writes are read
/// from a real 232 MB section, so the layout's offsets are checked against real data. A machine
/// without saves skips it rather than failing.
fn real_save() -> Option<std::path::PathBuf> {
    let scout = std::env::var_os("FM27_SCOUT")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|home| std::path::PathBuf::from(home).join("Games/FM27-test/scout"))
        })?;
    let path = scout.join("state/current.fm");
    path.is_file().then_some(path)
}

#[test]
fn a_real_save_reads_and_writes_a_player_back() {
    let Some(path) = real_save() else {
        return;
    };
    let container = Container::open(&path).unwrap();
    let info = SaveInfo::read(&container).unwrap();
    let mut db = GameDb::read(&container, &info).unwrap();
    assert!(
        db.player_count() > 70_000,
        "{} players located",
        db.player_count()
    );

    let uid = *db.players.keys().next().expect("a player to patch");
    let before = db.ability(uid).unwrap();
    let edit = db.set_ability_current(uid, 199).unwrap();
    assert_eq!(db.ability(uid).unwrap().current, 199);
    assert_eq!(db.ability(uid).unwrap().potential, before.potential);
    assert_eq!(edit.before, (before.current as u16).to_le_bytes());

    // An attribute past the two foot bytes, checked through the whole chain rather than against
    // the writer: patch, rewrite, then let the player reader decode the written save.
    db.set_attribute(uid, "acceleration", 20).unwrap();
    let section = crate::rewrite::SectionEdit {
        name: String::from(SECTION),
        decompressed: db.into_bytes(),
    };
    let out = std::env::temp_dir().join(format!("fm-scoutr-patch-{}.fm", std::process::id()));
    let _ = std::fs::remove_file(&out);
    crate::rewrite::rewrite(&path, &out, std::slice::from_ref(&section)).unwrap();
    let written = Container::open(&out).unwrap();
    let written_info = SaveInfo::read(&written).unwrap();
    let players = crate::players::read_table(&written, &written_info).unwrap();
    let player = players
        .players
        .iter()
        .find(|player| player.uid == uid)
        .expect("the patched player is in the written save");
    assert_eq!(
        player.attributes.values[32], 20,
        "the reader does not show the acceleration that was written"
    );
    let _ = std::fs::remove_file(&out);
}

#[test]
fn fixed_fields_read_the_values_the_synthetic_record_holds() {
    let db = one_record(4096);
    assert_eq!(db.fixed(1000, FixedField::Condition).unwrap(), 9900);
    assert_eq!(db.fixed(1000, FixedField::MatchSharpness).unwrap(), 9800);
    assert_eq!(
        db.fixed(1000, FixedField::TransferValue).unwrap(),
        1_500_000
    );
    assert_eq!(db.fixed(1000, FixedField::Height).unwrap(), 181);
    assert_eq!(db.fixed(1000, FixedField::ReputationHome).unwrap(), 8000);
    assert_eq!(db.fixed(1000, FixedField::ReputationCurrent).unwrap(), 9000);
    assert_eq!(db.fixed(1000, FixedField::ReputationWorld).unwrap(), 8500);
    // The synthetic record stores raw 8 and 60 in the foot bytes, which display as 2 and 12.
    assert_eq!(db.fixed(1000, FixedField::LeftFoot).unwrap(), 2);
    assert_eq!(db.fixed(1000, FixedField::RightFoot).unwrap(), 12);
}

#[test]
fn fixed_fields_write_little_endian_at_the_layout_offset_and_width() {
    let mut db = one_record(4096);
    let layout = &fm27::PLAYER_RECORDS;
    let base = 4096u64;

    let edit = db.set_fixed(1000, FixedField::Condition, 5000).unwrap();
    assert_eq!(
        (edit.width, edit.offset),
        (2, base + layout.condition_offset as u64)
    );
    assert_eq!(edit.before, 9900u16.to_le_bytes());
    assert_eq!(edit.after, 5000u16.to_le_bytes());
    assert_eq!(db.fixed(1000, FixedField::Condition).unwrap(), 5000);

    let edit = db
        .set_fixed(1000, FixedField::MatchSharpness, 7500)
        .unwrap();
    assert_eq!(
        (edit.width, edit.offset),
        (2, base + layout.match_sharpness_offset as u64)
    );

    let edit = db
        .set_fixed(1000, FixedField::TransferValue, 2_500_000)
        .unwrap();
    assert_eq!(
        (edit.width, edit.offset),
        (4, base + layout.transfer_value_offset as u64)
    );
    assert_eq!(edit.after, 2_500_000u32.to_le_bytes());

    let edit = db.set_fixed(1000, FixedField::Height, 190).unwrap();
    assert_eq!(
        (edit.width, edit.offset),
        (1, base + layout.height_offset as u64)
    );
    assert_eq!(db.fixed(1000, FixedField::Height).unwrap(), 190);

    for (field, offset) in [
        (FixedField::ReputationHome, layout.home_reputation_offset),
        (
            FixedField::ReputationCurrent,
            layout.current_reputation_offset,
        ),
        (FixedField::ReputationWorld, layout.world_reputation_offset),
    ] {
        let edit = db.set_fixed(1000, field, 9100).unwrap();
        assert_eq!(
            (edit.width, edit.offset),
            (2, (base as i64 + offset) as u64),
            "{} was written at the wrong offset",
            field.name()
        );
        assert_eq!(db.fixed(1000, field).unwrap(), 9100);
    }

    // A foot is stored as the byte the 1-to-20 display scale maps to, and read back on that
    // scale; the neighbouring foot and the attributes beside them do not move.
    let edit = db.set_fixed(1000, FixedField::LeftFoot, 18).unwrap();
    assert_eq!(
        edit.offset,
        base + layout.attributes_offset as u64 + layout.left_foot_index as u64
    );
    assert_eq!(edit.after, [88]);
    assert_eq!(db.fixed(1000, FixedField::LeftFoot).unwrap(), 18);
    assert_eq!(db.fixed(1000, FixedField::RightFoot).unwrap(), 12);
    assert_eq!(db.attribute(1000, "acceleration").unwrap(), 7);
}

#[test]
fn fixed_fields_refuse_values_outside_the_range_the_save_uses() {
    let mut db = one_record(4096);
    let before = db.bytes().to_vec();
    let refused = [
        (FixedField::Condition, 10_001),
        (FixedField::MatchSharpness, 10_001),
        (FixedField::TransferValue, 0),
        (FixedField::TransferValue, 300_000_000),
        (FixedField::TransferValue, u32::MAX),
        (FixedField::Height, 0),
        (FixedField::Height, 256),
        (FixedField::ReputationHome, 10_001),
        (FixedField::ReputationCurrent, 10_001),
        (FixedField::ReputationWorld, 10_001),
        (FixedField::LeftFoot, 0),
        (FixedField::LeftFoot, 21),
        (FixedField::RightFoot, 0),
        (FixedField::RightFoot, 21),
    ];
    for (field, value) in refused {
        assert!(
            matches!(db.set_fixed(1000, field, value), Err(Error::Patch(_))),
            "{} {value} was accepted",
            field.name()
        );
    }
    assert_eq!(db.bytes(), before, "a refused write touched the section");
}

#[test]
fn a_field_name_reads_back_through_the_same_encoding_the_writer_uses() {
    let current = Field::named("ability.current").unwrap();
    assert_eq!(
        current.value_from_bytes(&140u16.to_le_bytes()).unwrap(),
        FieldValue::Number(140)
    );
    let potential = Field::named("ability.potential").unwrap();
    assert_eq!(
        potential.value_from_bytes(&(-3i16).to_le_bytes()).unwrap(),
        FieldValue::RangeCode(-3)
    );
    let foot = Field::named("foot.left").unwrap();
    assert_eq!(foot.name(), "left_foot");
    assert_eq!(
        foot.value_from_bytes(&[88]).unwrap(),
        FieldValue::Number(18)
    );
    let value = Field::named("transfer_value").unwrap();
    assert_eq!(
        value.value_from_bytes(&2_500_000u32.to_le_bytes()).unwrap(),
        FieldValue::Number(2_500_000)
    );
    assert!(Field::named("attribute.").is_none());
    assert!(Field::named("height_mm").is_none());
}

#[test]
fn a_fixed_field_name_reads_the_same_field_through_its_aliases() {
    assert_eq!(
        FixedField::named("raw_condition"),
        Some(FixedField::Condition)
    );
    assert_eq!(
        FixedField::named("raw_match_sharpness"),
        Some(FixedField::MatchSharpness)
    );
    assert_eq!(FixedField::named("height_cm"), Some(FixedField::Height));
    assert_eq!(FixedField::named("foot.right"), Some(FixedField::RightFoot));
}

#[test]
fn the_field_table_names_every_field_once() {
    let names: Vec<_> = FIXED_FIELDS.iter().map(|spec| spec.name).collect();
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "two fixed fields share a name");

    for spec in FIXED_FIELDS {
        assert_eq!(FixedField::named(spec.name), Some(spec.field));
        assert_eq!(spec.field.name(), spec.name);
        for alias in spec.aliases {
            assert_eq!(FixedField::named(alias), Some(spec.field), "{alias}");
        }
    }

    let help = field_names();
    for spec in FIXED_FIELDS {
        assert!(help.contains(spec.name), "help text omits {}", spec.name);
    }
    for spec in CONTRACT_FIELDS {
        assert!(help.contains(spec.name), "help text omits {}", spec.name);
    }
    assert!(help.starts_with("ability.current, ability.potential, attribute.<name>"));
}

#[test]
fn contract_fields_parse_and_round_trip_dates_and_status() {
    let end = Field::named("contract.end").unwrap();
    assert!(end.needs_contracts());
    assert_eq!(end.parse_value("2026-12-31").unwrap(), 2026_12_31);
    assert_eq!(end.parse_value("2028-02-29").unwrap(), 2028_02_29);
    assert!(end.parse_value("2026-02-29").is_err());
    assert!(end.parse_value("not-a-date").is_err());

    let date = Date {
        year: 2028,
        month: 2,
        day: 29,
    };
    let encoded = encode_date(date, 5).unwrap();
    assert_eq!(decode_date(&encoded, 0), Some(date));
    assert_eq!(decode_time_slot(&encoded, 0), Some(5));
    assert_eq!(
        end.value_from_bytes(&encoded).unwrap(),
        FieldValue::Date(date)
    );

    let status = Field::named("squad_status").unwrap();
    assert_eq!(status.name(), "contract.squad_status");
    assert_eq!(status.parse_value("star_player").unwrap(), 1);
    assert_eq!(status.parse_value("surplus_to_requirements").unwrap(), 22);
    assert_eq!(status.parse_value("7").unwrap(), 7);
    assert!(status.parse_value("made_up").is_err());

    let wage = Field::named("wage").unwrap();
    assert_eq!(wage.name(), "contract.wage");
    assert_eq!(
        wage.value_from_bytes(&500u32.to_le_bytes()).unwrap(),
        FieldValue::Number(500)
    );
}
