//! The team sheet: the team selection screen's player table read by name, composed in Rust on
//! the UI primitives (ADR 0011).
//!
//! `game_people` gives each selected person's identity and selection index but no name; the
//! table gives names, positions, shirt numbers and status flags but no identity. The table lists
//! the eleven first, in selection-index order (0 the goalkeeper to 10), then the bench as "S1" to
//! "S9" (selection index 10 + n), then everyone else under "Escolha". So a row's place in the
//! table is its selection index, and the identity joins on it (live 2026-12-01: moving players
//! between slots 4 and 5 with `game_lineup_set` moved their rows the same way).
//!
//! The table is virtualised: its rows rebind as it scrolls, and a row's texts bind a moment after
//! the scroll moves, so each offset is read after a pause.

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::ui::{find, not_confirmed, open_panels, pause, shown, strip_markup};
use crate::reply::{ToolError, ToolResult};

const TEAM_SELECTION: &str = "FullScreenTeamSelection";
/// The role cell of a row: a pitch position, a bench slot, or the "Escolha" of a player left out.
/// The player table, the anchor the row search starts from.
const TABLE: &str = "Table";
const STARTING: &str = "StartingXI";
const BENCH: &str = "Sub";
const LEFT_OUT: &str = "Pick";
const SHIRT: &str = "fm-tactics-shirt-number";
const GOALS: &str = "OverallGoals";
const ASSISTS: &str = "OverallAssists";
/// The average rating cell, named only `text`.
const RATING: &str = "text";
/// Pitch slots: selection indexes 0 to 10; the bench's "S{n}" is selection index 10 + n.
const PITCH_SLOTS: i64 = 11;

const SCROLL_STEP: f64 = 250.0;
const SCROLLS: u32 = 20;

/// One row of the team sheet, as the table shows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SheetRow {
    /// "pitch", "bench" or "out".
    pub(crate) place: &'static str,
    /// The pitch position ("D (E)") or bench slot ("S3"); none for a player left out.
    pub(crate) slot: Option<String>,
    /// A pitch player's role abbreviations, as the two cells after the position show them.
    pub(crate) roles: Vec<String>,
    pub(crate) shirt: Option<u32>,
    pub(crate) name: String,
    pub(crate) positions: Option<String>,
    /// The status badge ("NIn" not registered, "Les" injured, "I" international duty, ...).
    pub(crate) flag: Option<String>,
    pub(crate) goals: Option<u32>,
    pub(crate) assists: Option<u32>,
    pub(crate) rating: Option<String>,
}

/// Parse one row from its shown, non-empty texts in tree order: `(element name, text)`.
pub(crate) fn parse_row(texts: &[(Option<String>, String)]) -> Option<SheetRow> {
    let named = |want: &str| {
        texts
            .iter()
            .find(|(name, _)| name.as_deref() == Some(want))
            .map(|(_, text)| text.clone())
    };
    let (place, slot) = if let Some(position) = named(STARTING) {
        ("pitch", Some(position))
    } else if let Some(bench) = named(BENCH) {
        ("bench", Some(bench))
    } else if named(LEFT_OUT).is_some() {
        ("out", None)
    } else {
        return None;
    };
    // The unnamed texts before the goals cell: a pitch row's two role abbreviations come first,
    // then (after the shirt) the name, the positions and an optional status badge.
    let goals_at = texts
        .iter()
        .position(|(name, _)| name.as_deref() == Some(GOALS))
        .unwrap_or(texts.len());
    let shirt_at = texts
        .iter()
        .position(|(name, _)| name.as_deref() == Some(SHIRT));
    let role_at = texts
        .iter()
        .position(|(name, _)| matches!(name.as_deref(), Some(STARTING | BENCH | LEFT_OUT)))?;
    let unnamed = |from: usize, to: usize| -> Vec<String> {
        texts[from.min(to)..to]
            .iter()
            .filter(|(name, _)| name.is_none())
            .map(|(_, text)| text.clone())
            .collect()
    };
    let (roles, details) = match shirt_at {
        Some(shirt_at) => (
            unnamed(role_at + 1, shirt_at),
            unnamed(shirt_at + 1, goals_at),
        ),
        None if place == "pitch" => {
            let mut all = unnamed(role_at + 1, goals_at);
            let rest = all.split_off(all.len().min(2));
            (all, rest)
        }
        None => (Vec::new(), unnamed(role_at + 1, goals_at)),
    };
    let mut details = details.into_iter();
    let name = details.next()?;
    let number = |text: Option<String>| text.and_then(|text| text.trim().parse().ok());
    Some(SheetRow {
        place,
        slot,
        roles,
        shirt: number(named(SHIRT)),
        name,
        positions: details.next(),
        flag: details.next(),
        goals: number(named(GOALS)),
        assists: number(named(ASSISTS)),
        rating: named(RATING),
    })
}

/// Each row's selection index: its place among the eleven, or 10 + the bench slot's number.
pub(crate) fn selection_indexes(rows: &[SheetRow]) -> Vec<Option<i64>> {
    let mut pitch = 0;
    rows.iter()
        .map(|row| match row.place {
            "pitch" => {
                let index = pitch;
                pitch += 1;
                (index < PITCH_SLOTS).then_some(index)
            }
            "bench" => row
                .slot
                .as_deref()
                .and_then(|slot| slot.strip_prefix('S'))
                .and_then(|n| n.parse::<i64>().ok())
                .map(|n| PITCH_SLOTS - 1 + n),
            _ => None,
        })
        .collect()
}

/// The rows the table binds at the current offset, read row by row.
fn rows_at(scroll: &str) -> Result<Vec<SheetRow>, ToolError> {
    let content = format!("{scroll}/0");
    let mut rows = Vec::new();
    for row in shown(json!({ "type": "BindingRoot", "under": content }))? {
        // A row is a direct child of the content; deeper binding roots are its badges.
        if crate::game::ui::parent(&row.path) != content {
            continue;
        }
        let texts: Vec<(Option<String>, String)> =
            shown(json!({ "type": "SIText", "under": row.path, "limit": 60 }))?
                .into_iter()
                .filter_map(|text| {
                    let plain = strip_markup(text.text.as_deref()?).trim().to_string();
                    (!plain.is_empty()).then_some((text.name, plain))
                })
                .collect();
        rows.extend(parse_row(&texts));
    }
    Ok(rows)
}

/// The scroll view of the player table. The rows sit deeper than the bridge searches from the
/// root (its walk stops 64 levels down), so the search starts from the named table.
fn table_scroll() -> Result<String, ToolError> {
    for table in shown(json!({ "name": TABLE }))? {
        let Some(role) =
            shown(json!({ "type": "SIText", "name": STARTING, "under": table.path, "limit": 1 }))?
                .into_iter()
                .next()
        else {
            continue;
        };
        if let Some(scroll) = find(json!({ "type": "SIScrollView", "under": table.path }))?
            .into_iter()
            .filter(|scroll| scroll.contains(&role))
            .max_by_key(|scroll| scroll.path.len())
        {
            return Ok(scroll.path);
        }
    }
    Err(not_confirmed(
        TEAM_SELECTION,
        "the team selection table shows no eleven",
    ))
}

/// The `game_team_sheet` tool: the team selection table by name, with each selected player's
/// identity from the bound selection.
pub fn team_sheet(_: &Value) -> ToolResult {
    if !open_panels()?.iter().any(|panel| panel == TEAM_SELECTION) {
        return Err(ToolError::new(
            crate::reply::Code::PreconditionFailed,
            crate::reply::Backend::GameBridge,
            "the team selection screen is not open",
            "Open FullScreenTeamSelection with game_open_panel, then retry.",
        ));
    }
    let scroll = table_scroll()?;
    let max = bridge::ui_set_value(&scroll, json!(0))?["max"]
        .as_f64()
        .unwrap_or(0.0);
    let mut rows: Vec<SheetRow> = Vec::new();
    let mut offset = 0.0;
    for _ in 0..SCROLLS {
        pause();
        for row in rows_at(&scroll)? {
            if !rows.iter().any(|seen| seen == &row) {
                rows.push(row);
            }
        }
        if offset >= max {
            break;
        }
        offset = (offset + SCROLL_STEP).min(max);
        bridge::ui_set_value(&scroll, json!(offset))?;
    }
    bridge::ui_set_value(&scroll, json!(0))?;
    // The table's own order: the eleven, the bench by slot, then the rest.
    rows.sort_by_key(|row| match row.place {
        "pitch" => 0,
        "bench" => 1,
        _ => 2,
    });
    let indexes = selection_indexes(&rows);
    let people = bridge::people(None)?;
    let person_at = |index: i64| {
        people["people"].as_array().and_then(|people| {
            people
                .iter()
                .find(|person| person["selection_index"].as_i64() == Some(index))
        })
    };
    let to_json = |row: &SheetRow, index: Option<i64>| {
        let person = index.and_then(person_at);
        json!({
            "selection_index": index,
            "slot": row.slot,
            "roles": row.roles,
            "shirt": row.shirt,
            "name": row.name,
            "positions": row.positions,
            "flag": row.flag,
            "goals": row.goals,
            "assists": row.assists,
            "rating": row.rating,
            "person": person.and_then(|person| person["person"].as_str()),
            "player_index": person.and_then(|person| person["player_index"].as_i64()),
        })
    };
    let mut pitch = Vec::new();
    let mut bench = Vec::new();
    let mut out = Vec::new();
    for (row, index) in rows.iter().zip(indexes) {
        match row.place {
            "pitch" => pitch.push(to_json(row, index)),
            "bench" => bench.push(to_json(row, index)),
            _ => out.push(to_json(row, index)),
        }
    }
    let complete = pitch.len() as i64 == PITCH_SLOTS;
    Ok(json!({
        "pitch": pitch,
        "bench": bench,
        "left_out": out,
        "complete": complete,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(texts: &[(&str, &str)]) -> Vec<(Option<String>, String)> {
        texts
            .iter()
            .map(|(name, text)| {
                (
                    (!name.is_empty()).then(|| name.to_string()),
                    text.to_string(),
                )
            })
            .collect()
    }

    #[test]
    fn a_pitch_row_reads_its_position_roles_and_badge() {
        let parsed = parse_row(&row(&[
            ("StartingXI", "D (E)"),
            ("", "AlI"),
            ("", "DL"),
            ("fm-tactics-shirt-number", "4"),
            ("", "M. Saracchi"),
            ("", "D/DA (E)"),
            ("", "I"),
            ("OverallGoals", "0"),
            ("OverallAssists", "0"),
            ("text", "6,80"),
        ]))
        .unwrap();
        assert_eq!(parsed.place, "pitch");
        assert_eq!(parsed.slot.as_deref(), Some("D (E)"));
        assert_eq!(parsed.roles, ["AlI", "DL"]);
        assert_eq!(parsed.shirt, Some(4));
        assert_eq!(parsed.name, "M. Saracchi");
        assert_eq!(parsed.positions.as_deref(), Some("D/DA (E)"));
        assert_eq!(parsed.flag.as_deref(), Some("I"));
        assert_eq!(parsed.rating.as_deref(), Some("6,80"));
    }

    #[test]
    fn a_left_out_row_without_a_shirt_still_reads_its_name() {
        let parsed = parse_row(&row(&[
            ("Pick", "Escolha"),
            ("", "S. Vines"),
            ("", "D (EC), DA (E)"),
            ("", "NIn"),
            ("OverallGoals", "0"),
            ("OverallAssists", "0"),
        ]))
        .unwrap();
        assert_eq!(parsed.place, "out");
        assert_eq!(parsed.shirt, None);
        assert_eq!(parsed.name, "S. Vines");
        assert_eq!(parsed.flag.as_deref(), Some("NIn"));
        assert_eq!(parsed.rating, None);
    }

    #[test]
    fn a_row_with_no_role_cell_is_not_a_player() {
        assert_eq!(parse_row(&row(&[("", "Prt")])), None);
    }

    #[test]
    fn pitch_rows_count_up_and_the_bench_follows_its_slot() {
        let make = |place: &'static str, slot: &str| SheetRow {
            place,
            slot: Some(slot.to_string()),
            roles: Vec::new(),
            shirt: None,
            name: slot.to_string(),
            positions: None,
            flag: None,
            goals: None,
            assists: None,
            rating: None,
        };
        let rows = [
            make("pitch", "GR"),
            make("pitch", "D (D)"),
            make("bench", "S1"),
            make("bench", "S9"),
            make("out", "Escolha"),
        ];
        assert_eq!(
            selection_indexes(&rows),
            [Some(0), Some(1), Some(11), Some(19), None]
        );
    }
}
