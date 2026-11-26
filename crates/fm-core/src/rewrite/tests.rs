//! Rewriting against real files, plus the live save when this machine has one.
//!
//! A rewrite copies bytes, so its tests compare bytes: a fixture save of the shape the game
//! writes, with an unlisted frame between two sections and a named block after the entries the
//! reader lists.

// A `Vec<Range<u64>>` holding one range is exactly what `verify` takes; the lint reads it as a
// range that was meant to be expanded into a Vec of every offset.
#![allow(clippy::single_range_in_vec_init)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::container::{
    Container, FILE_MAGIC, FRAME_BASE, HEADER_SIZE, TRAILER_HEADER_SIZE, TRAILER_POINTER_AT,
};

const SAVE_NAME: &str = "Carlos Silva - Benfica";

/// Two words the directory keeps without explaining them, given values a rewrite has to carry.
const UNKNOWN_FIRST: u64 = 0x1122_3344_5566_7788;
const UNKNOWN_SECOND: u64 = 0x99aa_bbcc_ddee_ff00;

/// A folder of its own for one test, removed when the test ends however it ends, which is also
/// what deletes the rewritten saves the test made.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!(
            "fm-scoutr-rewrite-{}-{unique}-{name}",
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

fn put(buf: &mut [u8], at: usize, bytes: &[u8]) {
    buf[at..at + bytes.len()].copy_from_slice(bytes);
}

fn push_string(buf: &mut Vec<u8>, text: &[u8]) {
    buf.extend_from_slice(&(text.len() as u32).to_le_bytes());
    buf.extend_from_slice(text);
}

/// Section bytes with the header every section starts with: the magic pair, the extension
/// reversed, and the schema number.
fn section(schema: u16, filler: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x03, 0x01];
    bytes.extend(b"tad."); // ".dat", reversed
    bytes.extend_from_slice(&schema.to_le_bytes());
    bytes.extend_from_slice(filler);
    bytes
}

/// One frame appended to the fixture, and what the directory has to say about it.
fn append_frame(file: &mut Vec<u8>, name: &str, bytes: &[u8]) -> (String, u64, u64, u64) {
    let compressed = zstd::bulk::compress(bytes, 1).expect("zstd compresses");
    let offset = file.len() as u64;
    file.extend_from_slice(&compressed);
    (
        name.to_owned(),
        offset,
        compressed.len() as u64,
        bytes.len() as u64,
    )
}

fn push_entry(payload: &mut Vec<u8>, frame: &(String, u64, u64, u64)) {
    let (name, offset, compressed, decompressed) = frame;
    push_string(payload, name.as_bytes());
    payload.extend_from_slice(&4u32.to_le_bytes());
    payload.extend_from_slice(b".dat");
    payload.extend_from_slice(&(offset - FRAME_BASE).to_le_bytes());
    payload.extend_from_slice(&compressed.to_le_bytes());
    payload.extend_from_slice(&decompressed.to_le_bytes());
    payload.extend_from_slice(&UNKNOWN_FIRST.to_le_bytes());
    payload.extend_from_slice(&UNKNOWN_SECOND.to_le_bytes());
}

/// A named block of frames: its name, and the name and bytes of each frame in it.
struct Block<'a> {
    name: &'a str,
    frames: Vec<(&'a str, Vec<u8>)>,
}

/// A save the container reads: header, one frame per section, then the directory. `gap` is an
/// extra frame the directory never names, written after the first section. `block` is a named
/// block of frames after the root entries, which is where the reader stops reading.
fn write_save(
    path: &Path,
    sections: &[(&str, Vec<u8>)],
    gap: Option<Vec<u8>>,
    block: Option<&Block>,
) {
    let mut file = Vec::new();
    file.extend_from_slice(FILE_MAGIC);
    file.resize(TRAILER_POINTER_AT as usize, 0);
    file.extend_from_slice(&0u64.to_le_bytes()); // the trailer pointer, patched below
    file.resize(HEADER_SIZE as usize, 0);
    let mut root = Vec::new();
    for (index, (name, bytes)) in sections.iter().enumerate() {
        if index == 1
            && let Some(gap) = &gap
        {
            let compressed = zstd::bulk::compress(gap, 1).expect("zstd compresses");
            file.extend_from_slice(&compressed);
        }
        root.push(append_frame(&mut file, name, bytes));
    }
    let mut blocked = Vec::new();
    if let Some(block) = &block {
        for (name, bytes) in &block.frames {
            blocked.push(append_frame(&mut file, name, bytes));
        }
    }
    let trailer_offset = file.len() as u64;
    let mut payload = Vec::new();
    push_string(&mut payload, SAVE_NAME.as_bytes());
    payload.extend_from_slice(&(root.len() as u32).to_le_bytes());
    for frame in &root {
        push_entry(&mut payload, frame);
    }
    if let Some(block) = &block {
        payload.extend_from_slice(&1u32.to_le_bytes());
        push_string(&mut payload, block.name.as_bytes());
        payload.extend_from_slice(&(blocked.len() as u32).to_le_bytes());
        for frame in &blocked {
            push_entry(&mut payload, frame);
        }
    }
    payload.extend_from_slice(&0u32.to_le_bytes()); // the zero word that ends the directory
    file.extend_from_slice(FILE_MAGIC);
    file.resize(trailer_offset as usize + TRAILER_HEADER_SIZE as usize, 0);
    file.extend_from_slice(&zstd::bulk::compress(&payload, 1).expect("zstd compresses"));
    put(
        &mut file,
        TRAILER_POINTER_AT as usize,
        &(trailer_offset - TRAILER_POINTER_AT).to_le_bytes(),
    );
    fs::write(path, &file).expect("the fixture writes");
}

/// The fixture every test starts from: two sections with a frame the directory never names
/// between them, and a block of two more frames after them.
fn fixture(folder: &Path, name: &str) -> PathBuf {
    let path = folder.join(name);
    write_save(
        &path,
        &[
            ("game_info", section(4000, &[1u8; 300])),
            ("game_db", section(4001, &[2u8; 500])),
        ],
        Some(vec![9u8; 200]),
        Some(&Block {
            name: "match_archive",
            frames: vec![("match_1", vec![7u8; 120]), ("match_2", vec![8u8; 130])],
        }),
    );
    path
}

fn payload_of(path: &Path) -> Vec<u8> {
    let container = Container::open(path).expect("the save opens");
    let mut file = File::open(container.path()).expect("the save opens");
    read_payload(&mut file, &container).expect("the directory reads")
}

fn frame_bytes(path: &Path, of: &str) -> Vec<u8> {
    let bytes = fs::read(path).expect("the save reads");
    let container = Container::open(path).expect("the save opens");
    let entry = container.entry(of).expect("the section is listed");
    bytes[entry.frame_offset as usize..entry.frame_end() as usize].to_vec()
}

/// The bytes before the trailer, which a rewrite with no edits must not have touched.
fn frame_area(path: &Path) -> Vec<u8> {
    let bytes = fs::read(path).expect("the save reads");
    let container = Container::open(path).expect("the save opens");
    bytes[..container.trailer_offset as usize].to_vec()
}

#[test]
fn a_rewrite_with_no_edits_copies_the_frame_area_and_the_directory_byte_for_byte() {
    let scratch = Scratch::new("no-edits");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");

    let report = rewrite(&save, &out, &[]).expect("the save rewrites");

    assert_eq!(report.entries, 2, "the reader lists two entries");
    assert!(report.replaced.is_empty());
    assert_eq!(
        frame_area(&out),
        frame_area(&save),
        "every frame, named or not, is the source's own bytes"
    );
    assert_eq!(
        payload_of(&out),
        payload_of(&save),
        "no offset moved, so the directory is the source's own bytes too"
    );
    let source = Container::open(&save).expect("the source opens");
    let written = Container::open(&out).expect("the output opens");
    assert_eq!(written.save_name, source.save_name);
    for (mine, theirs) in source.entries().zip(written.entries()) {
        assert_eq!(
            (&mine.name, mine.frame_offset),
            (&theirs.name, theirs.frame_offset)
        );
        assert_eq!(mine.trailing_values, theirs.trailing_values);
    }
    verify(&save, &out, &[]).expect("nothing moved");
    assert!(!scratch.path().join("out.fm.writing").exists());
}

#[test]
fn an_edit_replaces_its_frame_and_shifts_the_frames_after_it() {
    let scratch = Scratch::new("one-edit");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");
    let mut edited = section(4000, &[1u8; 300]);
    edited[100] = 0x5a;
    let source = Container::open(&save).expect("the source opens");
    let before = source.entry("game_info").expect("game_info is listed");
    let (before_offset, before_len) = (before.frame_offset, before.compressed_size);

    let report = rewrite(
        &save,
        &out,
        &[SectionEdit {
            name: "game_info".to_owned(),
            decompressed: edited.clone(),
        }],
    )
    .expect("the save rewrites");

    assert_eq!(report.replaced, vec!["game_info".to_owned()]);
    let written = Container::open(&out).expect("the output opens");
    let after = written.entry("game_info").expect("game_info is listed");
    assert_eq!(after.decompressed_size, edited.len() as u64);
    assert_eq!(after.frame_offset, before_offset);
    let delta = after.compressed_size as i64 - before_len as i64;
    let shifted = written.entry("game_db").expect("game_db is listed");
    assert_eq!(
        shifted.frame_offset as i64,
        source
            .entry("game_db")
            .expect("game_db is listed")
            .frame_offset as i64
            + delta,
        "the frame after a replaced one moves by what the replacement changed"
    );
    assert_eq!(written.section("game_info").expect("it reads"), edited);
    assert_eq!(
        frame_bytes(&out, "game_db"),
        frame_bytes(&save, "game_db"),
        "an unedited frame is the source's own bytes, not a recompression"
    );
    verify(
        &save,
        &out,
        &[EditRange {
            name: "game_info".to_owned(),
            ranges: vec![100..101],
        }],
    )
    .expect("the one byte the caller meant to change is the one byte that moved");
}

#[test]
fn a_verification_names_the_first_byte_that_moved_outside_its_ranges() {
    let scratch = Scratch::new("outside");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");
    let mut edited = section(4000, &[1u8; 300]);
    edited[100] = 0x5a;
    rewrite(
        &save,
        &out,
        &[SectionEdit {
            name: "game_info".to_owned(),
            decompressed: edited,
        }],
    )
    .expect("the save rewrites");

    let error = verify(&save, &out, &[]).expect_err("an unedited claim is refused");
    assert!(error.to_string().contains("differs at byte 100"), "{error}");
    let error = verify(
        &save,
        &out,
        &[EditRange {
            name: "game_info".to_owned(),
            ranges: vec![10..20],
        }],
    )
    .expect_err("a range that misses the change is refused");
    assert!(error.to_string().contains("byte 100"), "{error}");
    verify(
        &save,
        &out,
        &[EditRange {
            name: "game_info".to_owned(),
            ranges: vec![10..20, 95..105],
        }],
    )
    .expect("one range of the two accounts for it");
}

#[test]
fn an_edit_of_a_section_the_save_does_not_list_is_refused() {
    let scratch = Scratch::new("unknown-section");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");
    let before = fs::read(&save).expect("the source reads");

    let error = rewrite(
        &save,
        &out,
        &[SectionEdit {
            name: "no_such_section".to_owned(),
            decompressed: vec![1, 2, 3],
        }],
    )
    .expect_err("an unknown section is refused");

    assert!(error.to_string().contains("no section named"), "{error}");
    assert!(!out.exists(), "a refused rewrite writes nothing");
    assert_eq!(fs::read(&save).expect("the source reads"), before);
}

#[test]
fn an_empty_replacement_is_refused() {
    let scratch = Scratch::new("empty");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");

    let error = rewrite(
        &save,
        &out,
        &[SectionEdit {
            name: "game_info".to_owned(),
            decompressed: Vec::new(),
        }],
    )
    .expect_err("an empty replacement is refused");

    assert!(error.to_string().contains("empty"), "{error}");
    assert!(!out.exists());
}

#[test]
fn editing_one_section_twice_is_refused() {
    let scratch = Scratch::new("twice");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");

    let error = rewrite(
        &save,
        &out,
        &[
            SectionEdit {
                name: "game_info".to_owned(),
                decompressed: section(4000, &[3u8; 300]),
            },
            SectionEdit {
                name: "game_info".to_owned(),
                decompressed: section(4000, &[4u8; 300]),
            },
        ],
    )
    .expect_err("one frame holds one section");

    assert!(error.to_string().contains("twice"), "{error}");
    assert!(!out.exists());
}

#[test]
fn rewriting_a_save_onto_itself_is_refused() {
    let scratch = Scratch::new("onto-itself");
    let save = fixture(scratch.path(), "source.fm");
    let before = fs::read(&save).expect("the source reads");

    let error = rewrite(&save, &save, &[]).expect_err("a save may not be its own output");

    assert!(error.to_string().contains("over its own source"), "{error}");
    assert_eq!(fs::read(&save).expect("the source reads"), before);
}

#[test]
fn rewriting_over_an_existing_file_is_refused() {
    let scratch = Scratch::new("existing-refused");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");
    let original = b"not a save\n".to_vec();
    fs::write(&out, &original).expect("the output file is made");

    let error = rewrite(&save, &out, &[]).expect_err("an existing file is not a destination");

    assert!(error.to_string().contains("already exists"), "{error}");
    assert_eq!(
        fs::read(&out).expect("the output reads"),
        original,
        "the refused run must leave the file it found alone"
    );
}

#[test]
fn rewriting_over_an_existing_file_with_replace_writes_it() {
    let scratch = Scratch::new("existing-replace");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");
    fs::write(&out, b"not a save\n").expect("the output file is made");

    let report = rewrite_with(&save, &out, &[], Existing::Replace)
        .expect("the replacement writes");

    assert!(report.bytes > 0, "the replacement has bytes of its own");
    let container = Container::open(&out).expect("the replacement opens as a save");
    assert_eq!(container.save_name, SAVE_NAME);
    assert_ne!(
        fs::read(&out).expect("the output reads"),
        b"not a save\n".to_vec(),
        "the file that was there is gone"
    );
}

#[test]
fn a_refused_replacement_leaves_the_existing_output_untouched() {
    let scratch = Scratch::new("refused-replacement");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");
    let original = b"not a save\n".to_vec();
    fs::write(&out, &original).expect("the output file is made");

    // The save lists no such section, so the plan refuses before anything is written.
    let error = rewrite_with(
        &save,
        &out,
        &[SectionEdit {
            name: "no_such_section".to_owned(),
            decompressed: section(4000, &[3u8; 300]),
        }],
        Existing::Replace,
    )
    .expect_err("the save lists no section by that name");

    assert!(error.to_string().contains("lists no section"), "{error}");
    assert_eq!(
        fs::read(&out).expect("the output reads"),
        original,
        "a replacement that never got written must not touch what it found"
    );
}

#[cfg(unix)]
#[test]
fn a_rewritten_save_is_as_private_as_the_save_it_came_from() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = Scratch::new("permissions");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");
    fs::set_permissions(&save, fs::Permissions::from_mode(0o600)).expect("the source is private");

    rewrite(&save, &out, &[]).expect("the save rewrites");

    let mode = fs::metadata(&out)
        .expect("the output's metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o600,
        "a new file's umask is not the save's own permissions"
    );
}

#[test]
fn a_failed_write_leaves_neither_the_output_nor_a_writing_file() {
    let scratch = Scratch::new("failed");
    let save = fixture(scratch.path(), "source.fm");
    let out = scratch.path().join("out.fm");
    // A folder where the write file goes: the write cannot start, and nothing of the source
    // may be left behind under either name.
    fs::create_dir(scratch.path().join("out.fm.writing")).expect("the folder is made");

    rewrite(&save, &out, &[]).expect_err("a write into a folder is refused");

    assert!(!out.exists(), "no output appears");
    assert!(
        scratch.path().join("out.fm.writing").is_dir(),
        "the failed write leaves no file behind the folder"
    );
}

#[test]
fn the_directory_keeps_the_block_the_reader_stops_at() {
    let scratch = Scratch::new("block");
    let save = fixture(scratch.path(), "source.fm");
    let payload = payload_of(&save);

    let directory = parse_directory(&payload).expect("the directory parses");

    assert_eq!(directory.root, 2, "the reader lists the two root entries");
    assert_eq!(
        directory.entries.len(),
        4,
        "the block's own entries are found after the reader stops"
    );
    let names: Vec<&str> = directory
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, vec!["game_info", "game_db", "match_1", "match_2"]);
    // With nothing replaced, every offset stays where it is, so the patched payload is the
    // source payload: the block is carried, not re-made.
    assert_eq!(
        patch_payload(&payload, &directory, &[]).expect("the payload patches"),
        payload
    );
    let container = Container::open(&save).expect("the save opens");
    check_directory_agrees(&directory, &container).expect("the writer and the reader agree");
}

#[test]
fn a_directory_that_does_not_end_where_its_blocks_say_is_refused() {
    let scratch = Scratch::new("bad-payload");
    let save = fixture(scratch.path(), "source.fm");
    let mut payload = payload_of(&save);
    payload.extend_from_slice(b"trailing bytes");

    let error = parse_directory(&payload).expect_err("a directory past its end is refused");

    assert!(error.to_string().contains("after its end"), "{error}");
}

/// The live save the round trips read, or nothing. A machine without one skips silently, so
/// the suite stays green where no save was ever played.
fn live_save() -> Option<PathBuf> {
    let in_scout = std::env::var_os("FM27_SCOUT")
        .map(|root| PathBuf::from(root).join("state").join("current.fm"));
    let in_games = std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Games/FM27-test/scout/state/current.fm"));
    [in_scout, in_games]
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
}

#[test]
fn a_real_save_rewrites_with_no_edits_and_verifies_clean() {
    let Some(save) = live_save() else {
        return;
    };
    let scratch = Scratch::new("real-no-edits");
    let out = scratch.path().join("current.fm");

    let report = rewrite(&save, &out, &[]).expect("the live save rewrites");

    let source = Container::open(&save).expect("the source opens");
    let written = Container::open(&out).expect("the output opens");
    assert_eq!(report.entries, source.entries.len());
    assert_eq!(written.entries.len(), source.entries.len());
    assert_eq!(
        frame_area(&out),
        frame_area(&save),
        "no frame of a real save moved"
    );
    assert_eq!(payload_of(&out), payload_of(&save));
    for (mine, theirs) in source.sections().zip(written.sections()) {
        assert_eq!(mine.name, theirs.name);
        let before = source.section(&mine.name).expect("the section reads");
        let after = written.section(&theirs.name).expect("the section reads");
        assert_eq!(before, after, "section {:?} differs", mine.name);
        assert_eq!(
            crate::info::section_schema(&before, &mine.extension).expect("a schema"),
            crate::info::section_schema(&after, &theirs.extension).expect("a schema"),
        );
    }
    verify(&save, &out, &[]).expect("nothing moved in a real save");
}

#[test]
fn a_real_save_takes_a_one_byte_edit_and_still_reads_as_a_save() {
    let Some(save) = live_save() else {
        return;
    };
    let scratch = Scratch::new("real-one-byte");
    let out = scratch.path().join("current.fm");
    let source = Container::open(&save).expect("the source opens");
    let bytes = source.section("game_info").expect("game_info reads");
    // The last byte of the section is as good an offset as any: the test needs no layout, and
    // the section's own header and schema number stay where the game reads them.
    let at = bytes.len() - 1;
    let mut edited = bytes;
    edited[at] ^= 0x01;

    rewrite(
        &save,
        &out,
        &[SectionEdit {
            name: "game_info".to_owned(),
            decompressed: edited.clone(),
        }],
    )
    .expect("the live save rewrites");

    let written = Container::open(&out).expect("the output opens");
    let listed: Vec<(String, String)> = source
        .entries()
        .map(|entry| (entry.name.clone(), entry.extension.clone()))
        .collect();
    let also_listed: Vec<(String, String)> = written
        .entries()
        .map(|entry| (entry.name.clone(), entry.extension.clone()))
        .collect();
    assert_eq!(listed, also_listed, "the entry list is the same list");
    assert_eq!(written.section("game_info").expect("it reads"), edited);
    verify(
        &save,
        &out,
        &[EditRange {
            name: "game_info".to_owned(),
            ranges: vec![at as u64..at as u64 + 1],
        }],
    )
    .expect("only the byte the caller edited moved");
}
