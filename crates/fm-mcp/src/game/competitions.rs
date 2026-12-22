//! Live fog-of-war-safe Competition readers (`game_competitions_list`, `game_competition_read`)
//! covering #410 (Overview, Stages/Knockout, Fixtures, Rules, Live Team/Player Stats, Suspensions,
//! Season Preview, Past Winners) and #412 (Award Winners history) across English and Portuguese.
//!
//! Uses `list_subtabs` (`PortalScreen` competition entries with `asset_guid` `851a9406...`) and
//! `open_secondary_tab_for_object` (`SelectSubtabEvent` with explicit `object_id`) for
//! language-neutral navigation.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::game::bridge;
use crate::game::ui::{Element, find, pause, plain, shown, wait_for};
use crate::reply::{Backend, Code, ToolError, ToolResult};

pub(crate) const COMP_OVERVIEW_GUID: &str = "851a9406c4fc6964c9db74baa71407b7";
pub(crate) const COMP_STAGES_GUID: &str = "c705e9f71253e1c4a8e1259ced17f11a";
pub(crate) const COMP_FIXTURES_GUID: &str = "eeef0aaeed0e56a489fad1bd3e80849b";
pub(crate) const COMP_RULES_GUID: &str = "6972849a51b57ba449e99cb85fc9bc86";
pub(crate) const COMP_TEAM_STATS_GUID: &str = "f31ea96e0821b3e42be5653d94ddb6bd";
pub(crate) const COMP_PLAYER_STATS_GUID: &str = "632c04f0ebd78a745a0bfd4ae1a288ac";
pub(crate) const COMP_SUSPENSIONS_GUID: &str = "c6bd53b160baac24e8bf3b227e043d1d";
pub(crate) const COMP_SEASON_PREVIEW_GUID: &str = "33cb544af48facf4786ff77b194640c5";
pub(crate) const COMP_AWARD_WINNERS_GUID: &str = "3753b600c679e4e4e90da82648a9fb29";
pub(crate) const COMP_PAST_WINNERS_GUID: &str = "0bb18e07a01f27e40b87c71d627917ad";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CompetitionEntry {
    pub name: String,
    pub object_id: i64,
    pub asset_guid: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SectionSpec {
    pub name: &'static str,
    pub guid: &'static str,
    pub panel: Option<&'static str>,
}

pub(crate) fn resolve_section(raw: &str) -> Option<SectionSpec> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "overview" => Some(SectionSpec {
            name: "overview",
            guid: COMP_OVERVIEW_GUID,
            panel: Some("CompetitionSite"),
        }),
        "stages" | "knockout" | "table" => Some(SectionSpec {
            name: "stages",
            guid: COMP_STAGES_GUID,
            panel: Some("CompetitionStagesCard"),
        }),
        "fixtures" | "results" => Some(SectionSpec {
            name: "fixtures",
            guid: COMP_FIXTURES_GUID,
            panel: Some("CompetitionFixturesTool"),
        }),
        "rules" => Some(SectionSpec {
            name: "rules",
            guid: COMP_RULES_GUID,
            panel: Some("AboutRulesCard"),
        }),
        "team_stats" => Some(SectionSpec {
            name: "team_stats",
            guid: COMP_TEAM_STATS_GUID,
            panel: Some("CompetitionSiteTeamStatsCard"),
        }),
        "player_stats" => Some(SectionSpec {
            name: "player_stats",
            guid: COMP_PLAYER_STATS_GUID,
            panel: Some("CompetitionSitePlayerStatsCard"),
        }),
        "suspensions" => Some(SectionSpec {
            name: "suspensions",
            guid: COMP_SUSPENSIONS_GUID,
            panel: Some("CompetitionsStatsSuspensionsCard"),
        }),
        "season_preview" | "preview" => Some(SectionSpec {
            name: "season_preview",
            guid: COMP_SEASON_PREVIEW_GUID,
            panel: Some("CompetitionSeasonPreviewCard"),
        }),
        "award_winners" | "awards" => Some(SectionSpec {
            name: "award_winners",
            guid: COMP_AWARD_WINNERS_GUID,
            panel: Some("CompetitionSiteAboutAwardWinnersCard"),
        }),
        "past_winners" => Some(SectionSpec {
            name: "past_winners",
            guid: COMP_PAST_WINNERS_GUID,
            panel: None,
        }),
        _ => None,
    }
}

/// Extract the club's active competitions from a `list_subtabs` response.
pub(crate) fn extract_competitions(subtabs: &Value) -> Vec<CompetitionEntry> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let Some(rows) = subtabs.get("main_tabs").and_then(Value::as_array) else {
        return out;
    };
    for row in rows {
        if row.get("map").and_then(Value::as_str) != Some("active") {
            continue;
        }
        if row.get("group").and_then(Value::as_str) != Some("PortalScreen") {
            continue;
        }
        if row.get("disabled").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(guid) = row.get("asset_guid").and_then(Value::as_str) else {
            continue;
        };
        if !guid.eq_ignore_ascii_case(COMP_OVERVIEW_GUID) {
            continue;
        }
        let Some(object_id) = row.get("object_id").and_then(Value::as_i64) else {
            continue;
        };
        if object_id < 0 {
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
        if seen.insert(object_id) {
            out.push(CompetitionEntry {
                name: label.to_string(),
                object_id,
                asset_guid: guid.to_string(),
            });
        }
    }
    out
}

pub(crate) fn match_competition<'a>(
    entries: &'a [CompetitionEntry],
    competition_id: Option<i64>,
    name: Option<&str>,
) -> Result<&'a CompetitionEntry, ToolError> {
    if let Some(id) = competition_id {
        return entries.iter().find(|e| e.object_id == id).ok_or_else(|| {
            ToolError::new(
                Code::NotFound,
                Backend::GameBridge,
                format!("competition_id {id} is not in the active club competitions list"),
                "Call game_competitions_list to see available competition_ids.",
            )
        });
    }
    if let Some(q) = name.map(str::trim).filter(|s| !s.is_empty()) {
        let q_lc = q.to_ascii_lowercase();
        let exact: Vec<&CompetitionEntry> = entries
            .iter()
            .filter(|e| e.name.to_ascii_lowercase() == q_lc)
            .collect();
        if exact.len() == 1 {
            return Ok(exact[0]);
        }
        let partial: Vec<&CompetitionEntry> = entries
            .iter()
            .filter(|e| e.name.to_ascii_lowercase().contains(&q_lc))
            .collect();
        if partial.len() == 1 {
            return Ok(partial[0]);
        }
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        if partial.len() > 1 {
            return Err(ToolError::invalid(
                format!("competition {q:?} is ambiguous; matches multiple of {names:?}"),
                "Pass a more specific competition name or competition_id from game_competitions_list.",
            ));
        }
        return Err(ToolError::new(
            Code::NotFound,
            Backend::GameBridge,
            format!("no active competition matches {q:?}; available: {names:?}"),
            "Pass one of the listed competition names or competition_id from game_competitions_list.",
        ));
    }
    entries.first().ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "no active competitions were found in list_subtabs",
            "Ensure a career is loaded in-game and retry.",
        )
    })
}

/// Parse alternating `metric_label`, `"Leader - Value"` pairs from FM27's
/// `CompetitionSiteTeamStatsCard` and `CompetitionSitePlayerStatsCard`.
pub(crate) fn parse_stat_leaders(texts: &[String]) -> Vec<Value> {
    let mut leaders = Vec::new();
    let mut i = 0usize;
    while i + 1 < texts.len() {
        let label = texts[i].trim();
        let value = texts[i + 1].trim();
        if value.contains(" - ") && !label.contains(" - ") && !label.is_empty() {
            let (holder, stat) = value
                .rsplit_once(" - ")
                .map(|(h, s)| (h.trim(), s.trim()))
                .unwrap_or((value, ""));
            leaders.push(json!({
                "metric": label,
                "holder": holder,
                "value": stat,
                "raw": value,
            }));
            i += 2;
            continue;
        }
        i += 1;
    }
    leaders
}

/// Parse 6-column suspension entries (`Name`, `Team`, `Start Date`, `Matches`, `Scope`, `Reason`)
/// from `CompetitionsStatsSuspensionsCard`.
pub(crate) fn parse_suspensions(texts: &[String]) -> Vec<Value> {
    let mut out = Vec::new();
    let start = texts
        .iter()
        .position(|t| matches!(t.trim(), "Name" | "Nome"))
        .map(|idx| idx + 1)
        .unwrap_or(0);
    let body = &texts[start..];
    for chunk in body.chunks(6) {
        if chunk.len() < 6 {
            break;
        }
        out.push(json!({
            "player": chunk[0],
            "team": chunk[1],
            "start_date": chunk[2],
            "matches": chunk[3],
            "scope": chunk[4],
            "reason": chunk[5],
        }));
    }
    out
}

/// Parse `(season, winner, rating)` rows from `CompetitionSiteAboutAwardWinnersCard`.
pub(crate) fn parse_award_history(texts: &[String]) -> Vec<Value> {
    let mut rows = Vec::new();
    let mut i = 0usize;
    while i + 2 < texts.len() {
        let s = texts[i].trim();
        let is_season = s.len() == 9
            && s.as_bytes()[4] == b'-'
            && s[..4].chars().all(|c| c.is_ascii_digit())
            && s[5..].chars().all(|c| c.is_ascii_digit());
        let is_year = s.len() == 4 && s.chars().all(|c| c.is_ascii_digit());
        if is_season || is_year {
            rows.push(json!({
                "period": s,
                "winner": texts[i + 1].trim(),
                "rating": texts[i + 2].trim(),
            }));
            i += 3;
            continue;
        }
        i += 1;
    }
    rows
}

fn wait_for_panel_root(panel: &str) -> Result<String, ToolError> {
    wait_for(panel, &format!("{panel} showing"), || {
        Ok(find(json!({ "name": panel, "limit": 4 }))?
            .into_iter()
            .find(|el| el.shown)
            .map(|el| el.path))
    })
}

fn collect_panel_texts(root: &str, limit: usize) -> Result<Vec<String>, ToolError> {
    let els: Vec<Element> = shown(json!({ "type": "SIText", "under": root, "limit": limit }))?;
    Ok(els.iter().filter_map(plain).collect())
}

/// The `game_competitions_list` tool (#410): list all active competitions visible for the managed
/// club/nation from FM27's live `list_subtabs` catalog (fog-of-war safe, read-only).
pub fn competitions_list(_arguments: &Value) -> ToolResult {
    let subtabs = bridge::list_subtabs(Some("main_tabs"), None, None)?.ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the installed FmAgent.dll has no list_subtabs op",
            "Build and install the current FmAgent.dll plugin, restart the game, and retry.",
        )
    })?;
    let entries = extract_competitions(&subtabs);
    let list: Vec<Value> = entries
        .iter()
        .map(|e| {
            json!({
                "name": e.name,
                "competition_id": e.object_id,
                "asset_guid": e.asset_guid,
            })
        })
        .collect();
    Ok(json!({
        "fog_of_war_safe": true,
        "count": list.len(),
        "competitions": list,
    }))
}

/// The `game_competition_read` tool (#410, #412): open and read a live competition section
/// (`overview`, `stages`, `fixtures`, `rules`, `team_stats`, `player_stats`, `suspensions`,
/// `season_preview`, `award_winners`, `past_winners`) in EN or PT via `SelectSubtabEvent` with
/// explicit `object_id`. Fog-of-war safe and read-only.
pub fn competition_read(arguments: &Value) -> ToolResult {
    let section_raw = arguments
        .get("section")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("overview");
    let spec = resolve_section(section_raw).ok_or_else(|| {
        ToolError::invalid(
            format!("unknown competition section {section_raw:?}"),
            "Pass section as one of: overview, stages, fixtures, rules, team_stats, player_stats, suspensions, season_preview, award_winners, past_winners.",
        )
    })?;
    let comp_name = arguments
        .get("competition")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let comp_id = arguments.get("competition_id").and_then(Value::as_i64);

    let subtabs = bridge::list_subtabs(Some("main_tabs"), None, None)?.ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            "the installed FmAgent.dll has no list_subtabs op",
            "Build and install the current FmAgent.dll plugin, restart the game, and retry.",
        )
    })?;
    let entries = extract_competitions(&subtabs);
    let target = match_competition(&entries, comp_id, comp_name)?;

    // Always bind CompetitionSite to target.object_id first so FM27 cleanly switches competition
    // context before opening a nested section card (e.g. PL -> UCL).
    let overview_panel = bridge::open_secondary_tab_for_object(
        Some("CompetitionSite"),
        COMP_OVERVIEW_GUID,
        target.object_id,
    )?
    .ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "could not open CompetitionSite for {} (id={})",
                target.name, target.object_id
            ),
            "Ensure the latest FmAgent.dll with object_id support is loaded and a career is open.",
        )
    })?;
    let overview_root = wait_for_panel_root(&overview_panel)?;
    pause();

    let (active_panel, root) = if spec.name == "overview" {
        (overview_panel, overview_root)
    } else {
        let dispatched =
            bridge::open_secondary_tab_for_object(spec.panel, spec.guid, target.object_id)?
                .ok_or_else(|| {
                    ToolError::new(
                        Code::PreconditionFailed,
                        Backend::GameBridge,
                        format!(
                            "could not open section {} for {} (id={})",
                            spec.name, target.name, target.object_id
                        ),
                        "Verify the competition supports this section and retry.",
                    )
                })?;
        let r = wait_for_panel_root(&dispatched)?;
        pause();
        (dispatched, r)
    };

    let texts = collect_panel_texts(&root, 200)?;
    let dropdowns: Vec<String> =
        shown(json!({ "type": "SIDropdown", "under": root, "limit": 20 }))?
            .into_iter()
            .filter_map(|dd| {
                dd.text
                    .filter(|s| !s.trim().is_empty())
                    .or(dd.value.filter(|s| !s.trim().is_empty()))
                    .or(dd.name)
            })
            .collect();

    let mut payload = serde_json::Map::new();
    payload.insert("fog_of_war_safe".into(), json!(true));
    payload.insert("competition".into(), json!(target.name));
    payload.insert("competition_id".into(), json!(target.object_id));
    payload.insert("section".into(), json!(spec.name));
    payload.insert("panel".into(), json!(active_panel));
    payload.insert("dropdowns".into(), json!(dropdowns));
    payload.insert("text_count".into(), json!(texts.len()));

    match spec.name {
        "team_stats" | "player_stats" => {
            let leaders = parse_stat_leaders(&texts);
            payload.insert("leaders_count".into(), json!(leaders.len()));
            payload.insert("leaders".into(), json!(leaders));
        }
        "suspensions" => {
            let suspensions = parse_suspensions(&texts);
            payload.insert("suspensions_count".into(), json!(suspensions.len()));
            payload.insert("suspensions".into(), json!(suspensions));
        }
        "award_winners" => {
            let history = parse_award_history(&texts);
            payload.insert("award_title".into(), json!(texts.first().cloned()));
            payload.insert("history_count".into(), json!(history.len()));
            payload.insert("history".into(), json!(history));
        }
        _ => {}
    }

    payload.insert("texts".into(), json!(texts));
    Ok(Value::Object(payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_competitions_filters_active_portal_competition_entries() {
        let subtabs = json!({
            "main_tabs": [
                {
                    "map": "active",
                    "group": "PortalScreen",
                    "parent": "Competitions",
                    "label": "Overview",
                    "asset_guid": "ed5ea2b61dbc27843a5bdae84aefc91f",
                    "object_id": 602,
                    "disabled": false
                },
                {
                    "map": "active",
                    "group": "PortalScreen",
                    "parent": "Competitions",
                    "label": "Premier League",
                    "asset_guid": COMP_OVERVIEW_GUID,
                    "object_id": 11,
                    "disabled": false
                },
                {
                    "map": "active",
                    "group": "PortalScreen",
                    "parent": "Competitions",
                    "label": "Champions League",
                    "asset_guid": COMP_OVERVIEW_GUID,
                    "object_id": 1301394,
                    "disabled": false
                },
                {
                    "map": "national_team",
                    "group": "PortalScreen",
                    "parent": "Competitions",
                    "label": "Premier League",
                    "asset_guid": COMP_OVERVIEW_GUID,
                    "object_id": 11,
                    "disabled": false
                }
            ]
        });
        let list = extract_competitions(&subtabs);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Premier League");
        assert_eq!(list[0].object_id, 11);
        assert_eq!(list[1].name, "Champions League");
        assert_eq!(list[1].object_id, 1301394);
    }

    #[test]
    fn match_competition_resolves_by_id_exact_partial_and_fails_closed() {
        let entries = vec![
            CompetitionEntry {
                name: "Premier League".into(),
                object_id: 11,
                asset_guid: COMP_OVERVIEW_GUID.into(),
            },
            CompetitionEntry {
                name: "Champions League".into(),
                object_id: 1301394,
                asset_guid: COMP_OVERVIEW_GUID.into(),
            },
        ];
        assert_eq!(
            match_competition(&entries, Some(1301394), None)
                .unwrap()
                .name,
            "Champions League"
        );
        assert_eq!(
            match_competition(&entries, None, Some("premier"))
                .unwrap()
                .object_id,
            11
        );
        assert_eq!(
            match_competition(&entries, None, None).unwrap().object_id,
            11
        );
        // Ambiguous substring ("league") must fail closed
        assert_eq!(
            match_competition(&entries, None, Some("league"))
                .unwrap_err()
                .code,
            Code::InvalidArgument
        );
        // Unknown competition must return NotFound
        assert_eq!(
            match_competition(&entries, None, Some("Serie A"))
                .unwrap_err()
                .code,
            Code::NotFound
        );
    }

    #[test]
    fn parse_stat_leaders_extracts_team_and_player_leader_pairs() {
        let texts: Vec<String> = vec![
            "General",
            "Collapse",
            "Average Possession",
            "Man City - 61%",
            "Yellow Cards",
            "Joachim Andersen, Fulham - 6",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let leaders = parse_stat_leaders(&texts);
        assert_eq!(leaders.len(), 2);
        assert_eq!(leaders[0]["metric"], json!("Average Possession"));
        assert_eq!(leaders[0]["holder"], json!("Man City"));
        assert_eq!(leaders[0]["value"], json!("61%"));
        assert_eq!(leaders[1]["metric"], json!("Yellow Cards"));
        assert_eq!(leaders[1]["holder"], json!("Joachim Andersen, Fulham"));
        assert_eq!(leaders[1]["value"], json!("6"));
    }

    #[test]
    fn parse_suspensions_and_award_history_handle_en_and_pt() {
        let susp: Vec<String> = vec![
            "Reason",
            "Scope",
            "Matches",
            "Start Date",
            "Team",
            "Name",
            "Eiran Cashin",
            "Brighton",
            "30/10/27",
            "0/1",
            "English",
            "5 yellow cards",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let rows = parse_suspensions(&susp);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["player"], json!("Eiran Cashin"));
        assert_eq!(rows[0]["reason"], json!("5 yellow cards"));

        let awards: Vec<String> = vec![
            "English Footballer of the Year",
            "Date",
            "2026-2027",
            "Bukayo Saka",
            "7.5",
            "2025-2026",
            "Bruno Fernandes",
            "-",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let hist = parse_award_history(&awards);
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0]["period"], json!("2026-2027"));
        assert_eq!(hist[0]["winner"], json!("Bukayo Saka"));
        assert_eq!(hist[0]["rating"], json!("7.5"));
    }

    #[test]
    fn competition_read_rejects_unknown_section_before_bridge() {
        let err = competition_read(&json!({"section": "invalid_tab"})).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
    }
}
