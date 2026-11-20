//! Walk the counted arrays and lists of the injury manager section.

use std::ops::Range;

use crate::bytes::{byte_at, u16_at, u32_at};
use crate::container::{Error, Result};
use crate::info::{Date, decode_date, decode_time_slot};
use crate::layouts::InjuryManagerLayout;
use crate::scan::MISSING_REFERENCE;

pub(super) enum Injury {
    History {
        team_id: Option<u32>,
        cause: u8,
        severity: u8,
    },
    Typed {
        type_id: u16,
        r11: u8,
        r12: u8,
    },
}

pub(super) struct Row {
    pub selector: u32,
    pub date: Option<Date>,
    pub time_slot: u16,
    pub lead: u8,
    pub injury: Injury,
}

pub(super) fn read(section: &[u8], layout: &InjuryManagerLayout) -> Result<Vec<Row>> {
    let mut cursor = layout.arrays_offset;
    let mut arrays = Vec::with_capacity(layout.array_strides.len());
    for (index, &stride) in layout.array_strides.iter().enumerate() {
        let range = take_counted(section, &mut cursor, stride, "array", index)?;
        if index as i64 == layout.typed_array_index && !layout.allow_typed_rows && !range.is_empty()
        {
            return Err(invalid("this layout does not support nonempty typed rows"));
        }
        arrays.push(range);
    }
    for (index, &stride) in layout.list_entry_bytes.iter().enumerate() {
        let range = take_counted(section, &mut cursor, stride, "list", index)?;
        if layout.require_empty_lists && !range.is_empty() {
            return Err(invalid(
                "this layout does not support nonempty auxiliary lists",
            ));
        }
    }
    if section.get(cursor as usize..) != Some(layout.tail) {
        return Err(invalid(format!(
            "expected the section's tail at offset {cursor}"
        )));
    }

    let mut rows = Vec::new();
    for (array, typed) in [
        (layout.log_array_index, false),
        (layout.typed_array_index, true),
    ] {
        let stride = layout.array_strides[array as usize] as usize;
        for at in arrays[array as usize].clone().step_by(stride) {
            rows.push(
                read_row(section, at, typed, layout)
                    .ok_or_else(|| invalid(format!("the row at offset {at} is truncated")))?,
            );
        }
    }
    Ok(rows)
}

fn take_counted(
    section: &[u8],
    cursor: &mut i64,
    stride: i64,
    kind: &str,
    index: usize,
) -> Result<Range<i64>> {
    let count = i64::from(
        u32_at(section, *cursor)
            .ok_or_else(|| invalid(format!("missing count for {kind} {index}")))?,
    );
    let start = *cursor + 4;
    if count > (section.len() as i64 - start) / stride {
        return Err(invalid(format!(
            "{kind} {index} claims {count} entries of {stride} bytes"
        )));
    }
    *cursor = start + count * stride;
    Ok(start..*cursor)
}

fn read_row(section: &[u8], at: i64, typed: bool, layout: &InjuryManagerLayout) -> Option<Row> {
    let byte = |offset| byte_at(section, at + offset);
    let injury = if typed {
        Injury::Typed {
            type_id: u16_at(section, at + layout.typed_type_offset)?,
            r11: byte(layout.typed_r11_offset)?,
            r12: byte(layout.typed_r12_offset)?,
        }
    } else {
        let stored_team = u32_at(section, at + layout.log_team_offset)?;
        Injury::History {
            team_id: (!matches!(stored_team, 0 | MISSING_REFERENCE)).then_some(stored_team),
            cause: byte(layout.log_cause_offset)?,
            severity: byte(layout.log_severity_offset)?,
        }
    };
    let date_at = (at + layout.date_offset) as u64;
    Some(Row {
        injury,
        lead: byte(0)?,
        selector: u32_at(section, at + layout.selector_offset)?,
        date: decode_date(section, date_at),
        time_slot: decode_time_slot(section, date_at)?,
    })
}

fn invalid(message: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("injury_manager: {message}"))
}
