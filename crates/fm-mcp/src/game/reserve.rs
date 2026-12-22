//! Live fog-of-war-safe Reserve / B-Team / U21 / U18 management readers
//! (`game_reserve_teams_list`, `game_reserve_team_read`) for #406.
//!
//! Discovers every non-first-team squad from FM27's `list_subtabs` (`SquadScreen` subtabs with
//! `asset_guid` `7957386accba7b44d81ac248d04efbac`) and opens each team's Squad, Dynamics,
//! Training, Individual Training, Mentoring, Training Intensity, Coach Assignments, Staff,
//! Fixture Schedule, or Competitions via `SelectSubtabEvent` with the team's explicit `object_id`.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::ui::{Element, find, not_confirmed, pause, plain, shown, wait_for};
use crate::reply::{Backend, Code, ToolError, ToolResult};

pub(crate) const RESERVE_SQUAD_GUID: &str = "7957386accba7b44d81ac248d04efbac";
pub(crate) const RESERVE_DYNAMICS_GUID: &str = "1ebaf239acfff9f469dfd35b2a14b3a1";
pub(crate) const RESERVE_TRAINING_GUID: &str = "9925aa51dd9e78f438d92dc65b26d9cc";
pub(crate) const RESERVE_INDIVIDUAL_TRAINING_GUID: &str = "41012275212b88b46957d71fc17c5876";
pub(crate) const RESERVE_MENTORING_GUID: &str = "d4f349f49047bdb47a53216fa71298f3";
pub(crate) const RESERVE_TRAINING_INTENSITY_GUID: &str = "6f6099935b22261459f76dc63f312b14";
pub(crate) const RESERVE_COACH_ASSIGNMENTS_GUID: &str = "b134c6823f6d1784c97dfd072102c8dc";
pub(crate) const RESERVE_STAFF_GUID: &str = "9ba550b513bf5144da547e7d87df80da";
pub(crate) const RESERVE_FIXTURES_GUID: &str = "cc93f9746a2f0204d8d5a7bcb3fb316f";
pub(crate) const RESERVE_COMPETITIONS_GUID: &str = "ed5ea2b61dbc27843a5bdae84aefc91f";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReserveTeam {
    pub name: String,
    pub team_id: i64,
    pub subtabs: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReserveSection {
    pub name: &'static str,
    pub guid: &'static str,
    pub panel: Option<&'static str>,
    pub verify_team_header: bool,
}

pub(crate) fn resolve_reserve_section(raw: &str) -> Option<ReserveSection> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "squad" | "players" => Some(ReserveSection {
            name: "squad",
            guid: RESERVE_SQUAD_GUID,
            panel: Some("TeamSquadReport"),
            verify_team_header: true,
        }),
        "dynamics" => Some(ReserveSection {
            name: "dynamics",
            guid: RESERVE_DYNAMICS_GUID,
            panel: Some("YouthReportSiteYouthDynamicsCard"),
            verify_team_header: true,
        }),
        "training" => Some(ReserveSection {
            name: "training",
            guid: RESERVE_TRAINING_GUID,
            panel: Some("CalendarToolTrainingTab"),
            verify_team_header: false,
        }),
        "individual_training" | "individual" => Some(ReserveSection {
            name: "individual_training",
            guid: RESERVE_INDIVIDUAL_TRAINING_GUID,
            panel: Some("TeamIndividualTrainingTool"),
            verify_team_header: false,
        }),
        "mentoring" => Some(ReserveSection {
            name: "mentoring",
            guid: RESERVE_MENTORING_GUID,
            panel: Some("MentoringCard"),
            verify_team_header: false,
        }),
        "training_intensity" | "intensity" => Some(ReserveSection {
            name: "training_intensity",
            guid: RESERVE_TRAINING_INTENSITY_GUID,
            panel: Some("TrainingIntensityCard"),
            verify_team_header: false,
        }),
        "coach_assignments" | "coaches" => Some(ReserveSection {
            name: "coach_assignments",
            guid: RESERVE_COACH_ASSIGNMENTS_GUID,
            panel: Some("TrainingCoachAssignmentsTool"),
            verify_team_header: false,
        }),
        "staff" => Some(ReserveSection {
            name: "staff",
            guid: RESERVE_STAFF_GUID,
            panel: Some("ClubAllStaffTool"),
            verify_team_header: false,
        }),
        "fixtures" | "schedule" => Some(ReserveSection {
            name: "fixtures",
            guid: RESERVE_FIXTURES_GUID,
            panel: Some("CalendarToolFixturesTab"),
            verify_team_header: false,
        }),
        "competitions" | "standings" => Some(ReserveSection {
            name: "competitions",
            guid: RESERVE_COMPETITIONS_GUID,
            panel: None,
            verify_team_header: false,
        }),
        _ => None,
    }
}

/// Extract non-first-team squads (Reserve, B-Team, U23, U21, U19, U18, etc.) from `list_subtabs`.
///
/// First-team / club-level entries on `SquadScreen` share the club's `object_id` (also carried by
/// `Dynamics` / `Youth Setup` / `ClubScreen` entries), whereas each secondary squad carries its
/// own distinct `Team` `object_id` (e.g. `2000778596` for Arsenal U21s, `2000778597` for U18s)
/// on a `kind == "subtab"` row with `asset_guid == RESERVE_SQUAD_GUID`.
pub(crate) fn extract_reserve_teams(subtabs: &Value) -> Vec<ReserveTeam> {
    let Some(rows) = subtabs.get("main_tabs").and_then(Value::as_array) else {
        return Vec::new();
    };

    // Identify the club's first-team / club object_id from ClubScreen or SquadScreen Youth Setup.
    let mut club_ids: HashSet<i64> = HashSet::new();
    for row in rows {
        if row.get("map").and_then(Value::as_str) != Some("active") {
            continue;
        }
        let group = row.get("group").and_then(Value::as_str);
        let guid = row.get("asset_guid").and_then(Value::as_str).unwrap_or("");
        if let Some(oid) = row.get("object_id").and_then(Value::as_i64)
            && (group == Some("ClubScreen")
                || guid.eq_ignore_ascii_case("fdc4ca40b0312734b9a99317f9d351d0")
                || guid.eq_ignore_ascii_case("e88d1df476224bc4aa5751e7ff122497"))
        {
            club_ids.insert(oid);
        }
    }

    let mut teams: BTreeMap<i64, ReserveTeam> = BTreeMap::new();
    let mut order: Vec<i64> = Vec::new();

    for row in rows {
        if row.get("map").and_then(Value::as_str) != Some("active") {
            continue;
        }
        if row.get("group").and_then(Value::as_str) != Some("SquadScreen") {
            continue;
        }
        if row.get("disabled").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let kind = row.get("kind").and_then(Value::as_str);
        let guid = row.get("asset_guid").and_then(Value::as_str).unwrap_or("");
        let Some(oid) = row.get("object_id").and_then(Value::as_i64) else {
            continue;
        };
        if oid < 0 || club_ids.contains(&oid) {
            continue;
        }
        let Some(label) = row
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };

        if kind == Some("subtab") && guid.eq_ignore_ascii_case(RESERVE_SQUAD_GUID) {
            if !teams.contains_key(&oid) {
                order.push(oid);
                teams.insert(
                    oid,
                    ReserveTeam {
                        name: label.to_string(),
                        team_id: oid,
                        subtabs: Vec::new(),
                    },
                );
            }
        } else if kind == Some("subtab_child")
            && let Some(entry) = teams.get_mut(&oid)
            && !entry.subtabs.iter().any(|s| s == label)
        {
            entry.subtabs.push(label.to_string());
        }
    }

    order
        .into_iter()
        .filter_map(|id| teams.remove(&id))
        .collect()
}

fn team_query_matches(team_name: &str, query: &str) -> bool {
    let n = team_name.to_ascii_lowercase();
    let q = query.trim().to_ascii_lowercase();
    if n == q || n.contains(&q) {
        return true;
    }
    // Cross-language youth/reserve aliases (EN <-> PT): U21 <-> Sub-21/S-21, U18 <-> Sub-18/S-18, etc.
    let aliases: &[(&[&str], &[&str])] = &[
        (
            &["u23", "sub-23", "sub23", "s-23"],
            &["u23", "sub-23", "sub 23", "s-23"],
        ),
        (
            &["u21", "sub-21", "sub21", "s-21"],
            &["u21", "sub-21", "sub 21", "s-21"],
        ),
        (
            &["u19", "sub-19", "sub19", "s-19"],
            &["u19", "sub-19", "sub 19", "s-19"],
        ),
        (
            &["u18", "sub-18", "sub18", "s-18"],
            &["u18", "sub-18", "sub 18", "s-18"],
        ),
        (
            &["b", "b team", "equipa b", "ii"],
            &[" b", "equipa b", " ii", " 2"],
        ),
        (
            &["reserves", "reserve", "reservas"],
            &["reserve", "reservas", "u21", "sub-21", "u23", "sub-23"],
        ),
    ];
    for (triggers, needles) in aliases {
        if triggers.contains(&q.as_str()) && needles.iter().any(|needle| n.contains(needle)) {
            return true;
        }
    }
    false
}

pub(crate) fn match_reserve_team<'a>(
    teams: &'a [ReserveTeam],
    team_id: Option<i64>,
    team: Option<&str>,
) -> Result<&'a ReserveTeam, ToolError> {
    if let Some(id) = team_id {
        return teams.iter().find(|t| t.team_id == id).ok_or_else(|| {
            ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!("team_id {id} is not in the club's reserve/youth teams list"),
                "Call game_reserve_teams_list to see available reserve/youth teams and team_ids.",
            )
        });
    }
    let Some(q) = team.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(ToolError::invalid(
            "game_reserve_team_read requires team or team_id",
            "Pass team (e.g. \"U21\", \"Sub-21\", \"U18\", or exact team name) or team_id from game_reserve_teams_list.",
        ));
    };
    let q_lc = q.to_ascii_lowercase();
    let exact: Vec<&ReserveTeam> = teams
        .iter()
        .filter(|t| t.name.to_ascii_lowercase() == q_lc)
        .collect();
    if exact.len() == 1 {
        return Ok(exact[0]);
    }
    let matched: Vec<&ReserveTeam> = teams
        .iter()
        .filter(|t| team_query_matches(&t.name, q))
        .collect();
    if matched.len() == 1 {
        return Ok(matched[0]);
    }
    let names: Vec<&str> = teams.iter().map(|t| t.name.as_str()).collect();
    if matched.len() > 1 {
        return Err(ToolError::invalid(
            format!("team {q:?} is ambiguous; matches multiple of {names:?}"),
            "Pass a more specific team name or team_id from game_reserve_teams_list.",
        ));
    }
    Err(ToolError::new(
        Code::NotFound,
        Backend::GameBridge,
        format!("no reserve/youth team matches {q:?}; available: {names:?}"),
        "Call game_reserve_teams_list to inspect the club's available reserve/youth teams.",
    ))
}

/// Extract the squad count from headers like `"U21 Squad Players (29)"` / `"Jogadores do Plantel Sub-21 (29)"`.
pub(crate) fn extract_squad_count(texts: &[String]) -> Option<u32> {
    for t in texts {
        if let Some(start) = t.rfind('(')
            && let Some(end) = t[start + 1..].find(')')
            && let Ok(n) = t[start + 1..start + 1 + end].trim().parse::<u32>()
            && (t.to_ascii_lowercase().contains("squad")
                || t.to_ascii_lowercase().contains("plantel")
                || t.to_ascii_lowercase().contains("player")
                || t.to_ascii_lowercase().contains("jogador"))
        {
            return Some(n);
        }
    }
    None
}

fn wait_for_panel_root(panel: &str) -> Result<String, ToolError> {
    wait_for(panel, &format!("{panel} showing"), || {
        Ok(find(json!({ "name": panel, "limit": 4 }))?
            .into_iter()
            .find(|el| el.shown)
            .map(|el| el.path))
    })
}

/// The `game_reserve_teams_list` tool (#406): discover all non-first-team squads (Reserve,
/// B-Team, U23, U21, U19, U18) and their live `team_id`s and subtabs. Fog-of-war safe and read-only.
pub fn reserve_teams_list(_arguments: &Value) -> ToolResult {
    let subtabs = bridge::list_subtabs(Some("main_tabs"), None, None)?.ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the installed FmAgent.dll has no list_subtabs op",
            "Build and install the current FmAgent.dll plugin, restart the game, and retry.",
        )
    })?;
    let teams = extract_reserve_teams(&subtabs);
    let out: Vec<Value> = teams
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "team_id": t.team_id,
                "subtabs": t.subtabs,
            })
        })
        .collect();
    Ok(json!({
        "fog_of_war_safe": true,
        "count": out.len(),
        "teams": out,
    }))
}

/// The `game_reserve_team_read` tool (#406): open and read a reserve/B-team/U21/U18 section
/// (`squad`, `dynamics`, `training`, `individual_training`, `mentoring`, `training_intensity`,
/// `coach_assignments`, `staff`, `fixtures`, `competitions`) with strict team-ownership
/// verification. Leaves the team's section open so follow-up training/mentoring/friendly tools can
/// operate directly on that team. Fog-of-war safe and read-only.
pub fn reserve_team_read(arguments: &Value) -> ToolResult {
    let section_raw = arguments
        .get("section")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("squad");
    let spec = resolve_reserve_section(section_raw).ok_or_else(|| {
        ToolError::invalid(
            format!("unknown reserve team section {section_raw:?}"),
            "Pass section as one of: squad, dynamics, training, individual_training, mentoring, training_intensity, coach_assignments, staff, fixtures, competitions.",
        )
    })?;
    let team_query = arguments
        .get("team")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let team_id = arguments.get("team_id").and_then(Value::as_i64);

    if team_id.is_none() && team_query.is_none() {
        return Err(ToolError::invalid(
            "game_reserve_team_read requires team or team_id",
            "Pass team (e.g. \"U21\", \"Sub-21\", \"U18\") or team_id from game_reserve_teams_list.",
        ));
    }

    let subtabs = bridge::list_subtabs(Some("main_tabs"), None, None)?.ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the installed FmAgent.dll has no list_subtabs op",
            "Build and install the current FmAgent.dll plugin, restart the game, and retry.",
        )
    })?;
    let teams = extract_reserve_teams(&subtabs);
    let target = match_reserve_team(&teams, team_id, team_query)?;

    let dispatched =
        bridge::open_secondary_tab_for_object(spec.panel, spec.guid, target.team_id)?
            .ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::GameBridge,
                    format!(
                        "could not open section {} for {} (team_id={})",
                        spec.name, target.name, target.team_id
                    ),
                    "Ensure the latest FmAgent.dll with object_id support is loaded and a career is open.",
                )
            })?;
    let root = wait_for_panel_root(&dispatched)?;
    pause();

    let els: Vec<Element> = shown(json!({ "type": "SIText", "under": root, "limit": 220 }))?;
    let texts: Vec<String> = els.iter().filter_map(plain).collect();

    let team_verified = texts.iter().any(|t| {
        t.to_ascii_lowercase()
            .contains(&target.name.to_ascii_lowercase())
    });
    if spec.verify_team_header && !team_verified {
        return Err(not_confirmed(
            &dispatched,
            &format!(
                "opened {} did not confirm team ownership for {:?} (team_id={}); refusing to substitute another squad",
                dispatched, target.name, target.team_id
            ),
        ));
    }

    let mut payload = serde_json::Map::new();
    payload.insert("fog_of_war_safe".into(), json!(true));
    payload.insert("team".into(), json!(target.name));
    payload.insert("team_id".into(), json!(target.team_id));
    payload.insert("section".into(), json!(spec.name));
    payload.insert("panel".into(), json!(dispatched));
    payload.insert("team_verified".into(), json!(team_verified));
    payload.insert("text_count".into(), json!(texts.len()));

    if spec.name == "squad" {
        let player_count = extract_squad_count(&texts);
        let players: Vec<String> = els
            .iter()
            .filter(|el| {
                el.name.as_deref() == Some("primary-text")
                    || el.under("player-name-button-template")
                    || el.under("PlayerLink")
            })
            .filter_map(plain)
            .collect();
        payload.insert("player_count".into(), json!(player_count));
        payload.insert("visible_players_count".into(), json!(players.len()));
        payload.insert("visible_players".into(), json!(players));
    }

    payload.insert("texts".into(), json!(texts));
    Ok(Value::Object(payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_subtabs() -> Value {
        json!({
            "main_tabs": [
                {
                    "map": "active",
                    "group": "ClubScreen",
                    "parent": null,
                    "label": "Club Profile",
                    "asset_guid": "9d324a9fbee18304cb7dbac45ecc0ee9",
                    "object_id": 602,
                    "disabled": false
                },
                {
                    "map": "active",
                    "group": "SquadScreen",
                    "kind": "subtab",
                    "parent": null,
                    "label": "First Team",
                    "asset_guid": RESERVE_SQUAD_GUID,
                    "object_id": 602,
                    "disabled": false
                },
                {
                    "map": "active",
                    "group": "SquadScreen",
                    "kind": "subtab",
                    "parent": null,
                    "label": "Arsenal U21s",
                    "asset_guid": RESERVE_SQUAD_GUID,
                    "object_id": 2000778596,
                    "disabled": false
                },
                {
                    "map": "active",
                    "group": "SquadScreen",
                    "kind": "subtab_child",
                    "parent": "Arsenal U21s",
                    "label": "Training",
                    "asset_guid": RESERVE_TRAINING_GUID,
                    "object_id": 2000778596,
                    "disabled": false
                },
                {
                    "map": "active",
                    "group": "SquadScreen",
                    "kind": "subtab",
                    "parent": null,
                    "label": "Arsenal U18s",
                    "asset_guid": RESERVE_SQUAD_GUID,
                    "object_id": 2000778597,
                    "disabled": false
                }
            ]
        })
    }

    #[test]
    fn extract_reserve_teams_excludes_first_team_and_collects_subtabs() {
        let teams = extract_reserve_teams(&sample_subtabs());
        assert_eq!(teams.len(), 2);
        assert_eq!(teams[0].name, "Arsenal U21s");
        assert_eq!(teams[0].team_id, 2000778596);
        assert_eq!(teams[0].subtabs, vec!["Training"]);
        assert_eq!(teams[1].name, "Arsenal U18s");
        assert_eq!(teams[1].team_id, 2000778597);
    }

    #[test]
    fn match_reserve_team_supports_en_pt_aliases_and_fails_closed() {
        let pt_teams = vec![
            ReserveTeam {
                name: "Arsenal Sub-21".into(),
                team_id: 2000778596,
                subtabs: vec![],
            },
            ReserveTeam {
                name: "Arsenal Sub-18".into(),
                team_id: 2000778597,
                subtabs: vec![],
            },
        ];
        assert_eq!(
            match_reserve_team(&pt_teams, None, Some("u21"))
                .unwrap()
                .team_id,
            2000778596
        );
        assert_eq!(
            match_reserve_team(&pt_teams, None, Some("U18"))
                .unwrap()
                .team_id,
            2000778597
        );
        assert_eq!(
            match_reserve_team(&pt_teams, Some(2000778597), None)
                .unwrap()
                .name,
            "Arsenal Sub-18"
        );
        assert_eq!(
            match_reserve_team(&pt_teams, None, Some("Arsenal"))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
        assert_eq!(
            match_reserve_team(&pt_teams, None, Some("U19"))
                .unwrap_err()
                .code,
            Code::NotFound
        );
    }

    #[test]
    fn extract_squad_count_parses_en_and_pt_headers() {
        assert_eq!(
            extract_squad_count(&["Arsenal U21s".into(), "U21 Squad Players (29)".into()]),
            Some(29)
        );
        assert_eq!(
            extract_squad_count(&[
                "Arsenal Sub-18".into(),
                "Jogadores do Plantel Sub-18 (22)".into()
            ]),
            Some(22)
        );
    }

    #[test]
    fn reserve_team_read_validates_args_before_bridge() {
        assert_eq!(
            reserve_team_read(&json!({"team": "u21", "section": "bogus"}))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
        assert_eq!(
            reserve_team_read(&json!({"section": "squad"}))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
    }
}
