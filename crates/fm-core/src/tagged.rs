//! Walking the game database's tagged stream, one `<tag><separator><type><value>` record at a
//! time.
//!
//! Ported from `fmsave`'s `_scan.iter_tagged_values`, quirks included. The tag is stored
//! byte-reversed and must be printable ASCII, the separator byte must be the layout's own, and
//! the type byte says how many value bytes follow. **The walk is strict**: it never steps over a
//! byte it cannot read, so it stops at the first thing that is not a record rather than hunting
//! for the next one. A caller that wants the records after a gap looks for its own anchor and
//! walks again from there. Nothing here fails on malformed bytes; a stream that does not parse
//! simply ends, and the caller decides what that means.
//!
//! Tags are compared as stored rather than decoded, so a walk over 232 MB allocates nothing per
//! record.

use crate::layouts::TaggedStreamLayout;

/// The first and last byte a stored tag may hold.
const LOWEST_TAG_BYTE: u8 = 0x20;
const HIGHEST_TAG_BYTE: u8 = 0x7E;

/// One record's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Value<'a> {
    /// A `u8`, `u16`, `u32` or list count, read as an unsigned number.
    Unsigned(u32),
    /// A length-prefixed UTF-8 string.
    Text(&'a str),
    /// The nil type, which carries no value bytes at all.
    Nil,
}

/// One record of the stream.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tagged<'a> {
    /// The tag bytes exactly as stored, which are the tag reversed.
    stored_tag: &'a [u8],
    /// The stored type byte.
    pub kind: u8,
    pub value: Value<'a>,
}

impl Tagged<'_> {
    /// Whether this record carries `tag`, a tag written the way the game's screens write it.
    pub fn is(&self, tag: &str) -> bool {
        self.stored_tag.len() == tag.len() && self.stored_tag.iter().rev().eq(tag.as_bytes())
    }

    /// The record's value when it is an unsigned number, whatever type byte carried it.
    pub fn number(&self) -> Option<u32> {
        match self.value {
            Value::Unsigned(value) => Some(value),
            _ => None,
        }
    }
}

fn read_u16_at(buf: &[u8], at: usize) -> Option<u16> {
    let bytes = buf.get(at..at + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().expect("2 bytes")))
}

fn read_u32_at(buf: &[u8], at: usize) -> Option<u32> {
    let bytes = buf.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().expect("4 bytes")))
}

/// Walk the stream from `start`, stopping at `end`, at an unknown type byte, or at a value that
/// would run past `end`. `visit` returns false to end the walk early.
pub(crate) fn for_each_tagged(
    buf: &[u8],
    start: i64,
    end: i64,
    layout: &TaggedStreamLayout,
    visit: &mut impl FnMut(Tagged<'_>) -> bool,
) {
    let Ok(tag_bytes) = usize::try_from(layout.tag_bytes) else {
        return;
    };
    let header_bytes = tag_bytes + 2;
    let limit = usize::try_from(end).unwrap_or(usize::MAX).min(buf.len());
    let mut at = usize::try_from(start).unwrap_or(usize::MAX);
    if at >= limit {
        return;
    }
    while at + header_bytes <= limit {
        let stored_tag = &buf[at..at + tag_bytes];
        if stored_tag
            .iter()
            .any(|byte| !(LOWEST_TAG_BYTE..=HIGHEST_TAG_BYTE).contains(byte))
        {
            return;
        }
        if i64::from(buf[at + tag_bytes]) != layout.separator_value {
            return;
        }
        let kind = i64::from(buf[at + tag_bytes + 1]);
        let value_start = at + header_bytes;
        let (value, value_end) = if layout.u8_types.contains(&kind) {
            if value_start + 1 > limit {
                return;
            }
            (
                Value::Unsigned(u32::from(buf[value_start])),
                value_start + 1,
            )
        } else if layout.u16_types.contains(&kind) {
            if value_start + 2 > limit {
                return;
            }
            let Some(value) = read_u16_at(buf, value_start) else {
                return;
            };
            (Value::Unsigned(u32::from(value)), value_start + 2)
        } else if layout.u32_types.contains(&kind) || kind == layout.list_type {
            if value_start + 4 > limit {
                return;
            }
            let Some(value) = read_u32_at(buf, value_start) else {
                return;
            };
            (Value::Unsigned(value), value_start + 4)
        } else if kind == layout.string_type {
            if value_start + 4 > limit {
                return;
            }
            let Some(text_bytes) = read_u32_at(buf, value_start) else {
                return;
            };
            let text_start = value_start + 4;
            if i64::from(text_bytes) > layout.max_string_bytes {
                return;
            }
            let text_end = text_start.saturating_add(text_bytes as usize);
            if text_end > limit {
                return;
            }
            let Some(bytes) = buf.get(text_start..text_end) else {
                return;
            };
            let Ok(text) = std::str::from_utf8(bytes) else {
                return;
            };
            (Value::Text(text), text_end)
        } else if kind == layout.nil_type {
            (Value::Nil, value_start)
        } else {
            return;
        };
        if !visit(Tagged {
            stored_tag,
            kind: kind as u8,
            value,
        }) {
            return;
        }
        at = value_end;
    }
}
