use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::container::{
    Container, FILE_MAGIC, FRAME_BASE, HEADER_SIZE, TRAILER_HEADER_SIZE, TRAILER_POINTER_AT,
};
use crate::layouts::fm27;
use crate::patch::{GameDb, SECTION};
use crate::rewrite::{self, SectionEdit};
use crate::scan::fixtures::{synthetic_game_db, write_record};

/// A folder of its own for one test, removed however the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!(
            "fm-scoutr-journal-{}-{unique}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("the scratch folder is made");
        Scratch(folder)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn digest(byte: char) -> String {
    std::iter::repeat_n(byte, 64).collect()
}

fn header(output: &str, output_sha256: String) -> Header {
    Header {
        source: String::from("/saves/source.fm"),
        output: output.to_owned(),
        source_sha256: digest('a'),
        output_sha256,
        timestamp: String::from("20261128T101112123Z"),
    }
}

fn example_edit() -> EditRecord {
    EditRecord {
        uid: 12306,
        field: String::from("attribute.acceleration"),
        section: String::from(SECTION),
        offset: 4096 + 39 + 34,
        width: 1,
        before: vec![0x23],
        after: vec![0x62],
    }
}

#[test]
fn a_journal_writes_the_header_and_one_line_per_edit_and_reads_back_unchanged() {
    let scratch = Scratch::new("round-trip");
    let path = scratch.path().join("patch.jsonl");
    let journal = Journal {
        header: header("/saves/new.fm", digest('b')),
        edits: vec![example_edit()],
    };

    journal.write(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "one header and one edit");
    assert!(lines[0].contains("\"kind\":\"patch\""));
    assert!(lines[0].contains("\"source_sha256\":\"aaaaaaaa"));
    assert!(lines[1].contains("\"kind\":\"edit\""));
    assert!(lines[1].contains("\"field\":\"attribute.acceleration\""));
    assert!(lines[1].contains("\"before\":\"23\""));
    assert!(lines[1].contains("\"after\":\"62\""));

    assert_eq!(Journal::read(&path).unwrap(), journal);
}

#[test]
fn a_journal_whose_output_digest_no_longer_matches_is_refused() {
    let scratch = Scratch::new("digest-mismatch");
    let output = scratch.path().join("patched.fm");
    fs::write(&output, b"the game played past this save").unwrap();
    let journal_path = scratch.path().join("patch.jsonl");
    let journal = Journal {
        header: header(&output.to_string_lossy(), digest('0')),
        edits: vec![example_edit()],
    };
    journal.write(&journal_path).unwrap();

    let out = scratch.path().join("undone.fm");
    let error = undo(&journal_path, &out, false).unwrap_err().to_string();
    assert!(
        error.contains("now hashes to") && error.contains("refusing to undo"),
        "{error}"
    );
    assert!(!out.exists(), "a refused undo wrote a file");
}

#[test]
fn a_journal_with_a_header_digest_that_is_not_a_digest_is_refused() {
    let scratch = Scratch::new("bad-digest");
    let path = scratch.path().join("patch.jsonl");
    let journal = Journal {
        header: header("/saves/new.fm", String::from("not a digest")),
        edits: vec![example_edit()],
    };
    journal.write(&path).unwrap();
    let error = Journal::read(&path).unwrap_err().to_string();
    assert!(error.contains("not a SHA-256 digest"), "{error}");
}

#[test]
fn a_journal_line_that_is_not_json_names_its_line() {
    let scratch = Scratch::new("bad-json");
    let path = scratch.path().join("patch.jsonl");
    let journal = Journal {
        header: header("/saves/new.fm", digest('b')),
        edits: Vec::new(),
    };
    fs::write(&path, format!("{}\nnot json\n", journal.header_json())).unwrap();
    let error = Journal::read(&path).unwrap_err().to_string();
    assert!(
        error.contains("line 2") && error.contains("not JSON"),
        "{error}"
    );
}

#[test]
fn a_journal_whose_edit_width_disagrees_with_its_field_is_refused() {
    let scratch = Scratch::new("bad-width");
    let path = scratch.path().join("patch.jsonl");
    let mut edit = example_edit();
    edit.width = 2;
    edit.before.push(0);
    edit.after.push(0);
    Journal {
        header: header("/saves/new.fm", digest('b')),
        edits: vec![edit],
    }
    .write(&path)
    .unwrap();
    let error = Journal::read(&path).unwrap_err().to_string();
    assert!(error.contains("byte(s) wide"), "{error}");
}

/// A save the container reads, with the given sections and no blocks or gaps.
fn write_save(path: &Path, sections: &[(&str, Vec<u8>)]) {
    fn push_string(buf: &mut Vec<u8>, text: &[u8]) {
        buf.extend_from_slice(&(text.len() as u32).to_le_bytes());
        buf.extend_from_slice(text);
    }
    let mut file = Vec::new();
    file.extend_from_slice(FILE_MAGIC);
    file.resize(TRAILER_POINTER_AT as usize, 0);
    file.extend_from_slice(&0u64.to_le_bytes());
    file.resize(HEADER_SIZE as usize, 0);
    let mut root = Vec::new();
    for (name, bytes) in sections {
        let compressed = zstd::bulk::compress(bytes, 1).expect("zstd compresses");
        let offset = file.len() as u64;
        file.extend_from_slice(&compressed);
        root.push((
            (*name).to_owned(),
            offset,
            compressed.len() as u64,
            bytes.len() as u64,
        ));
    }
    let trailer_offset = file.len() as u64;
    let mut payload = Vec::new();
    push_string(&mut payload, b"Miguel Paulo - Benfica");
    payload.extend_from_slice(&(root.len() as u32).to_le_bytes());
    for (name, offset, compressed, decompressed) in &root {
        push_string(&mut payload, name.as_bytes());
        payload.extend_from_slice(&4u32.to_le_bytes());
        payload.extend_from_slice(b".dat");
        payload.extend_from_slice(&(offset - FRAME_BASE).to_le_bytes());
        payload.extend_from_slice(&compressed.to_le_bytes());
        payload.extend_from_slice(&decompressed.to_le_bytes());
        payload.extend_from_slice(&0u64.to_le_bytes());
        payload.extend_from_slice(&0u64.to_le_bytes());
    }
    payload.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(FILE_MAGIC);
    file.resize(trailer_offset as usize + TRAILER_HEADER_SIZE as usize, 0);
    file.extend_from_slice(&zstd::bulk::compress(&payload, 1).expect("zstd compresses"));
    file[TRAILER_POINTER_AT as usize..TRAILER_POINTER_AT as usize + 8]
        .copy_from_slice(&(trailer_offset - TRAILER_POINTER_AT).to_le_bytes());
    fs::write(path, &file).expect("the fixture writes");
}

/// Section bytes with the header every section starts with.
fn section(schema: u16, filler: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x03, 0x01];
    bytes.extend(b"tad.");
    bytes.extend_from_slice(&schema.to_le_bytes());
    bytes.extend_from_slice(filler);
    bytes
}

#[test]
fn undo_restores_a_synthetic_section_byte_for_byte_and_reads_its_values_back() {
    let scratch = Scratch::new("undo");
    let base = 4096;
    let mut game_db = synthetic_game_db(base);
    game_db.resize(base + 256, 0);
    write_record(&mut game_db, base);
    let original = game_db.clone();

    let source = scratch.path().join("source.fm");
    write_save(
        &source,
        &[
            ("game_info", section(4000, &[1u8; 300])),
            (SECTION, section(4001, &game_db)),
        ],
    );

    let layout = &fm27::PLAYER_RECORDS;
    let offsets = crate::patch::player_offsets(&game_db, layout, &fm27::NAME_POOLS).unwrap();
    assert_eq!(offsets.len(), 1);
    let mut db = GameDb::from_located(game_db, &offsets, layout).unwrap();

    let wrote = [
        (
            "ability.current",
            db.set_ability_current(1000, 180).unwrap(),
        ),
        (
            "attribute.acceleration",
            db.set_attribute(1000, "acceleration", 20).unwrap(),
        ),
        (
            "condition",
            db.set_fixed(1000, crate::patch::FixedField::Condition, 5000)
                .unwrap(),
        ),
        (
            "match_sharpness",
            db.set_fixed(1000, crate::patch::FixedField::MatchSharpness, 7500)
                .unwrap(),
        ),
        (
            "transfer_value",
            db.set_fixed(1000, crate::patch::FixedField::TransferValue, 2_500_000)
                .unwrap(),
        ),
        (
            "height",
            db.set_fixed(1000, crate::patch::FixedField::Height, 190)
                .unwrap(),
        ),
        (
            "reputation.home",
            db.set_fixed(1000, crate::patch::FixedField::ReputationHome, 9100)
                .unwrap(),
        ),
        (
            "left_foot",
            db.set_fixed(1000, crate::patch::FixedField::LeftFoot, 18)
                .unwrap(),
        ),
    ];
    let records: Vec<EditRecord> = wrote
        .iter()
        .map(|(name, edit)| EditRecord::new(1000, name, edit))
        .collect();

    let output = scratch.path().join("patched.fm");
    rewrite::rewrite(
        &source,
        &output,
        &[SectionEdit {
            name: String::from(SECTION),
            decompressed: db.into_bytes(),
        }],
    )
    .unwrap();

    let journal_path = scratch.path().join("patch.jsonl");
    Journal::for_patch(&source, &output, records.clone())
        .unwrap()
        .write(&journal_path)
        .unwrap();

    let undone = scratch.path().join("undone.fm");
    let report = undo(&journal_path, &undone, false).unwrap();
    assert_eq!(report.edits, records.len());
    assert_eq!(report.restored.len(), records.len());

    let restored = Container::open(&undone).unwrap();
    assert_eq!(
        restored.section(SECTION).unwrap(),
        original,
        "the undone game_db is not the source's own section"
    );
    assert_eq!(
        restored.section("game_info").unwrap(),
        Container::open(&source)
            .unwrap()
            .section("game_info")
            .unwrap(),
        "an unedited section changed"
    );

    for (record, restored) in records.iter().zip(&report.restored) {
        let field = crate::patch::Field::named(&record.field).unwrap();
        assert_eq!(
            restored.value,
            field.value_from_bytes(&record.before).unwrap(),
            "{} read back differently",
            record.field
        );
    }
}

#[test]
fn undo_refuses_to_write_over_its_journaled_output() {
    let scratch = Scratch::new("same-output");
    let output = scratch.path().join("patched.fm");
    fs::write(&output, b"a file the journal names").unwrap();
    let journal_path = scratch.path().join("patch.jsonl");
    Journal {
        header: header(&output.to_string_lossy(), sha256_file(&output).unwrap()),
        edits: vec![example_edit()],
    }
    .write(&journal_path)
    .unwrap();

    let error = undo(&journal_path, &output, true).unwrap_err().to_string();
    assert!(error.contains("is the journaled output"), "{error}");
}
