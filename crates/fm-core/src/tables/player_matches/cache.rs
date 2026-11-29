//! Walk the fields that establish a player's nullable match history declaration.

use crate::bytes::u32_at;
use crate::info::decode_date;
use crate::layouts::MatchCacheLayout;

const NULL_DATE: &[u8] = b"\x01\x00\x6c\x07";

pub(super) enum Declaration {
    Absent,
    Empty(i64),
    Nonempty(i64),
}

pub(super) fn locate(
    bytes: &[u8],
    record: i64,
    end: i64,
    layout: &MatchCacheLayout,
) -> Option<Declaration> {
    let body = bytes.get(usize::try_from(record).ok()?..usize::try_from(end).ok()?)?;
    if body.is_empty() {
        return None;
    }
    let mut cursor = Cursor {
        data: body,
        at: layout.header_offset as usize,
    };
    read_prefix(&mut cursor, layout)?;
    if !read_predecessor(&mut cursor, layout)? {
        return Some(Declaration::Absent);
    }
    let at = record + cursor.at as i64;
    match cursor.byte()? {
        0 => Some(Declaration::Absent),
        1 => Some(if cursor.byte()? == 0 {
            Declaration::Empty(at)
        } else {
            Declaration::Nonempty(at)
        }),
        _ => None,
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<u8> {
        self.data.get(self.at).copied()
    }

    fn take(&mut self, len: i64) -> Option<&'a [u8]> {
        let end = self.at.checked_add(usize::try_from(len).ok()?)?;
        let bytes = self.data.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn word(&mut self) -> Option<i64> {
        Some(i64::from(u32_at(self.take(4)?, 0)?))
    }

    fn nullable(&mut self, marker: &[u8], width: i64, dates: &[i64]) -> Option<&'a [u8]> {
        if self.peek()? == 0 {
            return self.take(1);
        }
        let item = self.take(width)?;
        (item.starts_with(marker) && dates.iter().all(|&at| date(item, at))).then_some(item)
    }
}

fn date(bytes: &[u8], at: i64) -> bool {
    let at = at as usize;
    bytes
        .get(at..at + 4)
        .is_some_and(|raw| raw == NULL_DATE || decode_date(raw, 0).is_some())
}

fn read_prefix(cursor: &mut Cursor<'_>, layout: &MatchCacheLayout) -> Option<()> {
    let count = cursor.word()?;
    cursor.take(count)?;
    let suffix = cursor.take(layout.header_suffix_bytes)?;
    if !suffix
        .get(layout.header_marker_offset as usize..)?
        .starts_with(layout.header_marker)
    {
        return None;
    }
    read_fixed_rows(cursor, layout)?;
    read_tagged(cursor, layout)?;
    let count = cursor.word()?;
    cursor.take(count * 2)?;
    let (first, second, third) = layout.nullable_prefix_bytes;
    cursor.nullable(b"\x01\x01", first, &[])?;
    cursor.nullable(layout.nullable_prefix_second_marker, second, &[5])?;
    cursor.nullable(b"\x01\x01", third, &[2])?;
    if cursor.take(layout.raw_body_bytes)?.first().copied() != Some(2) {
        return None;
    }
    let reference = cursor.take(layout.reference_bytes)?;
    if reference.get(4).copied() != Some(0)
        || !layout.reference_dates.iter().all(|&at| date(reference, at))
    {
        return None;
    }
    let length = cursor.word()?;
    std::str::from_utf8(cursor.take(length)?).ok()?;
    cursor.take(layout.raw_suffix_bytes)?;
    match cursor.peek()? {
        0 => cursor.take(1).map(|_| ()),
        1 => cursor.take(layout.attribute_block_bytes).map(|_| ()),
        _ => None,
    }
}

fn read_fixed_rows(cursor: &mut Cursor<'_>, layout: &MatchCacheLayout) -> Option<()> {
    if cursor.peek()? == 0 {
        cursor.byte()?;
        return Some(());
    }
    if cursor.take(2)? != b"\x01\x02" {
        return None;
    }
    let count = i64::from(cursor.byte()?);
    let rows = cursor.take(count * layout.fixed_row_bytes)?;
    for row in rows.chunks_exact(layout.fixed_row_bytes as usize) {
        if !row.starts_with(layout.fixed_row_marker)
            || !layout.fixed_row_dates.iter().all(|&at| date(row, at))
        {
            return None;
        }
    }
    Some(())
}

fn read_tagged(cursor: &mut Cursor<'_>, layout: &MatchCacheLayout) -> Option<()> {
    if cursor.peek()? == 0 {
        cursor.byte()?;
        return Some(());
    }
    match cursor.take(2)? {
        b"\x01\x00" => return Some(()),
        b"\x01\x01" => {}
        _ => return None,
    }
    let count = cursor.word()?;
    if count * 8 > (cursor.data.len() - cursor.at) as i64 {
        return None;
    }
    for _ in 0..count {
        let tag = cursor.take(8)?;
        if tag[0] != 5 || tag[6] != 1 || !date(tag, 2) {
            return None;
        }
        match tag[7] {
            10 => {
                if !cursor
                    .take(layout.tagged_expression_bytes)?
                    .starts_with(layout.tagged_expression_prefix)
                {
                    return None;
                }
            }
            11 => {
                let children = cursor.word()?;
                let bytes = cursor.take(children * layout.tagged_child_bytes)?;
                if !bytes
                    .chunks_exact(layout.tagged_child_bytes as usize)
                    .all(|child| child.starts_with(b"\x01\x02"))
                {
                    return None;
                }
            }
            kind => {
                let &(_, width) = layout
                    .tagged_scalar_bytes
                    .iter()
                    .find(|&&(tag, _)| tag == i64::from(kind))?;
                cursor.take(width)?;
            }
        }
    }
    Some(())
}

/// False is the containing-null form. None means the preceding fields did not frame.
fn read_predecessor(cursor: &mut Cursor<'_>, layout: &MatchCacheLayout) -> Option<bool> {
    match cursor.byte()? {
        0 => return Some(false),
        1 => {}
        _ => return None,
    }
    let medical_count = cursor.byte()?;
    if i64::from(medical_count) * layout.medical_row_bytes > (cursor.data.len() - cursor.at) as i64
    {
        return None;
    }
    for _ in 0..medical_count {
        let head = cursor.take(4)?;
        let optional = head[3];
        if i64::from(head[0]) != layout.medical_row_lead_byte || optional > 1 {
            return None;
        }
        let extra = i64::from(optional) * layout.medical_optional_bytes;
        let rest = cursor.take(layout.medical_row_bytes + extra - 4)?;
        if !date(rest, extra)
            || (optional == 1 && (rest.first().copied() != Some(1) || !date(rest, 1)))
        {
            return None;
        }
    }

    let dated_count = cursor.byte()?;
    for _ in 0..dated_count {
        read_dated_child(cursor, layout)?;
    }
    let (first, second, third, fourth, fifth) = layout.nullable_suffix_bytes;
    let value = cursor.nullable(
        layout.nullable_suffix_first_marker,
        first,
        &[layout.nullable_suffix_first_date_offset],
    )?;
    if value.last().copied() != Some(0) {
        return None;
    }
    cursor.nullable(b"\x01\x05", second, &[])?;
    cursor.nullable(b"\x01\x04", third, &[26, 30])?;
    cursor.nullable(b"\x01\x01", fourth, &[10])?;
    cursor.nullable(b"\x01\x01", fifth, &[14])?;
    Some(true)
}

fn read_dated_child(cursor: &mut Cursor<'_>, layout: &MatchCacheLayout) -> Option<()> {
    let remaining = cursor.data.get(cursor.at..)?;
    if remaining
        .get(layout.dated_child_marker_offset as usize)
        .copied()
        != Some(5)
        || !date(remaining, layout.dated_child_date_offset)
    {
        return None;
    }
    let kind = *remaining.get(layout.dated_child_type_offset as usize)?;
    let &(_, width) = layout
        .dated_child_widths
        .iter()
        .find(|&&(tag, _)| tag == i64::from(kind))?;
    cursor.take(width)?;
    if cursor.data.get(cursor.at..)?.starts_with(b"\xff\x00") {
        cursor.take(2)?;
    } else {
        let attachment = cursor.take(layout.dated_attachment_bytes)?;
        if !attachment.starts_with(b"\x03\x01\x01")
            || !date(attachment, 3)
            || attachment.get(12).copied() != Some(0)
            || attachment.get(17).copied() != Some(0)
        {
            return None;
        }
    }
    Some(())
}
