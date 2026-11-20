//! Bounds-checked reads and marker searches at signed record offsets.

use crate::scan::for_each_match;

pub(crate) fn byte_at(buf: &[u8], at: i64) -> Option<u8> {
    usize::try_from(at).ok().and_then(|at| buf.get(at).copied())
}

pub(crate) fn u16_at(buf: &[u8], at: i64) -> Option<u16> {
    let at = usize::try_from(at).ok()?;
    let bytes = buf.get(at..at + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().expect("2 bytes")))
}

pub(crate) fn i16_at(buf: &[u8], at: i64) -> Option<i16> {
    let at = usize::try_from(at).ok()?;
    let bytes = buf.get(at..at + 2)?;
    Some(i16::from_le_bytes(bytes.try_into().expect("2 bytes")))
}

pub(crate) fn u32_at(buf: &[u8], at: i64) -> Option<u32> {
    let at = usize::try_from(at).ok()?;
    let bytes = buf.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().expect("4 bytes")))
}

pub(crate) fn slice(buf: &[u8], from: i64, to: i64) -> Option<&[u8]> {
    let from = usize::try_from(from).ok()?;
    let to = usize::try_from(to).ok()?;
    buf.get(from..to)
}

pub(crate) fn starts_with(buf: &[u8], needle: &[u8], at: i64) -> bool {
    slice(buf, at, at + needle.len() as i64) == Some(needle)
}

/// The first offset in `[from, end)` where `needle` starts, as `bytes.find` reports it.
pub(crate) fn find_bytes(buf: &[u8], needle: &[u8], from: i64, end: i64) -> Option<i64> {
    let from = from.max(0) as usize;
    let end = end.max(0) as usize;
    let mut found = None;
    for_each_match(buf, needle, from, end, &mut |at| {
        found = Some(at as i64);
        false
    });
    found
}

/// The last offset in `[from, end)` where `needle` starts whole, as `bytes.rfind` reports it.
pub(crate) fn rfind_bytes(buf: &[u8], needle: &[u8], from: i64, end: i64) -> Option<i64> {
    let from = from.max(0) as usize;
    let end = end.max(0) as usize;
    let mut found = None;
    for_each_match(buf, needle, from, end, &mut |at| {
        found = Some(at as i64);
        true
    });
    found
}

