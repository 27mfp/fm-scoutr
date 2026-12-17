//! A save the apply and preset tests can write to, built from the same synthetic record the
//! patch tests use.
//!
//! The metadata sections are the shape the backup tests write, because `SaveInfo` has to accept
//! the fixture before `GameDb` will decode it: a build string in the summary, a matching build
//! word and clock in `game_info`, and a `game_db` whose name pools and record scan cleanly.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::container::{
    FILE_MAGIC, FRAME_BASE, HEADER_SIZE, TRAILER_HEADER_SIZE, TRAILER_POINTER_AT,
};
use crate::info::FM27_REGISTERED_BUILD;
use crate::scan::fixtures::{synthetic_game_db, write_record};

const SAVE_NAME: &str = "Miguel Paulo - Benfica";

/// Where FM27's `game_info` layout reads each field, from the end of the database version.
const BUILD_WORD_AFTER_VERSION: usize = 38;
const FILENAME_COUNT_AFTER_VERSION: usize = 167;
const GAME_DATE_AFTER_VERSION: usize = 174;
const LATE_BUILD_WORD_AFTER_VERSION: usize = 400;

/// A date word the fixture clock reads as 1 November 2026.
const GAME_DATE: [u8; 4] = [0x31, 0x01, 0xea, 0x07];

/// A folder of its own for one test, removed when the test ends however it ends.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!(
            "fm-scoutr-apply-{}-{unique}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("the scratch folder is made");
        Scratch(folder)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// The fixture save in this folder, with one synthetic player record.
    pub(crate) fn save(&self, name: &str, build: &str) -> PathBuf {
        let path = self.0.join(name);
        write_save(&path, build);
        path
    }

    /// The fixture save with an unregistered build string.
    pub(crate) fn borrowed_save(&self, name: &str) -> PathBuf {
        self.save(name, "27.0.0+2493426")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A `game_db` section with one record at `base`, before the section header is added.
pub(crate) fn game_db_bytes(base: usize) -> Vec<u8> {
    let mut bytes = synthetic_game_db(base);
    bytes.resize(base + 256, 0);
    write_record(&mut bytes, base);
    bytes
}

fn put(buf: &mut [u8], at: usize, bytes: &[u8]) {
    buf[at..at + bytes.len()].copy_from_slice(bytes);
}

fn push_string(buf: &mut Vec<u8>, text: &[u8]) {
    buf.extend_from_slice(&(text.len() as u32).to_le_bytes());
    buf.extend_from_slice(text);
}

fn build_number(build: &str) -> u32 {
    build
        .rsplit_once('+')
        .and_then(|(_, number)| number.parse().ok())
        .expect("a fixture build string ends with its build number")
}

fn game_info(build: &str) -> Vec<u8> {
    let number = build_number(build);
    let mut bytes = section_header(4000);
    push_string(&mut bytes, b"27.0");
    let version_end = bytes.len();
    bytes.resize(version_end + 512, 0);
    put(
        &mut bytes,
        version_end + BUILD_WORD_AFTER_VERSION,
        &number.to_le_bytes(),
    );
    // An empty filename list, so the clock sits at its unshifted offset.
    put(
        &mut bytes,
        version_end + FILENAME_COUNT_AFTER_VERSION,
        &0u32.to_le_bytes(),
    );
    put(
        &mut bytes,
        version_end + GAME_DATE_AFTER_VERSION,
        &GAME_DATE,
    );
    put(
        &mut bytes,
        version_end + LATE_BUILD_WORD_AFTER_VERSION,
        &number.to_le_bytes(),
    );
    bytes
}

fn save_game_summary(build: &str) -> Vec<u8> {
    let mut bytes = section_header(4000);
    push_string(&mut bytes, b"fixture setup");
    push_string(&mut bytes, build.as_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 8]);
    push_string(&mut bytes, b"miguel paulo");
    push_string(&mut bytes, b"benfica");
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&GAME_DATE);
    bytes
}

/// The 8-byte header every section starts with.
fn section_header(schema: u16) -> Vec<u8> {
    let mut bytes = vec![0x03, 0x01];
    bytes.extend(b"tad."); // ".dat", reversed
    bytes.extend_from_slice(&schema.to_le_bytes());
    bytes
}

/// Section bytes with the header every section starts with.
fn section(schema: u16, filler: &[u8]) -> Vec<u8> {
    let mut bytes = section_header(schema);
    bytes.extend_from_slice(filler);
    bytes
}

/// A save file the container reads, with the registered build unless `build` says otherwise.
fn write_save(path: &Path, build: &str) {
    write_save_with_game_db(path, build, &game_db_bytes(4096));
}

/// A save file whose `game_db` is the caller's own bytes, before the section header is added.
pub(crate) fn write_save_with_game_db(path: &Path, build: &str, game_db: &[u8]) {
    write_sections(path, build, game_db, 4001, false);
}

pub(crate) fn write_sections(
    path: &Path,
    build: &str,
    game_db: &[u8],
    schema: u16,
    with_humans: bool,
) {
    let mut sections = vec![
        ("game_info", game_info(build)),
        ("save_game_summary", save_game_summary(build)),
        ("game_db", section(schema, game_db)),
    ];
    if with_humans {
        sections.push(("humans", section(24, &[0, 0])));
    }

    let mut file = Vec::new();
    file.extend_from_slice(FILE_MAGIC);
    file.resize(TRAILER_POINTER_AT as usize, 0);
    file.extend_from_slice(&0u64.to_le_bytes()); // the trailer pointer, patched below
    file.resize(HEADER_SIZE as usize, 0);
    let mut entries = Vec::new();
    for (name, bytes) in &sections {
        let compressed = zstd::bulk::compress(bytes, 1).expect("zstd compresses");
        let offset = file.len() as u64;
        file.extend_from_slice(&compressed);
        entries.push((*name, offset, compressed.len() as u64, bytes.len() as u64));
    }
    let trailer_offset = file.len() as u64;
    let mut payload = Vec::new();
    push_string(&mut payload, SAVE_NAME.as_bytes());
    payload.extend_from_slice(&(sections.len() as u32).to_le_bytes());
    for (name, offset, compressed, decompressed) in entries {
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
    put(
        &mut file,
        TRAILER_POINTER_AT as usize,
        &(trailer_offset - TRAILER_POINTER_AT).to_le_bytes(),
    );
    fs::write(path, &file).expect("the fixture writes");
}

/// The registered build string, so a caller can name it in an error assertion.
pub(crate) const REGISTERED_BUILD: &str = FM27_REGISTERED_BUILD;
