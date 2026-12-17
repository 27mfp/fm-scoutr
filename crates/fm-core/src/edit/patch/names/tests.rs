use std::fs;

use super::*;
use crate::layouts::fm27;
use crate::patch::fixtures::{REGISTERED_BUILD, Scratch, write_sections};
use crate::patch::{FieldValue, Journal, apply, apply_values, undo};
use crate::scan::fixtures::write_record;
use crate::{Container, SaveInfo};

const BASE: usize = 4096;
const PLAYER: usize = BASE + 160;
const STAFF_HEADER: usize = BASE + 400;
const STAFF: usize = BASE + 570;
const CLOSING: usize = BASE + 780;

fn put(db: &mut [u8], at: usize, n: u32) {
    db[at..at + 4].copy_from_slice(&n.to_le_bytes());
}

fn person(db: &mut [u8], start: usize, legal: &[u8]) {
    put(db, start + 10, MISSING_REFERENCE);
    put(db, start + 15, legal.len() as u32);
    let birth = start + 19 + legal.len();
    db[start + 19..birth].copy_from_slice(legal);
    put(db, birth, 60 | (2000 << 16));
    db[birth + 14] = 12;
    db[birth + 22..birth + 30].fill(10);
}

fn header(db: &mut [u8], at: usize, person: u32, uid: u32) {
    put(db, at, person);
    put(db, at + 4, uid);
    put(db, at + 8, uid);
    db[at + 12] = 1;
}

// A real container shape, including one club listed with one non-human staff
// member. The player's closing header opens the staff object immediately after it.
fn fixture() -> Vec<u8> {
    let mut db = fm27::NAME_POOLS.signature.to_vec();
    for names in [
        &["John", "Jane", "Éva", "Éva"][..],
        &["Smith", "De Sá"],
        &["Jota", "", "Ace"],
    ] {
        db.extend((names.len() as u32).to_le_bytes());
        for (i, name) in names.iter().enumerate() {
            db.extend((i as u32).to_le_bytes());
            db.extend((name.len() as u32).to_le_bytes());
            db.extend(name.as_bytes());
        }
    }
    db.resize(BASE + 1024, 0);
    let club = 512;
    put(&mut db, club + 4, 554);
    put(&mut db, club + 8, 554);
    put(&mut db, club + 17, u32::MAX);
    for at in [club + 39, club + 46] {
        put(&mut db, at, 3);
        db[at + 4..at + 7].copy_from_slice(b"ABC");
    }
    let teams = club + 150;
    db[teams..teams + 12].copy_from_slice(fm27::TEAM_LISTS.null_date_triple);
    db[teams + 48] = 1;
    put(&mut db, teams + 49, 555);
    db[teams + 54] = 1;
    put(&mut db, teams + 56, 779); // staff selector = person ID + 1
    write_record(&mut db, BASE);
    person(&mut db, PLAYER, b"John Smith");
    header(&mut db, STAFF_HEADER, 778, 2000);
    person(&mut db, STAFF, b"");
    header(&mut db, CLOSING, 779, 3000);
    db
}

fn field(name: &str) -> Field {
    Field::named(name).unwrap()
}

#[test]
fn existing_names_round_trip_through_both_readers_and_undo_only_the_three_ids() {
    let temp = Scratch::new("person-names");
    let source = temp.path().join("source.fm");
    let output = temp.path().join("patched.fm");
    let journal = temp.path().join("names.jsonl");
    let restored = temp.path().join("undo.fm");
    let db = fixture();
    write_sections(&source, REGISTERED_BUILD, &db, 4000, true);
    let original = fs::read(&source).unwrap();
    let edits = [
        (
            1000,
            field("first_name_id"),
            PatchValue::Name("Jane".into()),
        ),
        (1000, field("surname_id"), PatchValue::Name("De Sá".into())),
        (1000, field("common_name_id"), PatchValue::Number(0)),
        (2000, field("staff.first_name_id"), PatchValue::Number(2)),
        (2000, field("staff.surname_id"), PatchValue::Number(1)),
        (
            2000,
            field("staff.common_name_id"),
            PatchValue::Name("Ace".into()),
        ),
    ];
    let report = apply_values(&source, &output, &edits, false, Some(&journal), false).unwrap();
    assert_eq!(report.edits.len(), 6);
    assert_eq!(fs::read(&source).unwrap(), original);
    let c = Container::open(&output).unwrap();
    let info = SaveInfo::read(&c).unwrap();
    let mut expected = db.clone();
    for (start, ids) in [(PLAYER, [1, 1, 0]), (STAFF, [2, 1, 2])] {
        for (offset, id) in [0, 5, 10].into_iter().zip(ids) {
            put(&mut expected, start + offset, id);
        }
    }
    assert_eq!(&c.section(SECTION).unwrap()[8..], expected);
    let session = ReadSession::new(&c, &info);
    let player = &session
        .player_index()
        .unwrap()
        .row_at(
            &c.section(SECTION).unwrap(),
            &session.clubs().unwrap().index,
            0,
        )
        .unwrap()
        .0;
    assert_eq!(player.full_name.as_deref(), Some("Jane De Sá"));
    assert_eq!(player.common_name.as_deref(), Some("Jota"));
    assert_eq!(player.legal_name.as_deref(), Some("John Smith"));
    let staff = &session.staff().unwrap().staff[0];
    assert_eq!(staff.uid, 2000);
    assert_eq!(staff.full_name.as_deref(), Some("Éva De Sá"));
    assert_eq!(staff.common_name.as_deref(), Some("Ace"));
    let records = Journal::read(&journal).unwrap().edits;
    assert_eq!(records.len(), 6);
    for (record, (uid, field, _)) in records.iter().zip(&edits) {
        assert_eq!(
            (record.uid, record.field.as_str(), record.width),
            (*uid, field.name().as_str(), 4)
        );
    }
    let report = undo(&journal, &restored, false).unwrap();
    assert_eq!(
        report.restored[2].value,
        FieldValue::Number(MISSING_REFERENCE)
    );
    assert_eq!(
        &Container::open(&restored)
            .unwrap()
            .section(SECTION)
            .unwrap()[8..],
        db
    );
}

#[test]
fn an_unknown_ambiguous_blank_or_wrong_pool_name_aborts_the_whole_batch() {
    let temp = Scratch::new("invalid-name");
    let source = temp.path().join("original.fm");
    let output = temp.path().join("new.fm");
    let journal = temp.path().join("new.jsonl");
    write_sections(&source, REGISTERED_BUILD, &fixture(), 4000, true);
    for (key, target) in [
        ("first_name_id", "Unlisted"),
        ("first_name_id", "Éva"),
        ("first_name_id", "jane"),
        ("surname_id", "Jane"),
        ("surname_id", "2"),
        ("common_name_id", "Jane"),
        ("common_name_id", "1"), // blank; display fallback would find Jane
        ("common_name_id", "4294967295"),
    ] {
        let f = field(key);
        let value = f.parse_input(target).unwrap();
        let edits = [
            (1000, field("height"), PatchValue::Number(189)),
            (1000, f, value),
        ];
        let error =
            apply_values(&source, &output, &edits, false, Some(&journal), false).unwrap_err();
        assert!(error.to_string().contains(key), "{error}");
        assert!(!output.exists() && !journal.exists());
    }
}

#[test]
fn name_edits_require_the_right_uid_kind_and_one_framed_person() {
    let temp = Scratch::new("unsafe-identity");
    let source = temp.path().join("original.fm");
    let output = temp.path().join("new.fm");
    for (uid, key, mode) in [
        (2000, "first_name_id", 0),
        (1000, "staff.first_name_id", 0),
        (1000, "first_name_id", 1),
        (2000, "staff.first_name_id", 2),
        (1000, "first_name_id", 3),
        (2000, "staff.first_name_id", 4),
        (2000, "staff.first_name_id", 5),
        (2000, "staff.first_name_id", 6),
    ] {
        let mut db = fixture();
        match mode {
            1 => person(&mut db, PLAYER + 90, b""),
            2 => person(&mut db, STAFF + 90, b""),
            3 => put(&mut db, STAFF_HEADER, 781),
            4 => put(&mut db, CLOSING, 781),
            5 => db[STAFF_HEADER + 12] = 9,  // human manager
            6 => db[STAFF_HEADER + 13] = 20, // would overlap the ability block
            _ => {}
        }
        write_sections(&source, REGISTERED_BUILD, &db, 4000, true);
        let error = apply(
            &source,
            &output,
            &[(uid, field(key), 1)],
            false,
            None,
            false,
        )
        .unwrap_err();
        assert!(error.to_string().contains("uid"), "{mode}: {error}");
        assert!(!output.exists());
    }
}

#[test]
fn names_never_borrow_a_layout_or_write_unregistered_schema_bytes() {
    let temp = Scratch::new("name-layout");
    let source = temp.path().join("original.fm");
    let output = temp.path().join("new.fm");
    for (build, schema) in [("27.0.0+2493426", 4000), (REGISTERED_BUILD, 4001)] {
        write_sections(&source, build, &fixture(), schema, true);
        let error = apply(
            &source,
            &output,
            &[(1000, field("first_name_id"), 1)],
            false,
            None,
            true,
        )
        .unwrap_err();
        assert!(error.to_string().contains("registered build"), "{error}");
        assert!(!output.exists());
    }
}

#[test]
fn undo_rebinds_the_field_and_checks_the_prior_pool_id() {
    let temp = Scratch::new("rename-journal");
    let source = temp.path().join("original.fm");
    let output = temp.path().join("new.fm");
    let journal = temp.path().join("new.jsonl");
    let restored = temp.path().join("restored.fm");
    write_sections(&source, REGISTERED_BUILD, &fixture(), 4000, true);
    apply(
        &source,
        &output,
        &[
            (1000, field("first_name_id"), 1),
            (2000, field("staff.surname_id"), 1),
        ],
        false,
        Some(&journal),
        false,
    )
    .unwrap();
    let original = Journal::read(&journal).unwrap();
    // Swapping offsets would pass a byte-only after check: both targets are 1.
    let mut swapped = original.clone();
    swapped.edits[0].offset = original.edits[1].offset;
    swapped.edits[1].offset = original.edits[0].offset;
    assert!(
        swapped
            .undo(&restored, false)
            .unwrap_err()
            .to_string()
            .contains("does not match uid")
    );
    let mut invalid = original;
    invalid.edits[1].before = 2u32.to_le_bytes().to_vec(); // Exists, but not as surname.
    assert!(invalid.write(&journal).is_err());
    let journal = temp.path().join("altered.jsonl");
    invalid.write(&journal).unwrap();
    assert!(
        undo(&journal, &restored, false)
            .unwrap_err()
            .to_string()
            .contains("staff.surname_id")
    );
    assert!(!restored.exists());
}

#[test]
fn names_are_single_target_edits_not_bulk_operations_or_duplicate_writes() {
    use crate::patch::{Preset, PresetField, PresetOp, apply_preset};
    let temp = Scratch::new("rename-bulk");
    let source = temp.path().join("original.fm");
    let output = temp.path().join("new.fm");
    write_sections(&source, REGISTERED_BUILD, &fixture(), 4000, true);
    let preset = Preset {
        name: "unsafe".into(),
        fields: vec![PresetField {
            field: field("first_name_id"),
            op: PresetOp::Add(1),
        }],
    };
    assert!(
        apply_preset(&source, &output, &[1000], &preset, false, None, false)
            .unwrap_err()
            .to_string()
            .contains("not bulk")
    );
    assert!(
        apply(
            &source,
            &output,
            &[
                (1000, field("first_name_id"), 1),
                (1000, field("first_name_id"), 2)
            ],
            false,
            None,
            false
        )
        .unwrap_err()
        .to_string()
        .contains("twice")
    );
    assert!(!output.exists());
}

#[test]
fn name_journals_never_overwrite_an_existing_file_or_alias_either_save() {
    let temp = Scratch::new("rename-journal-alias");
    let source = temp.path().join("original.fm");
    let output = temp.path().join("new.fm");
    let previous = temp.path().join("existing.jsonl");
    let hard = temp.path().join("hard");
    write_sections(&source, REGISTERED_BUILD, &fixture(), 4000, true);
    let unchanged = fs::read(&source).unwrap();
    fs::write(&previous, b"prior journal").unwrap();
    fs::hard_link(&source, &hard).unwrap();
    let refuse = |path: &std::path::Path| {
        let err = apply(
            &source,
            &output,
            &[(1000, field("first_name_id"), 1)],
            true,
            Some(path),
            false,
        )
        .unwrap_err();
        assert!(err.to_string().contains("journal"), "{err}");
        assert!(!output.exists());
        assert_eq!(fs::read(&source).unwrap(), unchanged);
        assert_eq!(fs::read(&previous).unwrap(), b"prior journal");
    };
    fs::create_dir(temp.path().join("child")).unwrap();
    for path in [
        &source,
        &output,
        &hard,
        &previous,
        &temp.path().join("child/../new.fm"),
    ] {
        refuse(path);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let alias = temp.path().join("alias");
        symlink(temp.path(), &alias).unwrap();
        refuse(&alias.join("new.fm"));
        let link = temp.path().join("link");
        symlink(&source, &link).unwrap();
        refuse(&link);
        let dangling = temp.path().join("dangling");
        symlink(&output, &dangling).unwrap();
        refuse(&dangling);
    }
}
