//! Reading one squad out of a save, and what the squad is missing.
//!
//! The heavy lifting is `fm-core`: it opens the container and decodes the player records. This
//! module picks the save, resolves the club, and turns each record into the shape an agent reads:
//! ability, natural positions, contract state. `analyze` then counts the squad by line and reports
//! the lines that are thin or weak, which is the question a manager asks before the transfer window.

use std::path::{Path, PathBuf};

use fm_core::container::Container;
use fm_core::info::SaveInfo;
use serde_json::{Value, json};

use crate::reply::{Backend, Code, ToolError};
use crate::save::saves::save_failed;

use crate::save::saves;

/// Where a player's natural positions put him.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Goalkeeper,
    Defence,
    Midfield,
    Attack,
    Unknown,
}

impl Line {
    pub fn name(self) -> &'static str {
        match self {
            Line::Goalkeeper => "GK",
            Line::Defence => "DEF",
            Line::Midfield => "MID",
            Line::Attack => "ATT",
            Line::Unknown => "UNK",
        }
    }

    fn of(position: &str) -> Line {
        match position.to_ascii_uppercase().as_str() {
            "GK" => Line::Goalkeeper,
            "SW" | "DL" | "DC" | "DR" | "WBL" | "WBR" | "D" | "WB" => Line::Defence,
            "DM" | "ML" | "MC" | "MR" | "M" => Line::Midfield,
            "AML" | "AMC" | "AMR" | "AM" | "ST" | "STC" | "STCR" | "STCL" | "F" => Line::Attack,
            _ => Line::Unknown,
        }
    }
}

/// One player, reduced to what a decision needs.
#[derive(Debug, Clone)]
pub struct Member {
    pub uid: u32,
    pub name: String,
    pub age: Option<u32>,
    pub current_ability: Option<u32>,
    pub potential: Option<u32>,
    pub natural_positions: Vec<String>,
    pub line: Line,
    pub contract_end: Option<String>,
    pub wage: Option<i64>,
    pub squad_status: Option<String>,
    pub on_loan: bool,
}

/// An active typed injury for a squad member, filtered to `date >= in_game_date`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveInjury {
    pub uid: u32,
    pub name: String,
    pub injury: String,
    pub until: Option<String>,
}

/// A squad plus the club it belongs to.
pub struct Squad {
    pub path: PathBuf,
    pub club_name: String,
    pub club_uid: Option<u32>,
    pub game_date: Option<String>,
    pub members: Vec<Member>,
    pub active_injuries: Vec<ActiveInjury>,
}

/// The save to read: the one asked for, or the newest on this machine.
pub fn pick_save(requested: Option<&str>) -> Result<PathBuf, ToolError> {
    if let Some(path) = requested.map(str::trim).filter(|path| !path.is_empty()) {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Ok(path);
        }
        return Err(ToolError::new(
            Code::NotFound,
            Backend::SaveReader,
            format!("no save at {path}", path = path.display()),
            "Call save_list and pass one of its paths as save.",
        ));
    }
    let roots = saves::roots();
    let found = saves::scan_in(&roots);
    found
        .first()
        .map(|save| save.path.clone())
        .ok_or_else(|| {
            ToolError::new(
                Code::NotFound,
                Backend::SaveReader,
                format!("no save found under {roots:?}"),
                "Pass save with the path of a .fm file, or set FM_SCOUTR_SAVES to the folder that holds them.",
            )
        })
}

/// Open a save and resolve one club. Without a club, the managed club from the save summary.
pub fn read(path: &Path, club: Option<&str>) -> Result<Squad, ToolError> {
    let save = fm_core::SaveFile::open(path).map_err(save_failed)?;
    let (container, info) = (save.container(), save.info());
    let table = fm_core::players::read_table(container, info).map_err(save_failed)?;

    let (club_name, club_uid) = match club.map(str::trim).filter(|c| !c.is_empty()) {
        Some(requested) => resolve_club_requested(&table.players, requested),
        None => resolve_managed_club(container, info, &table.players)?,
    };
    let Some(club_uid) = club_uid.or_else(|| by_name(&table.players, &club_name)) else {
        return Err(ToolError::new(
            Code::NotFound,
            Backend::SaveReader,
            format!("no club named {club_name:?} in this save"),
            "Pass club as the club's exact name or its uid, or omit it for the managed club.",
        ));
    };

    let mut members: Vec<Member> = Vec::new();
    for player in &table.players {
        if player.club_uid != Some(club_uid) {
            continue;
        }
        let record: Value = serde_json::from_str(&player.json_line(table.layout))
            .unwrap_or_else(|_| json!({"uid": player.uid}));
        members.push(member_from(&record));
    }
    members.sort_by_key(|member| std::cmp::Reverse(member.current_ability));

    let game_date = info.game_date.map(|date| date.to_string());
    let active_injuries = match fm_core::injuries::read_active_table(container, info) {
        Ok(table) => active_squad_injuries(&table.rows, &members, game_date.as_deref()),
        Err(_) => Vec::new(),
    };

    Ok(Squad {
        path: path.to_path_buf(),
        club_name,
        club_uid: Some(club_uid),
        game_date,
        members,
        active_injuries,
    })
}

fn active_squad_injuries(
    rows: &[String],
    members: &[Member],
    in_game_date: Option<&str>,
) -> Vec<ActiveInjury> {
    let squad_names: std::collections::HashMap<u32, &str> = members
        .iter()
        .map(|member| (member.uid, member.name.as_str()))
        .collect();
    let mut by_player: std::collections::HashMap<u32, ActiveInjury> =
        std::collections::HashMap::new();
    for raw in rows {
        let Ok(row) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let Some(uid) = row["player_uid"]
            .as_u64()
            .and_then(|u| u32::try_from(u).ok())
        else {
            continue;
        };
        let Some(&squad_name) = squad_names.get(&uid) else {
            continue;
        };
        let kind = row["kind"].as_str().unwrap_or_default();
        let until = row["date"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if !fm_core::injuries::is_active_typed_row(kind, until.as_deref(), in_game_date) {
            continue;
        }
        let injury = row["type_name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| row["type_id"].as_u64().map(|id| format!("Injury #{id}")))
            .unwrap_or_else(|| "Injured".into());
        let candidate = ActiveInjury {
            uid,
            name: squad_name.to_owned(),
            injury,
            until,
        };
        if by_player.get(&uid).is_none_or(|prev| {
            candidate.until.as_deref().unwrap_or_default()
                >= prev.until.as_deref().unwrap_or_default()
        }) {
            by_player.insert(uid, candidate);
        }
    }
    let mut out: Vec<ActiveInjury> = by_player.into_values().collect();
    out.sort_by(|a, b| {
        a.until
            .is_none()
            .cmp(&b.until.is_none())
            .then_with(|| a.until.cmp(&b.until))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn resolve_club_requested(
    players: &[fm_core::players::Player],
    requested: &str,
) -> (String, Option<u32>) {
    if let Ok(uid) = requested.parse::<u32>() {
        let name = players
            .iter()
            .find(|player| player.club_uid == Some(uid))
            .and_then(|player| player.club_name.clone())
            .unwrap_or_else(|| format!("club {uid}"));
        return (name, Some(uid));
    }
    (requested.to_string(), by_name(players, requested))
}

fn by_name(players: &[fm_core::players::Player], name: &str) -> Option<u32> {
    players
        .iter()
        .find(|player| {
            player
                .club_name
                .as_deref()
                .is_some_and(|club| club.eq_ignore_ascii_case(name))
        })
        .and_then(|player| player.club_uid)
        .or_else(|| {
            players
                .iter()
                .find(|player| {
                    player.club_name.as_deref().is_some_and(|club| {
                        club.to_ascii_lowercase()
                            .contains(&name.to_ascii_lowercase())
                    })
                })
                .and_then(|player| player.club_uid)
        })
}

fn resolve_managed_club(
    container: &Container,
    info: &SaveInfo,
    players: &[fm_core::players::Player],
) -> Result<(String, Option<u32>), ToolError> {
    let managed = fm_core::managed_clubs::read(container, info).map_err(save_failed)?;
    if let Some(club) = managed.clubs.first() {
        return Ok((club.club_name.clone(), Some(club.club_uid)));
    }
    // No summary route: fall back to the largest squad, which is a better guess than nothing.
    let mut counts: std::collections::HashMap<(u32, String), usize> =
        std::collections::HashMap::new();
    for player in players {
        if let Some(uid) = player.club_uid {
            let name = player.club_name.clone().unwrap_or_default();
            *counts.entry((uid, name)).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|((_, _), count)| *count)
        .map(|((uid, name), _)| (name, Some(uid)))
        .ok_or_else(|| {
            ToolError::new(
                Code::NotFound,
                Backend::SaveReader,
                "the save names no managed club and has no players",
                "Pass club with a name or uid, or pass another save from save_list.",
            )
        })
}

fn member_from(record: &Value) -> Member {
    let text = |key: &str| record.get(key).and_then(Value::as_str).map(str::to_string);
    let ability = record.get("ability");
    let natural: Vec<String> = record
        .get("natural_positions")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let line = natural
        .first()
        .map(|position| Line::of(position))
        .unwrap_or(Line::Unknown);
    let contract = record.get("contract");
    let contract_text = |key: &str| {
        contract
            .and_then(|c| c.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let contract_flag = |key: &str| {
        contract
            .and_then(|c| c.get(key))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };

    Member {
        uid: record.get("uid").and_then(Value::as_u64).unwrap_or(0) as u32,
        name: text("name")
            .or_else(|| text("full_name"))
            .or_else(|| text("common_name"))
            .unwrap_or_else(|| "(unnamed)".into()),
        age: record
            .get("age")
            .and_then(Value::as_u64)
            .map(|age| age as u32),
        current_ability: ability
            .and_then(|a| a.get("current"))
            .and_then(Value::as_u64)
            .map(|ca| ca as u32),
        potential: ability
            .and_then(|a| a.get("potential"))
            .and_then(Value::as_u64)
            .map(|pa| pa as u32),
        natural_positions: natural,
        line,
        contract_end: contract_text("end"),
        wage: contract.and_then(|c| c.get("wage")).and_then(Value::as_i64),
        squad_status: contract_text("squad_status"),
        on_loan: contract_flag("on_loan"),
    }
}

/// Months between two `YYYY-MM-DD` dates, ignoring days: enough to call a contract expiring.
fn months_until(from: Option<&str>, to: Option<&str>) -> Option<i64> {
    let parse = |value: &str| -> Option<(i64, i64)> {
        let mut parts = value.split('-');
        let year: i64 = parts.next()?.parse().ok()?;
        let month: i64 = parts.next()?.parse().ok()?;
        Some((year, month))
    };
    let (from, to) = (parse(from?)?, parse(to?)?);
    Some((to.0 - from.0) * 12 + (to.1 - from.1))
}

/// The squad as the agent sees it: one object per player, ability first.
pub fn list_json(squad: &Squad, limit: usize) -> Value {
    let players: Vec<Value> = squad
        .members
        .iter()
        .take(limit)
        .map(|member| {
            json!({
                "uid": member.uid,
                "name": member.name,
                "age": member.age,
                "ca": member.current_ability,
                "pa": member.potential,
                "line": member.line.name(),
                "natural_positions": member.natural_positions,
                "contract_end": member.contract_end,
                "wage": member.wage,
                "squad_status": member.squad_status,
                "on_loan": member.on_loan,
            })
        })
        .collect();
    json!({
        "save": squad.path.display().to_string(),
        "club": squad.club_name,
        "club_uid": squad.club_uid,
        "game_date": squad.game_date,
        "total": squad.members.len(),
        "returned": players.len(),
        "players": players,
    })
}

/// Count the squad by line, name the thin and weak ones, and list contracts running out.
pub fn analyze_json(squad: &Squad) -> Value {
    let lines = [
        Line::Goalkeeper,
        Line::Defence,
        Line::Midfield,
        Line::Attack,
    ];
    let with_ca: Vec<u32> = squad
        .members
        .iter()
        .filter_map(|m| m.current_ability)
        .collect();
    let average = if with_ca.is_empty() {
        0
    } else {
        with_ca.iter().sum::<u32>() as i64 / with_ca.len() as i64
    };

    let mut summary = Vec::new();
    for line in lines {
        let group: Vec<&Member> = squad.members.iter().filter(|m| m.line == line).collect();
        let abilities: Vec<u32> = group.iter().filter_map(|m| m.current_ability).collect();
        let average_ca = if abilities.is_empty() {
            0
        } else {
            abilities.iter().sum::<u32>() as i64 / abilities.len() as i64
        };
        let best = group
            .iter()
            .max_by_key(|m| m.current_ability.unwrap_or(0))
            .map(|m| json!({"name": m.name, "ca": m.current_ability}));
        summary.push(json!({
            "line": line.name(),
            "count": group.len(),
            // Two per line is the usual minimum a squad needs to cover a season.
            "thin": group.len() < 2,
            // Fifteen points under the squad's own level is the club's weak spot, not the league's.
            "weak": group.len() >= 2 && average_ca + 15 < average,
            "average_ca": average_ca,
            "best": best,
        }));
    }

    let expiring: Vec<Value> = squad
        .members
        .iter()
        .filter(|m| {
            !m.on_loan
                && months_until(squad.game_date.as_deref(), m.contract_end.as_deref())
                    .is_some_and(|months| months <= 6)
        })
        .map(|m| {
            json!({
                "name": m.name,
                "ca": m.current_ability,
                "contract_end": m.contract_end,
                "line": m.line.name(),
            })
        })
        .collect();

    let loans = squad.members.iter().filter(|m| m.on_loan).count();
    let unknown_positions = squad
        .members
        .iter()
        .filter(|m| m.line == Line::Unknown)
        .count();

    let active_injuries: Vec<Value> = squad
        .active_injuries
        .iter()
        .map(|entry| {
            json!({
                "uid": entry.uid,
                "name": entry.name,
                "injury": entry.injury,
                "until": entry.until,
            })
        })
        .collect();

    json!({
        "save": squad.path.display().to_string(),
        "club": squad.club_name,
        "game_date": squad.game_date,
        "total": squad.members.len(),
        "average_ca": average,
        "lines": summary,
        "expiring_within_6_months": expiring,
        "injured_count": active_injuries.len(),
        "active_injuries": active_injuries,
        "on_loan": loans,
        "unknown_positions": unknown_positions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_fold_into_four_lines() {
        assert_eq!(Line::of("GK"), Line::Goalkeeper);
        assert_eq!(Line::of("DC"), Line::Defence);
        assert_eq!(Line::of("WBR"), Line::Defence);
        assert_eq!(Line::of("DM"), Line::Midfield);
        assert_eq!(Line::of("AML"), Line::Attack);
        assert_eq!(Line::of("STC"), Line::Attack);
        assert_eq!(Line::of("??"), Line::Unknown);
    }

    #[test]
    fn a_contract_six_months_out_is_flagged_by_month_distance() {
        assert_eq!(
            months_until(Some("2025-12-29"), Some("2026-06-30")),
            Some(6)
        );
        assert_eq!(
            months_until(Some("2025-12-29"), Some("2027-01-01")),
            Some(13)
        );
        assert_eq!(months_until(Some("2025-12-29"), None), None);
        assert_eq!(months_until(None, Some("2026-01-01")), None);
    }

    #[test]
    fn a_member_takes_the_fields_an_agent_needs() {
        let record = json!({
            "uid": 7, "name": "Ana", "age": 24,
            "ability": {"current": 120, "potential": 150},
            "natural_positions": ["AMC", "STC"],
            "contract": {"end": "2026-05-31", "wage": 9000, "on_loan": true, "squad_status": "star_player"}
        });
        let member = member_from(&record);
        assert_eq!(member.uid, 7);
        assert_eq!(member.line, Line::Attack);
        assert_eq!(member.current_ability, Some(120));
        assert!(member.on_loan);
        assert_eq!(member.contract_end.as_deref(), Some("2026-05-31"));
    }

    #[test]
    fn active_squad_injuries_filters_history_expired_and_other_clubs() {
        let members = vec![
            member_from(&json!({"uid": 10, "name": "Antonio Silva"})),
            member_from(&json!({"uid": 11, "name": "Diogo"})),
            member_from(&json!({"uid": 12, "name": "Recovered Winger"})),
        ];
        let rows = vec![
            json!({"kind": "history", "player_uid": 10, "date": "2026-08-01"}).to_string(),
            json!({"kind": "typed", "player_uid": 10, "date": "2026-09-20", "type_name": "Pulled Hamstring"}).to_string(),
            json!({"kind": "typed", "player_uid": 11, "date": "2026-09-05", "type_name": "Sprained Ankle"}).to_string(),
            json!({"kind": "typed", "player_uid": 12, "date": "2026-09-01", "type_name": "Groin Strain"}).to_string(),
            json!({"kind": "typed", "player_uid": 99, "date": "2026-09-25", "type_name": "Broken Toe"}).to_string(),
        ];
        let active = active_squad_injuries(&rows, &members, Some("2026-09-05"));
        assert_eq!(
            active,
            vec![
                ActiveInjury {
                    uid: 11,
                    name: "Diogo".into(),
                    injury: "Sprained Ankle".into(),
                    until: Some("2026-09-05".into()),
                },
                ActiveInjury {
                    uid: 10,
                    name: "Antonio Silva".into(),
                    injury: "Pulled Hamstring".into(),
                    until: Some("2026-09-20".into()),
                },
            ]
        );
    }
}
