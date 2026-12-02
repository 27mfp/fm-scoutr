//! What the club is about to play and how it is set up.
//!
//! Both answers come from the save: `fixtures` carries every match with its competition id and
//! clubs, `tactics` carries the stored tactic per team slot. The save does not say which tactic is
//! selected, so the tool reports the copies it found and leaves the choice explicit.

use std::path::Path;

use fm_core::SaveFile;
use serde_json::{Value, json};

use crate::reply::{Backend, Code, ToolError};
use crate::save::saves::save_failed;

pub(crate) fn open(path: &Path) -> Result<SaveFile, ToolError> {
    SaveFile::open(path).map_err(save_failed)
}

/// Rows of one table as JSON values, or an empty list when the table is empty.
fn rows(save: &SaveFile, name: &str) -> Result<Vec<Value>, ToolError> {
    let read = save.table(name).map_err(save_failed)?;
    Ok(read
        .map(|table| {
            table
                .rows
                .iter()
                .filter_map(|row| serde_json::from_str(row).ok())
                .collect()
        })
        .unwrap_or_default())
}

/// The club to answer about: the one asked for, or the managed club in the save summary.
pub(crate) fn club(
    save: &SaveFile,
    requested: Option<&str>,
) -> Result<(String, Option<u32>), ToolError> {
    if let Some(name) = requested.map(str::trim).filter(|name| !name.is_empty()) {
        if let Ok(uid) = name.parse::<u32>() {
            return Ok((format!("club {uid}"), Some(uid)));
        }
        return Ok((name.to_string(), None));
    }
    let managed =
        fm_core::managed_clubs::read(save.container(), save.info()).map_err(save_failed)?;
    managed
        .clubs
        .first()
        .map(|club| (club.club_name.clone(), Some(club.club_uid)))
        .ok_or_else(|| {
            ToolError::new(
                Code::NotFound,
                Backend::SaveReader,
                "the save names no managed club",
                "Pass club with a name or uid.",
            )
        })
}

/// The stored tactics for one club, as the save holds them.
pub fn tactics_json(path: &Path, requested: Option<&str>) -> Result<Value, ToolError> {
    let save = open(path)?;
    let info = save.info();
    let (club_name, club_uid) = club(&save, requested)?;
    let all = rows(&save, "tactics")?;
    let mine: Vec<&Value> = all
        .iter()
        .filter(|row| belongs_to(row, "club_name", "club_uid", &club_name, club_uid))
        .collect();

    let tactics: Vec<Value> = mine
        .iter()
        .map(|row| {
            let slots: Vec<Value> = row
                .get("slots")
                .and_then(Value::as_array)
                .map(|slots| {
                    slots
                        .iter()
                        .map(|slot| {
                            json!({
                                "number": slot.get("number"),
                                "in_possession": slot.get("in_possession_positions"),
                                "out_of_possession": slot.get("out_of_possession_positions"),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "name": row.get("name"),
                "style": row.get("style_name"),
                "mentality": row.get("mentality"),
                "team_slot": row.get("team_slot"),
                "index": row.get("index"),
                "slots": slots,
            })
        })
        .collect();

    let note = if tactics.is_empty() {
        Some(
            "this save stores no tactic rows this reader can decode; the Inter Miami save does \
              exactly this, so treat tactics as unknown rather than empty",
        )
    } else {
        None
    };
    Ok(json!({
        "save": path.display().to_string(),
        "club": club_name,
        "club_uid": club_uid,
        "game_date": info.game_date.map(|date| date.to_string()),
        "count": tactics.len(),
        "tactics": tactics,
        "note": note,
    }))
}

pub(crate) fn belongs_to(
    row: &Value,
    name_key: &str,
    uid_key: &str,
    name: &str,
    uid: Option<u32>,
) -> bool {
    if let Some(uid) = uid
        && row.get(uid_key).and_then(Value::as_u64) == Some(u64::from(uid))
    {
        return true;
    }
    row.get(name_key)
        .and_then(Value::as_str)
        .is_some_and(|value| {
            value.eq_ignore_ascii_case(name)
                || value
                    .to_ascii_lowercase()
                    .contains(&name.to_ascii_lowercase())
        })
}

/// The club's next match, and the one after it, with the competition named where the save knows it.
pub fn next_match_json(path: &Path, requested: Option<&str>) -> Result<Value, ToolError> {
    let save = open(path)?;
    let (club_name, club_uid) = club(&save, requested)?;
    let game_date = save.info().game_date.map(|date| date.to_string());

    let fixtures = rows(&save, "fixtures")?;
    let mut upcoming: Vec<&Value> = fixtures
        .iter()
        .filter(|row| row.get("played").and_then(Value::as_bool) == Some(false))
        .filter(|row| {
            let home = row.get("home_club_uid").and_then(Value::as_u64);
            let away = row.get("away_club_uid").and_then(Value::as_u64);
            match club_uid {
                Some(uid) => home == Some(u64::from(uid)) || away == Some(u64::from(uid)),
                None => {
                    let home = row
                        .get("home_club_name")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let away = row
                        .get("away_club_name")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    home.eq_ignore_ascii_case(&club_name) || away.eq_ignore_ascii_case(&club_name)
                }
            }
        })
        .filter(|row| {
            match (
                game_date.as_deref(),
                row.get("date").and_then(Value::as_str),
            ) {
                (Some(today), Some(date)) => date >= today,
                _ => true,
            }
        })
        .collect();
    upcoming.sort_by_key(|row| row.get("date").and_then(Value::as_str).unwrap_or(""));

    let describe = |row: &Value| {
        let home = row
            .get("home_club_name")
            .and_then(Value::as_str)
            .unwrap_or("?");
        let away = row
            .get("away_club_name")
            .and_then(Value::as_str)
            .unwrap_or("?");
        let uid = club_uid.map(u64::from);
        let venue = if row.get("home_club_uid").and_then(Value::as_u64) == uid {
            "home"
        } else if row.get("away_club_uid").and_then(Value::as_u64) == uid {
            "away"
        } else {
            "unknown"
        };
        // Competition names are not in the save: the game resolves them from its own data files,
        // so the id is what a caller can rely on here.
        json!({
            "date": row.get("date"),
            "kick_off": row.get("kick_off_time"),
            "competition_id": row.get("competition_id"),
            "stage_id": row.get("stage_id"),
            "round": row.get("round"),
            "home": home,
            "away": away,
            "opponent": if venue == "home" { away } else { home },
            "venue": venue,
            "stadium": row.get("stadium_name"),
        })
    };

    Ok(json!({
        "save": path.display().to_string(),
        "club": club_name,
        "club_uid": club_uid,
        "game_date": game_date,
        "save_next_match": upcoming.first().map(|row| describe(row)),
        "following": upcoming.get(1).map(|row| describe(row)),
        "upcoming_count": upcoming.len(),
        "note": "competition names are resolved by the game from its data files and are not in \
                 the save; use competition_id and stage_id to identify a competition",
    }))
}

/// A club's finances, projected from the save's monthly series per section.
///
/// The save holds one row per club per month with aggregate columns only — no sub-category
/// breakdown (gate receipts, sponsorship, …) — so each section reports the columns it honestly
/// maps to and the note says what is not here. The season is the save's own football year
/// (July to June), and an omitted season means the season the save's in-game date is in.
pub fn finances_json(
    path: &Path,
    requested: Option<&str>,
    section: &str,
    season: Option<&str>,
) -> Result<Value, ToolError> {
    let save = open(path)?;
    let (club_name, club_uid) = club(&save, requested)?;
    let game_date = save.info().game_date;
    let months = rows(&save, "finances")?;
    let mine: Vec<&Value> = months
        .iter()
        .filter(|row| belongs_to(row, "club_name", "club_uid", &club_name, club_uid))
        .collect();
    if mine.is_empty() {
        return Err(ToolError::new(
            Code::NotFound,
            Backend::SaveReader,
            format!(
                "the save's finance series holds no months for {club_name}{}; the table decodes but \
                 this club has no rows in it",
                club_uid
                    .map(|uid| format!(" (uid {uid})"))
                    .unwrap_or_default(),
            ),
            "Omit club for the managed club, or pass the uid save_squad_list reports.",
        ));
    }

    let season = season
        .map(str::trim)
        .filter(|season| !season.is_empty())
        .map(parse_season)
        .transpose()?
        .or_else(|| current_season(game_date));
    let within_season = |month: &Value| {
        let text = month.get("month").and_then(Value::as_str).unwrap_or("");
        season
            .as_ref()
            .is_none_or(|range| range.contains_text(text))
    };

    let (columns, pick): (&[&str], fn(&Value) -> Vec<Value>) = match section {
        "summary" => (
            &[
                "month",
                "balance",
                "transfer_budget_remaining",
                "wage_budget_weekly",
                "wage_payroll_weekly",
                "net",
            ],
            |row| {
                vec![
                    row.get("month").cloned().unwrap_or(Value::Null),
                    row.get("balance").cloned().unwrap_or(Value::Null),
                    row.get("transfer_budget_remaining")
                        .cloned()
                        .unwrap_or(Value::Null),
                    row.get("wage_budget_weekly")
                        .cloned()
                        .unwrap_or(Value::Null),
                    row.get("wage_payroll_weekly")
                        .cloned()
                        .unwrap_or(Value::Null),
                    row.get("net").cloned().unwrap_or(Value::Null),
                ]
            },
        ),
        "income" => (
            &[
                "month",
                "total_income",
                "income_excluding_transfers",
                "net_transfers",
            ],
            |row| {
                vec![
                    row.get("month").cloned().unwrap_or(Value::Null),
                    row.get("total_income").cloned().unwrap_or(Value::Null),
                    row.get("income_excluding_transfers")
                        .cloned()
                        .unwrap_or(Value::Null),
                    row.get("net_transfers").cloned().unwrap_or(Value::Null),
                ]
            },
        ),
        "expenses" => (
            &[
                "month",
                "total_expenditure",
                "expenditure_excluding_transfers",
            ],
            |row| {
                vec![
                    row.get("month").cloned().unwrap_or(Value::Null),
                    row.get("total_expenditure").cloned().unwrap_or(Value::Null),
                    row.get("expenditure_excluding_transfers")
                        .cloned()
                        .unwrap_or(Value::Null),
                ]
            },
        ),
        "wages" => (
            &[
                "month",
                "wage_budget_weekly",
                "wage_payroll_weekly",
                "wage_bill",
            ],
            |row| {
                vec![
                    row.get("month").cloned().unwrap_or(Value::Null),
                    row.get("wage_budget_weekly")
                        .cloned()
                        .unwrap_or(Value::Null),
                    row.get("wage_payroll_weekly")
                        .cloned()
                        .unwrap_or(Value::Null),
                    row.get("wage_bill").cloned().unwrap_or(Value::Null),
                ]
            },
        ),
        "transfers" => (
            &[
                "month",
                "transfer_budget_allocated",
                "transfer_budget_remaining",
                "net_transfers",
            ],
            |row| {
                vec![
                    row.get("month").cloned().unwrap_or(Value::Null),
                    row.get("transfer_budget_allocated")
                        .cloned()
                        .unwrap_or(Value::Null),
                    row.get("transfer_budget_remaining")
                        .cloned()
                        .unwrap_or(Value::Null),
                    row.get("net_transfers").cloned().unwrap_or(Value::Null),
                ]
            },
        ),
        other => {
            return Err(ToolError::invalid(
                format!("unknown finances section {other:?}"),
                "Pass section as summary, income, expenses, wages or transfers.",
            ));
        }
    };

    let mut kept: Vec<Value> = mine
        .iter()
        .filter(|row| within_season(row))
        .map(|row| {
            let values = pick(row);
            let mut out = serde_json::Map::new();
            for (name, value) in columns.iter().zip(values) {
                out.insert((*name).to_string(), value);
            }
            Value::Object(out)
        })
        .collect();
    kept.sort_by_key(|row| {
        row.get("month")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    });

    // The whole series' range, whatever the season filter kept: a zero-month answer for the
    // current season usually means the save sits mid-month before the first row of that season
    // is booked, and this lets the caller pick the previous season without a second read.
    let series_months: Vec<&str> = mine
        .iter()
        .filter_map(|row| row.get("month").and_then(Value::as_str))
        .collect();
    let series_first = series_months.iter().min();
    let series_last = series_months.iter().max();

    Ok(json!({
        "save": path.display().to_string(),
        "club": club_name,
        "club_uid": club_uid,
        "game_date": game_date.map(|date| date.to_string()),
        "section": section,
        "season": season.as_ref().map(Season::label),
        "series_first_month": series_first,
        "series_last_month": series_last,
        "columns": columns,
        "count": kept.len(),
        "months": kept,
        "note": "the save stores monthly aggregates only: no gate-receipts, sponsorship or \
                 prize-money breakdown lives in it, so each section is the columns the save \
                 actually holds",
    }))
}

/// A football year: July of the first year to June of the second.
struct Season {
    start_year: i32,
}

impl Season {
    /// Months this season covers, as the table writes them (`YYYY-MM-01`).
    fn contains_text(&self, month: &str) -> bool {
        let Some(year) = month.get(0..4).and_then(|year| year.parse::<i32>().ok()) else {
            return false;
        };
        let Some(month_number) = month.get(5..7).and_then(|month| month.parse::<i32>().ok()) else {
            return false;
        };
        if month_number >= 7 {
            year == self.start_year
        } else {
            year == self.start_year + 1
        }
    }

    /// The `YYYY/YY` label the schema promises.
    fn label(&self) -> String {
        format!("{}/{}", self.start_year, (self.start_year + 1) % 100)
    }
}

fn season_invalid(message: String) -> ToolError {
    ToolError::invalid(
        message,
        "Pass season as YYYY/YY, e.g. 2026/27, or omit it for the current season.",
    )
}

/// `2026/27` — July 2026 to June 2027.
fn parse_season(season: &str) -> Result<Season, ToolError> {
    let (first, second) = season
        .split_once('/')
        .ok_or_else(|| season_invalid(format!("season {season:?} is not YYYY/YY")))?;
    let start_year: i32 = first
        .trim()
        .parse()
        .map_err(|error| season_invalid(format!("season {season:?} is not YYYY/YY: {error}")))?;
    let tail = second.trim();
    let expected = format!("{:02}", (start_year + 1) % 100);
    if tail.len() != 2 || tail != expected {
        return Err(season_invalid(format!(
            "season {season:?} is not a July-to-June year: the second half should be {expected:?}"
        )));
    }
    Ok(Season { start_year })
}

/// The season the save's in-game date sits in; `None` when the date is unreadable.
fn current_season(game_date: Option<fm_core::Date>) -> Option<Season> {
    let date = game_date?;
    let start_year = if date.month >= 7 {
        i32::from(date.year)
    } else {
        i32::from(date.year) - 1
    };
    Some(Season { start_year })
}

/// One inbox message: the clean row from `inbox_list` joined with every property the game
/// exposes for that index, so the caller sees the offered actions and attachments as raw data.
pub fn inbox_message(index: i64) -> Result<Value, ToolError> {
    let list = crate::game::bridge::inbox_list(true, true)?;
    let row = list
        .get("messages")
        .and_then(Value::as_array)
        .and_then(|messages| {
            messages
                .iter()
                .find(|message| message.get("index").and_then(Value::as_i64) == Some(index))
                .cloned()
        })
        .ok_or_else(|| {
            ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!("no message at index {index}"),
                "Call game_inbox_list and pass one of its rows' index.",
            )
        })?;

    let fields = crate::game::bridge::inbox_fields_at(index)?;
    let mut properties: std::collections::BTreeMap<String, Value> =
        std::collections::BTreeMap::new();
    if let Some(list) = fields.get("properties").and_then(Value::as_array) {
        for property in list {
            if let (Some(name), Some(value)) = (
                property.get("name").and_then(Value::as_str),
                property.get("value"),
            ) {
                properties.insert(name.to_string(), value.clone());
            }
        }
    }
    let lookup = |name: &str| properties.get(name).cloned().unwrap_or(Value::Null);

    let attachments = lookup("AttachmentsNewsItem");
    let has_attachments = attachments.as_str().is_some_and(|text| !text.is_empty());
    let actions = lookup("NewsActionData");
    let has_actions = actions.as_str().is_some_and(|text| !text.is_empty());
    let mut kinds = Vec::new();
    if has_attachments {
        kinds.push("attachment");
    }
    if has_actions {
        kinds.push("actions");
    }

    Ok(json!({
        "index": index,
        "id": row.get("id"),
        "title": row.get("title"),
        "body": row.get("body"),
        "sender": row.get("sender"),
        "time": row.get("time"),
        "age": row.get("age"),
        "deadline": row.get("deadline"),
        "read": row.get("read"),
        "important": row.get("important"),
        "priority": row.get("priority"),
        "can_respond": row.get("can_respond"),
        "responded": row.get("responded"),
        "action": row.get("action"),
        "has_suggestions": has_attachments || has_actions,
        "suggestion_kinds": kinds,
        "attachment_reference": attachments,
        "actions_raw": actions,
        "properties_count": properties.len(),
        "properties": properties,
        "limits": "body is the game's resolved first paragraph; the offered actions are exposed as the raw NewsActionData record because decoding them needs the dispatch chain that is not ported yet",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_season_spans_july_to_june() {
        let season = parse_season("2026/27").expect("a well-formed season");
        assert!(season.contains_text("2026-07-01"), "July opens the season");
        assert!(season.contains_text("2027-06-01"), "June closes it");
        assert!(
            !season.contains_text("2026-06-01"),
            "June before it belongs to the previous season"
        );
        assert!(
            !season.contains_text("2027-07-01"),
            "July after it opens the next season"
        );
        assert_eq!(season.label(), "2026/27");
    }

    #[test]
    fn a_season_refuses_numbers_that_do_not_continue() {
        assert!(
            parse_season("2026/28").is_err(),
            "the second year must follow the first"
        );
        assert!(parse_season("2026-27").is_err(), "the separator is a slash");
        assert!(parse_season("2026").is_err(), "both years are required");
    }

    #[test]
    fn the_current_season_starts_in_july() {
        let july = current_season(Some(fm_core::Date {
            year: 2028,
            month: 7,
            day: 25,
        }));
        assert_eq!(july.expect("a date").label(), "2028/29");
        let june = current_season(Some(fm_core::Date {
            year: 2028,
            month: 6,
            day: 1,
        }));
        assert_eq!(june.expect("a date").label(), "2027/28");
    }
}
