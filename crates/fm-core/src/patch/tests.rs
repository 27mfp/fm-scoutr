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
fn an_attribute_reads_and_writes_by_the_name_the_layout_gives_it() {
    let mut db = one_record(4096);
    let name = fm27::PLAYER_RECORDS.attribute_field_order[0];
    // The synthetic record fills its attributes with 1..=40 in layout order.
    assert_eq!(db.attribute(1000, name).unwrap(), 1);

    let edit = db.set_attribute(1000, name, 20).unwrap();
    assert_eq!((edit.width, edit.before.as_slice()), (1, [1u8].as_slice()));
    assert_eq!(db.attribute(1000, name).unwrap(), 20);
    // Its neighbours are untouched.
    let next = fm27::PLAYER_RECORDS.attribute_field_order[1];
    assert_eq!(db.attribute(1000, next).unwrap(), 2);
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
        assert!(
            matches!(
                db.set_attribute(1000, "crossing", value.max(126)),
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

    // Put it back, so the section is the one the file already holds.
    db.set_ability_current(uid, before.current).unwrap();
    assert_eq!(db.ability(uid).unwrap(), before);
}
