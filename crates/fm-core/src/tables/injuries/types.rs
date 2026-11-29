//! Find the table of injury names in a bounded sample of saved match files.

use std::time::Instant;

use unicode_general_category::{GeneralCategory, get_general_category};

use crate::bytes::{byte_at, slice, u16_at, u32_at};
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::json;
use crate::layouts::{InjuryTypeTableLayout, fm26, fm27};
use crate::scan::for_each_match;
use crate::tables::TableRead;

pub(super) struct InjuryType {
    pub id: u16,
    pub name: String,
    flag: u8,
    second_id: u32,
}

pub(super) fn read(container: &Container, info: &SaveInfo) -> Result<Vec<InjuryType>> {
    let layout = match info.game.as_str() {
        "FM26" => &fm26::INJURY_TYPE_TABLE,
        "FM27" => &fm27::INJURY_TYPE_TABLE,
        game => return Err(Error::Corrupt(format!("{game} has no injury type layout"))),
    };
    let matches = container
        .entries()
        .filter(|entry| matches!(entry.extension.as_str(), ".apm" | ".scm"))
        .take(layout.maximum_entries_opened as usize);
    let mut tried = 0;
    for entry in matches {
        if !layout.allow_match_entries {
            return Err(Error::Corrupt(
                "this layout does not support per-match injury types".into(),
            ));
        }
        let label = format!("entry {}{}", entry.name, entry.extension);
        let payload = container.decompress_entry(entry, &label)?;
        if !payload.starts_with(layout.payload_prefix) {
            continue;
        }
        let types = locate(&payload, layout);
        if !types.is_empty() {
            return Ok(types);
        }
        tried += 1;
        if tried >= layout.maximum_entries_tried {
            break;
        }
    }
    Ok(Vec::new())
}

pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    let started = Instant::now();
    let types = read(container, info)?;
    let rows = types.iter().map(InjuryType::json).collect();
    Ok(TableRead {
        rows,
        summary: format!(
            "{} injury types in {:.1} ms",
            types.len(),
            started.elapsed().as_secs_f64() * 1000.0
        ),
    })
}

fn locate(payload: &[u8], layout: &InjuryTypeTableLayout) -> Vec<InjuryType> {
    let mut longest = Vec::new();
    let mut walked_to = 0;
    for_each_match(
        payload,
        &[layout.lead_byte as u8],
        0,
        payload.len(),
        &mut |start| {
            let mut cursor = start as i64;
            if cursor < walked_to {
                return true;
            }
            let mut chain = Vec::new();
            while let Some((entry, next)) = read_record(payload, cursor, layout) {
                if chain
                    .last()
                    .is_some_and(|last: &InjuryType| last.id >= entry.id)
                {
                    break;
                }
                chain.push(entry);
                cursor = next;
            }
            if !chain.is_empty() {
                walked_to = cursor;
            }
            if chain.len() > longest.len() {
                longest = chain;
            }
            true
        },
    );
    if longest.len() < layout.minimum_chain_entries as usize {
        longest.clear();
    }
    longest
}

fn read_record(
    payload: &[u8],
    at: i64,
    layout: &InjuryTypeTableLayout,
) -> Option<(InjuryType, i64)> {
    if byte_at(payload, at) != Some(layout.lead_byte as u8) {
        return None;
    }
    let length = i64::from(u32_at(payload, at + layout.length_offset)?);
    let (low_length, high_length) = layout.length_range;
    if !(low_length..=high_length).contains(&length) {
        return None;
    }
    let text = at + layout.text_offset;
    let text_end = text + length;
    let bytes = slice(payload, text, text_end)?;
    let (low_byte, high_byte) = layout.text_byte_range;
    if !bytes
        .iter()
        .all(|&byte| (low_byte..=high_byte).contains(&i64::from(byte)))
    {
        return None;
    }
    let name = std::str::from_utf8(bytes).ok()?;
    if name.chars().any(|character| {
        matches!(
            get_general_category(character),
            GeneralCategory::Control
                | GeneralCategory::Format
                | GeneralCategory::Unassigned
                | GeneralCategory::PrivateUse
                | GeneralCategory::Surrogate
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
        )
    }) {
        return None;
    }
    let flag = byte_at(payload, text_end)?;
    if !layout.flag_values.contains(&i64::from(flag)) {
        return None;
    }
    Some((
        InjuryType {
            id: u16_at(payload, at + layout.id_offset)?,
            name: name.to_owned(),
            flag,
            second_id: u32_at(payload, text_end + 1)?,
        },
        text_end + layout.trailer_bytes,
    ))
}

impl InjuryType {
    fn json(&self) -> String {
        let mut json = String::new();
        json::object(&mut json, |out| {
            out.number("id", u64::from(self.id));
            out.text("name", &self.name);
            out.object("unknown", |out| {
                out.number("flag", u64::from(self.flag));
                out.number("second_id", u64::from(self.second_id));
            });
        });
        json
    }
}
