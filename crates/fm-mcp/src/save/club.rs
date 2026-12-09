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

/// One club a requested name may mean, as the clubs table names it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ClubName {
    pub(crate) uid: u32,
    pub(crate) name: String,
    pub(crate) short_name: String,
    pub(crate) reputation: Option<u32>,
}

/// The club a caller's name means: the club whose full or short name it is (ignoring case), or
/// else the clubs whose name contains it. Among several, the managed club wins, then the best
/// known one, so "Arsenal" is Arsenal FC rather than Arsenal Tula.
pub(crate) fn pick_club<'a>(
    clubs: &'a [ClubName],
    wanted: &str,
    managed: Option<u32>,
) -> Option<&'a ClubName> {
    let wanted = wanted.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let best = |candidates: Vec<&'a ClubName>| {
        candidates
            .iter()
            .find(|club| Some(club.uid) == managed)
            .copied()
            .or_else(|| {
                candidates
                    .iter()
                    .max_by_key(|club| (club.reputation.unwrap_or(0), std::cmp::Reverse(club.uid)))
                    .copied()
            })
    };
    let exact: Vec<&ClubName> = clubs
        .iter()
        .filter(|club| {
            club.name.to_lowercase() == wanted || club.short_name.to_lowercase() == wanted
        })
        .collect();
    if !exact.is_empty() {
        return best(exact);
    }
    let partial: Vec<&ClubName> = clubs
        .iter()
        .filter(|club| {
            club.name.to_lowercase().contains(&wanted)
                || club.short_name.to_lowercase().contains(&wanted)
        })
        .collect();
    best(partial)
}

/// Every club in the save with its names, or `None` when the clubs table does not decode.
fn club_names(save: &SaveFile) -> Option<Vec<ClubName>> {
    let table = fm_core::clubs::read_table(save.container(), save.info()).ok()?;
    Some(
        table
            .read
            .index
            .clubs
            .iter()
            .map(|club| ClubName {
                uid: club.uid,
                name: club.name.clone(),
                short_name: club.short_name.clone(),
                reputation: club.reputation,
            })
            .collect(),
    )
}

fn managed_club(save: &SaveFile) -> Result<Option<(String, u32)>, ToolError> {
    let managed =
        fm_core::managed_clubs::read(save.container(), save.info()).map_err(save_failed)?;
    Ok(managed
        .clubs
        .first()
        .map(|club| (club.club_name.clone(), club.club_uid)))
}

/// The club to answer about: the one asked for, or the managed club in the save summary.
///
/// A uid is named from the clubs table, and refused when that table decodes without it (taken as
/// given when it does not decode). A name resolves through
/// the clubs table by [`pick_club`]; a name that matches no club is an `invalid_argument`, so a
/// caller never gets an answer about every club when it asked about one.
pub(crate) fn club(
    save: &SaveFile,
    requested: Option<&str>,
) -> Result<(String, Option<u32>), ToolError> {
    if let Some(name) = requested.map(str::trim).filter(|name| !name.is_empty()) {
        let clubs = club_names(save);
        if let Ok(uid) = name.parse::<u32>() {
            let named = clubs
                .as_deref()
                .and_then(|clubs| clubs.iter().find(|club| club.uid == uid))
                .map(|club| club.name.clone());
            return match (clubs.as_deref(), named) {
                (_, Some(named)) => Ok((named, Some(uid))),
                // The clubs table decoded and has no such uid: refuse it rather than answer about
                // nobody (or, in save_competition_rankings, about every club).
                (Some(_), None) => Err(ToolError::new(
                    Code::NotFound,
                    Backend::SaveReader,
                    format!("no club in this save has uid {uid}"),
                    "Pass a club uid from save_squad_list or save_search_players, or the club's \
                     name; omit club for the managed club.",
                )
                .with_details(json!({ "club_uid": uid }))),
                (None, None) => Ok((format!("club {uid}"), Some(uid))),
            };
        }
        let Some(clubs) = clubs else {
            // No clubs table to resolve against: match rows by name, as before.
            return Ok((name.to_string(), None));
        };
        let managed = managed_club(save).ok().flatten().map(|(_, uid)| uid);
        return match pick_club(&clubs, name, managed) {
            Some(club) => Ok((club.name.clone(), Some(club.uid))),
            None => Err(ToolError::invalid(
                format!("no club in this save is named {name:?}"),
                "Pass the club's full or short name as the game shows it (\"Arsenal\", \
                 \"Arsenal FC\"), or its uid from save_squad_list; omit club for the managed club.",
            )
            .with_details(json!({ "club": name }))),
        };
    }
    managed_club(save)?
        .map(|(name, uid)| (name, Some(uid)))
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

/// Whether a row is the club's: by uid when the caller and the row both carry one, otherwise by
/// name (equal, or contained in the row's name).
pub(crate) fn belongs_to(
    row: &Value,
    name_key: &str,
    uid_key: &str,
    name: &str,
    uid: Option<u32>,
) -> bool {
    // A uid on both sides decides alone: "Chelsea" is a substring of "Chelsea Women" and
    // "Berekum Chelsea", and the name match below would take their rows for Chelsea's.
    if let Some(uid) = uid
        && let Some(row_uid) = row.get(uid_key).and_then(Value::as_u64)
    {
        return row_uid == u64::from(uid);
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

/// Whether a fixture's `side` ("home" or "away") is the club's team in `team_slot`: the club by
/// uid (by exact name when it has none), and the slot, so an intra-club friendly or a reserve
/// team's match is told apart from the first team's. A side whose slot did not decode is slot 0.
fn side_is_ours(
    row: &Value,
    side: &str,
    club_name: &str,
    club_uid: Option<u32>,
    team_slot: u64,
) -> bool {
    let ours = match club_uid {
        Some(uid) => {
            row.get(format!("{side}_club_uid")).and_then(Value::as_u64) == Some(u64::from(uid))
        }
        None => row
            .get(format!("{side}_club_name"))
            .and_then(Value::as_str)
            .is_some_and(|name| name.eq_ignore_ascii_case(club_name)),
    };
    let slot = row
        .get(format!("{side}_team_slot"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    ours && slot == team_slot
}

/// The unplayed fixtures of one of the club's teams from `today` on, soonest first.
///
/// A club's reserve and youth teams play under the same club uid, so a fixture counts only when
/// the club's side of it is the team in `team_slot` (0 is the first team). On the Arsenal save
/// of 2026-09-01 the U21 (slot 1) and U18 (slot 2) played before the first team's next match.
/// A row whose slot did not decode counts as the first team's.
pub(crate) fn upcoming_fixtures<'a>(
    fixtures: &'a [Value],
    club_name: &str,
    club_uid: Option<u32>,
    team_slot: u64,
    today: Option<&str>,
) -> Vec<&'a Value> {
    let side_is_ours =
        |row: &Value, side: &str| side_is_ours(row, side, club_name, club_uid, team_slot);
    let mut upcoming: Vec<&Value> = fixtures
        .iter()
        .filter(|row| row.get("played").and_then(Value::as_bool) == Some(false))
        .filter(|row| side_is_ours(row, "home") || side_is_ours(row, "away"))
        .filter(
            |row| match (today, row.get("date").and_then(Value::as_str)) {
                (Some(today), Some(date)) => date >= today,
                _ => true,
            },
        )
        .collect();
    upcoming.sort_by_key(|row| {
        (
            row.get("date").and_then(Value::as_str).unwrap_or(""),
            row.get("kick_off_time")
                .and_then(Value::as_str)
                .unwrap_or(""),
        )
    });
    upcoming
}

/// One fixture as `save_next_match` reports it, seen from the club's team in `team_slot`.
fn describe_fixture(row: &Value, club_name: &str, club_uid: Option<u32>, team_slot: u64) -> Value {
    let ours = |side: &str| side_is_ours(row, side, club_name, club_uid, team_slot);
    let home = row
        .get("home_club_name")
        .and_then(Value::as_str)
        .unwrap_or("?");
    let away = row
        .get("away_club_name")
        .and_then(Value::as_str)
        .unwrap_or("?");
    let venue = if ours("home") {
        "home"
    } else if ours("away") {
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
}

/// The club's next match, and the one after it, with the competition named where the save knows it.
pub fn next_match_json(
    path: &Path,
    requested: Option<&str>,
    team_slot: u64,
) -> Result<Value, ToolError> {
    let save = open(path)?;
    let (club_name, club_uid) = club(&save, requested)?;
    let game_date = save.info().game_date.map(|date| date.to_string());

    let fixtures = rows(&save, "fixtures")?;
    let upcoming = upcoming_fixtures(
        &fixtures,
        &club_name,
        club_uid,
        team_slot,
        game_date.as_deref(),
    );

    let describe = |row: &Value| describe_fixture(row, &club_name, club_uid, team_slot);

    Ok(json!({
        "save": path.display().to_string(),
        "club": club_name,
        "club_uid": club_uid,
        "game_date": game_date,
        "team_slot": team_slot,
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

    fn arsenals() -> Vec<ClubName> {
        let club = |uid, name: &str, short: &str, reputation| ClubName {
            uid,
            name: name.to_string(),
            short_name: short.to_string(),
            reputation: Some(reputation),
        };
        // As the Arsenal save of 2026-09-01 names them.
        vec![
            club(130501, "Arsenal Tula", "Arsenal Tula", 4700),
            club(602, "Arsenal FC", "Arsenal", 8950),
            club(2000104098, "Arsenal", "Arsenal", 8850),
            club(
                102475,
                "Arsenal Fútbol Club de Sarandí",
                "Arsenal (Sarandí)",
                5400,
            ),
            club(667, "Chelsea", "Chelsea", 8700),
        ]
    }

    #[test]
    fn a_club_name_resolves_by_full_short_or_partial_name() {
        let clubs = arsenals();
        let uid = |wanted: &str, managed| pick_club(&clubs, wanted, managed).map(|club| club.uid);
        assert_eq!(uid("Arsenal FC", None), Some(602));
        assert_eq!(uid("arsenal fc", None), Some(602));
        // Two clubs are called "Arsenal": the managed one wins, else the better known one.
        assert_eq!(uid("Arsenal", Some(602)), Some(602));
        assert_eq!(uid("Arsenal", None), Some(602));
        assert_eq!(uid("Arsenal", Some(2000104098)), Some(2000104098));
        assert_eq!(uid("Sarandí", None), Some(102475));
        assert_eq!(uid("Tula", None), Some(130501));
        assert_eq!(uid("  chelsea ", None), Some(667));
        assert_eq!(uid("Real Madrid", None), None);
        assert_eq!(uid("", None), None);
    }

    fn fixture(date: &str, time: &str, home: (u64, u64), away: (u64, u64), played: bool) -> Value {
        json!({
            "date": date,
            "kick_off_time": time,
            "played": played,
            "home_club_uid": home.0,
            "home_team_slot": home.1,
            "home_club_name": format!("club {}", home.0),
            "away_club_uid": away.0,
            "away_team_slot": away.1,
            "away_club_name": format!("club {}", away.0),
        })
    }

    #[test]
    fn the_next_match_is_the_first_teams_not_its_youth_teams() {
        // Arsenal's calendar on 2026-09-01: U21 (slot 1) and U18 (slot 2) play first.
        let fixtures = vec![
            fixture("2026-09-04", "19:00:00", (602, 1), (91, 1), false),
            fixture("2026-09-05", "11:00:00", (602, 2), (92, 2), false),
            fixture("2026-09-05", "12:30:00", (602, 0), (667, 0), false),
            fixture("2026-09-08", "20:00:00", (93, 0), (602, 0), false),
            fixture("2026-08-30", "15:00:00", (602, 0), (94, 0), true),
        ];
        let first = upcoming_fixtures(&fixtures, "Arsenal FC", Some(602), 0, Some("2026-09-01"));
        let dates: Vec<&str> = first
            .iter()
            .map(|row| row["date"].as_str().unwrap())
            .collect();
        assert_eq!(dates, ["2026-09-05", "2026-09-08"]);
        assert_eq!(first[0]["away_club_uid"], 667);

        let u21 = upcoming_fixtures(&fixtures, "Arsenal FC", Some(602), 1, Some("2026-09-01"));
        assert_eq!(u21.len(), 1);
        assert_eq!(u21[0]["date"], "2026-09-04");
    }

    #[test]
    fn the_venue_is_the_asked_teams_side() {
        // An intra-club friendly: the first team at home to the U21, both under uid 602.
        let friendly = fixture("2026-09-10", "15:00:00", (602, 0), (602, 1), false);
        let first = describe_fixture(&friendly, "Arsenal FC", Some(602), 0);
        assert_eq!(first["venue"], "home");
        let u21 = describe_fixture(&friendly, "Arsenal FC", Some(602), 1);
        assert_eq!(u21["venue"], "away", "the U21 is the away side");
        assert_eq!(u21["opponent"], "club 602");

        // No uid (the clubs table did not decode) and a row without uids: the name decides, and
        // a missing uid on both sides is not a match.
        let mut row = fixture("2026-09-12", "15:00:00", (93, 0), (602, 0), false);
        let object = row.as_object_mut().unwrap();
        object.remove("home_club_uid");
        object.remove("away_club_uid");
        object.insert("away_club_name".into(), json!("Arsenal FC"));
        let away = describe_fixture(&row, "Arsenal FC", None, 0);
        assert_eq!(away["venue"], "away");
        assert_eq!(away["opponent"], "club 93");
    }

    #[test]
    fn a_uid_decides_a_row_whose_name_contains_another_clubs() {
        let row = |uid: u64, name: &str| json!({ "club_uid": uid, "club_name": name });
        // Chelsea (667) is in "Chelsea Women" and "Berekum Chelsea".
        assert!(belongs_to(
            &row(667, "Chelsea"),
            "club_name",
            "club_uid",
            "Chelsea",
            Some(667)
        ));
        for (uid, name) in [(1001, "Chelsea Women"), (1002, "Berekum Chelsea")] {
            assert!(
                !belongs_to(
                    &row(uid, name),
                    "club_name",
                    "club_uid",
                    "Chelsea",
                    Some(667)
                ),
                "{name}'s row is not Chelsea's"
            );
        }
        // Arsenal women (2000104098) is named plain "Arsenal".
        for (uid, name) in [
            (602, "Arsenal FC"),
            (130501, "Arsenal Tula"),
            (102475, "Arsenal Fútbol Club de Sarandí"),
        ] {
            assert!(!belongs_to(
                &row(uid, name),
                "club_name",
                "club_uid",
                "Arsenal",
                Some(2000104098)
            ));
        }
        // A row with no uid still matches by name.
        let unnamed = json!({ "club_name": "Arsenal FC" });
        assert!(belongs_to(
            &unnamed,
            "club_name",
            "club_uid",
            "Arsenal",
            Some(602)
        ));
        assert!(belongs_to(
            &row(602, "Arsenal FC"),
            "club_name",
            "club_uid",
            "Arsenal",
            None
        ));
    }
}
