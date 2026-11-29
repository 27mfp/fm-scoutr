//! What the club is about to play and how it is set up.
//!
//! Both answers come from the save: `fixtures` carries every match with its competition id and
//! clubs, `tactics` carries the stored tactic per team slot. The save does not say which tactic is
//! selected, so the tool reports the copies it found and leaves the choice explicit.

use std::path::Path;

use fm_core::container::Container;
use fm_core::info::SaveInfo;
use serde_json::{Value, json};

use crate::squad;

fn open(path: &Path) -> Result<(Container, SaveInfo), String> {
    let container = Container::open(path).map_err(|error| error.to_string())?;
    let info = SaveInfo::read(&container).map_err(|error| error.to_string())?;
    Ok((container, info))
}

/// Rows of one table as JSON values, or an empty list when the table is empty.
fn rows(container: &Container, info: &SaveInfo, name: &str) -> Result<Vec<Value>, String> {
    let read = fm_core::tables::read_with(container, info, name, None)
        .map_err(|error| error.to_string())?;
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
fn club(
    container: &Container,
    info: &SaveInfo,
    requested: Option<&str>,
) -> Result<(String, Option<u32>), String> {
    if let Some(name) = requested.map(str::trim).filter(|name| !name.is_empty()) {
        if let Ok(uid) = name.parse::<u32>() {
            return Ok((format!("club {uid}"), Some(uid)));
        }
        return Ok((name.to_string(), None));
    }
    let managed =
        fm_core::managed_clubs::read(container, info).map_err(|error| error.to_string())?;
    managed
        .clubs
        .first()
        .map(|club| (club.club_name.clone(), Some(club.club_uid)))
        .ok_or_else(|| "the save names no managed club; pass club with a name or uid".to_string())
}

/// The stored tactics for one club, as the save holds them.
pub fn tactics_json(path: &Path, requested: Option<&str>) -> Result<Value, String> {
    let (container, info) = open(path)?;
    let (club_name, club_uid) = club(&container, &info, requested)?;
    let all = rows(&container, &info, "tactics")?;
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

fn belongs_to(row: &Value, name_key: &str, uid_key: &str, name: &str, uid: Option<u32>) -> bool {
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
pub fn next_match_json(path: &Path, requested: Option<&str>) -> Result<Value, String> {
    let (container, info) = open(path)?;
    let (club_name, club_uid) = club(&container, &info, requested)?;
    let game_date = info.game_date.map(|date| date.to_string());

    let fixtures = rows(&container, &info, "fixtures")?;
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
        "next_match": upcoming.first().map(|row| describe(row)),
        "following": upcoming.get(1).map(|row| describe(row)),
        "upcoming_count": upcoming.len(),
        "note": "competition names are resolved by the game from its data files and are not in \
                 the save; use competition_id and stage_id to identify a competition",
    }))
}

/// One inbox message: the clean row from `inbox_list` joined with every property the game
/// exposes for that index, so the caller sees the offered actions and attachments as raw data.
pub fn inbox_message(index: i64) -> Result<Value, String> {
    let list = crate::bridge::inbox_list(true, true)?;
    let row = list
        .get("messages")
        .and_then(Value::as_array)
        .and_then(|messages| {
            messages
                .iter()
                .find(|message| message.get("index").and_then(Value::as_i64) == Some(index))
                .cloned()
        })
        .ok_or_else(|| format!("no message at index {index}; ask for game_inbox first"))?;

    let fields = crate::bridge::inbox_fields_at(index)?;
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

/// The path the tools read: the one asked for, or the newest save on this machine.
pub fn path_for(requested: Option<&str>) -> Result<std::path::PathBuf, String> {
    squad::pick_save(requested)
}
