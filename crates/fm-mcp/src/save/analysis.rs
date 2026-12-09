//! Save-backed analysis tools (#53): competition stat rankings and per-match player/sub depth.
//!
//! Both tools are **fog-of-war safe**: they return only public match/season statistics and public
//! bio fields (name, club, age, natural positions) — never current or potential ability.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde_json::{Value, json};

use crate::reply::{Backend, Code, ToolError};
use crate::save::club::{belongs_to, club, open};
use crate::save::saves::save_failed;
use crate::save::squad::Line;

/// Canonical season stat aliases accepted by `save_competition_rankings`.
fn canonical_stat(raw: &str) -> &str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "rating" | "avg_rating" | "average_rating" => "average_rating",
        "xg" | "expected_goals" => "expected_goals",
        "xg_per_90" | "xg90" | "expected_goals_per_90" => "expected_goals_per_90",
        "npxg" | "non_penalty_expected_goals" => "non_penalty_expected_goals",
        "npxg_per_90" | "npxg90" | "non_penalty_expected_goals_per_90" => {
            "non_penalty_expected_goals_per_90"
        }
        "xa" | "expected_assists" => "expected_assists",
        "xa_per_90" | "xa90" | "expected_assists_per_90" => "expected_assists_per_90",
        "xg_prevented" | "expected_goals_prevented" => "expected_goals_prevented",
        "xg_prevented_per_90" | "expected_goals_prevented_per_90" => {
            "expected_goals_prevented_per_90"
        }
        "tackles" | "tackles_won" | "tackles_completed" => "tackles_completed",
        "tackles_per_90" | "tackles_completed_per_90" => "tackles_completed_per_90",
        "key_passes" => "key_passes",
        "key_passes_per_90" => "key_passes_per_90",
        "progressive_passes" => "progressive_passes",
        "progressive_passes_per_90" => "progressive_passes_per_90",
        "interceptions" => "interceptions",
        "interceptions_per_90" => "interceptions_per_90",
        "dribbles" => "dribbles",
        "dribbles_per_90" => "dribbles_per_90",
        "chances_created" | "big_chances" | "clear_cut_chances_created" => {
            "clear_cut_chances_created"
        }
        "passes" | "passes_completed" => "passes_completed",
        "pass_pct" | "pass_completion_percent" => "pass_completion_percent",
        "tackle_pct" | "tackle_completion_percent" => "tackle_completion_percent",
        "headers_pct" | "headers_won_percent" => "headers_won_percent",
        "save_pct" | "save_percent" => "save_percent",
        _ => raw.trim(),
    }
}

/// Public player bio fields needed for rankings (strictly no ability or hidden attributes).
#[derive(Clone, Debug)]
struct PublicPlayer {
    name: String,
    age: Option<u32>,
    positions: Vec<String>,
}

fn position_matches(positions: &[String], filter: &str) -> bool {
    let want = filter.trim().to_ascii_uppercase();
    if want.is_empty() {
        return true;
    }
    if matches!(want.as_str(), "GK" | "DEF" | "MID" | "ATT") {
        return positions.iter().any(|pos| {
            let line = match pos.to_ascii_uppercase().as_str() {
                "GK" => Line::Goalkeeper,
                "SW" | "DL" | "DC" | "DR" | "WBL" | "WBR" | "D" | "WB" => Line::Defence,
                "DM" | "ML" | "MC" | "MR" | "M" => Line::Midfield,
                "AML" | "AMC" | "AMR" | "AM" | "ST" | "STC" | "STCR" | "STCL" | "F" => Line::Attack,
                _ => Line::Unknown,
            };
            line.name() == want
        });
    }
    positions
        .iter()
        .any(|pos| pos.eq_ignore_ascii_case(&want) || pos.to_ascii_uppercase().contains(&want))
}

fn table_rows(save: &fm_core::SaveFile, name: &str) -> Result<Vec<Value>, ToolError> {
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

/// Parameters for `save_competition_rankings`.
pub struct RankingsQuery<'a> {
    pub competition_id: Option<u64>,
    pub club: Option<&'a str>,
    pub club_only: bool,
    pub kind: &'a str,
    pub stat: &'a str,
    pub per_90: bool,
    pub position: Option<&'a str>,
    pub min_age: Option<u32>,
    pub max_age: Option<u32>,
    pub min_minutes: u64,
    pub limit: usize,
}

fn competition_name_map(save: &fm_core::SaveFile) -> HashMap<u64, String> {
    table_rows(save, "competitions")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            let id = row.get("id").and_then(Value::as_u64)?;
            let name = row.get("name").and_then(Value::as_str)?;
            Some((id, name.to_string()))
        })
        .collect()
}

/// Extract numeric value for `stat` from one `player-season-stats` row, respecting `per_90`.
fn stat_value(row: &Value, stat: &str, per_90: bool) -> Option<(f64, Option<f64>)> {
    let minutes = row.get("minutes").and_then(Value::as_f64).unwrap_or(0.0);
    let direct = row.get(stat).and_then(Value::as_f64);
    let per90_key = if stat.ends_with("_per_90") || stat.ends_with("_percent") {
        None
    } else {
        Some(format!("{stat}_per_90"))
    };
    let derived_per_90 = per90_key
        .as_deref()
        .and_then(|k| row.get(k).and_then(Value::as_f64))
        .or_else(|| {
            if stat.ends_with("_per_90") {
                direct
            } else if stat == "average_rating" || stat.ends_with("_percent") || minutes <= 0.0 {
                None
            } else {
                direct.map(|v| (v * 90.0 / minutes * 100.0).round() / 100.0)
            }
        });

    if per_90 {
        let primary = derived_per_90?;
        Some((primary, Some(primary)))
    } else {
        let primary = direct?;
        Some((primary, derived_per_90))
    }
}

/// `save_competition_rankings`: rank players in a league (or club) by any season stat.
pub fn competition_rankings_json(
    path: &Path,
    query: &RankingsQuery<'_>,
) -> Result<Value, ToolError> {
    let save = open(path)?;
    let info = save.info();
    let game_date = info.game_date.map(|d| d.to_string());

    let league_tables = table_rows(&save, "league-tables")?;
    let comp_names = competition_name_map(&save);

    // Resolve target club UID (optional or managed club) and target competition clubs.
    let (anchor_club_name, anchor_club_uid) =
        if query.competition_id.is_none() || query.club.is_some() {
            let (name, uid) = club(&save, query.club)?;
            (Some(name), uid)
        } else {
            (None, None)
        };

    // Match league-table group by explicit competition_id or by anchor club membership.
    let mut target_teams: HashSet<u64> = HashSet::new();
    let mut target_clubs: HashSet<u64> = HashSet::new();
    let mut resolved_competition_id = query.competition_id;
    let mut competition_club_count = 0usize;
    let mut club_competitions: Vec<Value> = Vec::new();

    if query.club_only {
        // Without a uid the filter below would keep every player in the world.
        let uid = anchor_club_uid.ok_or_else(|| {
            ToolError::invalid(
                format!(
                    "club_only needs a club this save can identify; {:?} has no uid",
                    anchor_club_name.as_deref().unwrap_or_default()
                ),
                "Pass club as the club's uid from save_squad_list, or as its name.",
            )
        })?;
        target_clubs.insert(u64::from(uid));
        competition_club_count = 1;
    } else {
        let matching_groups: Vec<(&Value, &Value)> = league_tables
            .iter()
            .filter_map(|g| {
                let row = g.get("rows")?.as_array()?.iter().find(|r| {
                    anchor_club_uid.is_some_and(|uid| {
                        r.get("club_uid").and_then(Value::as_u64) == Some(u64::from(uid))
                    }) || anchor_club_name.as_deref().is_some_and(|name| {
                        r.get("club_name")
                            .and_then(Value::as_str)
                            .is_some_and(|c| c.eq_ignore_ascii_case(name))
                    })
                })?;
                Some((g, row))
            })
            .collect();
        for (g, r) in &matching_groups {
            let cid = g.get("competition_id").and_then(Value::as_u64);
            club_competitions.push(json!({
                "competition_id": cid,
                "name": cid.and_then(|id| comp_names.get(&id)),
                "team_slot": r.get("team_slot"),
                "club_count": g.get("club_count"),
                "played": r.get("played"),
            }));
        }

        let chosen_group = if let Some(cid) = query.competition_id {
            league_tables
                .iter()
                .find(|g| g.get("competition_id").and_then(Value::as_u64) == Some(cid))
        } else {
            // Prefer first-team (team_slot == 0) domestic leagues (8..=26 clubs) over youth/B
            // leagues (team_slot > 0) and 36-club continental league phases.
            matching_groups
                .iter()
                .max_by_key(|(g, r)| {
                    let is_first_team =
                        u8::from(r.get("team_slot").and_then(Value::as_u64) == Some(0));
                    let clubs_n = g.get("rows").and_then(Value::as_array).map_or(0, Vec::len);
                    let domestic_sized = u8::from((8..=26).contains(&clubs_n));
                    let played = r.get("played").and_then(Value::as_u64).unwrap_or(0);
                    (is_first_team, domestic_sized, played, clubs_n)
                })
                .map(|(g, _)| *g)
        };

        if let Some(group) = chosen_group {
            resolved_competition_id = group
                .get("competition_id")
                .and_then(Value::as_u64)
                .or(resolved_competition_id);
            if let Some(rows) = group.get("rows").and_then(Value::as_array) {
                for r in rows {
                    if let Some(tid) = r.get("team_id").and_then(Value::as_u64) {
                        target_teams.insert(tid);
                    }
                    if let Some(uid) = r.get("club_uid").and_then(Value::as_u64) {
                        target_clubs.insert(uid);
                    }
                }
                competition_club_count = target_teams.len().max(target_clubs.len());
            }
        } else if let Some(cid) = query.competition_id {
            let available: Vec<Value> = league_tables
                .iter()
                .filter_map(|g| {
                    let id = g.get("competition_id").and_then(Value::as_u64)?;
                    let clubs: Vec<String> = g
                        .get("rows")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .take(3)
                        .filter_map(|r| {
                            r.get("club_name")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        })
                        .collect();
                    Some(json!({
                        "competition_id": id,
                        "name": comp_names.get(&id),
                        "club_count": g.get("club_count"),
                        "sample_clubs": clubs,
                    }))
                })
                .take(25)
                .collect();
            return Err(ToolError::new(
                Code::NotFound,
                Backend::SaveReader,
                format!("no league table found for competition_id {cid}"),
                "Pick a competition_id from available_competitions, or omit competition_id to rank the managed club's league.",
            )
            .with_details(json!({ "available_competitions": available })));
        } else {
            // No league table holds the club: ranking every player in the save instead would
            // answer a question nobody asked.
            let club_name = anchor_club_name.as_deref().unwrap_or_default();
            return Err(ToolError::new(
                Code::NotFound,
                Backend::SaveReader,
                format!("no league table in this save holds {club_name}"),
                "Pass club_only: true to rank the club's own players, or a competition_id to rank \
                 a league; the save loads league tables only for the leagues it runs.",
            )
            .with_details(json!({ "club": club_name, "club_uid": anchor_club_uid })));
        }
    }

    let stat = canonical_stat(query.stat);
    let season_rows = table_rows(&save, "player-season-stats")?;

    // Discover valid numeric stat keys from the first matching row so unknown stats fail helpfully.
    let mut valid_keys: Vec<String> = season_rows
        .first()
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter(|(k, v)| {
                    !matches!(
                        k.as_str(),
                        "player_uid" | "team_id" | "club_uid" | "team_slot" | "season_year"
                    ) && (v.is_number() || v.is_null())
                })
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();
    valid_keys.sort();
    if !valid_keys.is_empty() && !valid_keys.iter().any(|k| k == stat) {
        return Err(ToolError::invalid(
            format!("unknown season stat {stat:?}"),
            "Pass one of the listed season stat names (aliases like xg, xg_per_90, xa, npxg, tackles, key_passes, rating are also accepted).",
        )
        .with_details(json!({ "available_stats": valid_keys })));
    }

    // Build public-only player bio map (NO ability fields read or stored).
    let mut bios: HashMap<u32, PublicPlayer> = HashMap::new();
    let players = fm_core::players::read_table(save.container(), info).map_err(save_failed)?;
    for p in players.players {
        bios.insert(
            p.uid,
            PublicPlayer {
                name: p.name.unwrap_or_else(|| format!("player {}", p.uid)),
                age: p.age.map(u32::from),
                positions: p
                    .natural_positions
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
            },
        );
    }

    let mut ranked: Vec<(f64, u64, Value)> = Vec::new();
    for row in &season_rows {
        if row.get("kind").and_then(Value::as_str) != Some(query.kind) {
            continue;
        }
        let team_id = row.get("team_id").and_then(Value::as_u64);
        let club_uid = row.get("club_uid").and_then(Value::as_u64);
        if !target_teams.is_empty() {
            if !team_id.is_some_and(|tid| target_teams.contains(&tid)) {
                continue;
            }
        } else if !target_clubs.is_empty()
            && !club_uid.is_some_and(|uid| target_clubs.contains(&uid))
        {
            continue;
        }
        let minutes = row.get("minutes").and_then(Value::as_u64).unwrap_or(0);
        if minutes < query.min_minutes {
            continue;
        }
        let Some(player_uid) = row
            .get("player_uid")
            .and_then(Value::as_u64)
            .and_then(|u| u32::try_from(u).ok())
        else {
            continue;
        };
        let bio = bios.get(&player_uid);
        let age = bio.and_then(|b| b.age);
        if let Some(min_age) = query.min_age
            && age.is_none_or(|a| a < min_age)
        {
            continue;
        }
        if let Some(max_age) = query.max_age
            && age.is_none_or(|a| a > max_age)
        {
            continue;
        }
        let positions = bio.map(|b| b.positions.as_slice()).unwrap_or(&[]);
        if let Some(pos_filter) = query.position
            && !position_matches(positions, pos_filter)
        {
            continue;
        }
        let Some((val, per90_val)) = stat_value(row, stat, query.per_90) else {
            continue;
        };
        let name = row
            .get("player_name")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| bio.map(|b| b.name.clone()))
            .unwrap_or_else(|| format!("player {player_uid}"));

        ranked.push((
            val,
            minutes,
            json!({
                "player_uid": player_uid,
                "name": name,
                "club_uid": club_uid,
                "club_name": row.get("club_name"),
                "age": age,
                "positions": positions,
                "minutes": minutes,
                "starts": row.get("starts"),
                "substitute_appearances": row.get("substitute_appearances"),
                "average_rating": row.get("average_rating"),
                "stat_value": val,
                "stat_per_90": per90_val,
                "goals": row.get("goals"),
                "assists": row.get("assists"),
                "expected_goals": row.get("expected_goals"),
                "expected_assists": row.get("expected_assists"),
            }),
        ));
    }

    // Sort descending by stat value, tie-break by minutes descending.
    ranked.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.1.cmp(&a.1))
    });

    let total_matching = ranked.len();
    let rankings: Vec<Value> = ranked
        .into_iter()
        .take(query.limit)
        .enumerate()
        .map(|(i, (_, _, mut entry))| {
            if let Some(obj) = entry.as_object_mut() {
                obj.insert("rank".into(), json!(i + 1));
            }
            entry
        })
        .collect();

    let competition_name = resolved_competition_id.and_then(|id| comp_names.get(&id).cloned());

    Ok(json!({
        "save": path.display().to_string(),
        "game_date": game_date,
        "fog_of_war_safe": true,
        "competition_id": resolved_competition_id,
        "competition_name": competition_name,
        "club_count": competition_club_count,
        "club_competitions": club_competitions,
        "kind": query.kind,
        "stat": stat,
        "per_90": query.per_90,
        "filters": {
            "club": query.club,
            "club_only": query.club_only,
            "position": query.position,
            "min_age": query.min_age,
            "max_age": query.max_age,
            "min_minutes": query.min_minutes,
        },
        "total_matching": total_matching,
        "returned": rankings.len(),
        "rankings": rankings,
    }))
}

/// Parameters for `save_match_depth_read`.
pub struct MatchDepthQuery<'a> {
    pub club: Option<&'a str>,
    pub date: Option<&'a str>,
    pub opponent: Option<&'a str>,
    pub competition_id: Option<u64>,
    pub limit: usize,
}

/// `save_match_depth_read`: per-player position, role code, minutes, stats and substitutions with
/// minute from the save's `player-match-stats` joined with `fixtures`.
pub fn match_depth_json(path: &Path, query: &MatchDepthQuery<'_>) -> Result<Value, ToolError> {
    let save = open(path)?;
    let info = save.info();
    let game_date = info.game_date.map(|d| d.to_string());
    let (club_name, club_uid) = club(&save, query.club)?;

    // Build set of player UIDs belonging to the target club so we only include that club's squad.
    let players = fm_core::players::read_table(save.container(), info).map_err(save_failed)?;
    let club_player_uids: HashSet<u64> = players
        .players
        .iter()
        .filter(|p| {
            club_uid.is_some_and(|uid| p.club_uid == Some(uid))
                || p.club_name
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(&club_name))
        })
        .map(|p| u64::from(p.uid))
        .collect();

    let match_rows = table_rows(&save, "player-match-stats")?;
    let fixtures = table_rows(&save, "fixtures")?;
    let comp_names = competition_name_map(&save);

    // Group player match rows by (date, competition_id, opponent_club_uid).
    type MatchKey = (String, u64, u64);
    let mut grouped: BTreeMap<MatchKey, Vec<Value>> = BTreeMap::new();
    for row in match_rows {
        let Some(puid) = row.get("player_uid").and_then(Value::as_u64) else {
            continue;
        };
        if !club_player_uids.is_empty() && !club_player_uids.contains(&puid) {
            continue;
        }
        let Some(date) = row.get("date").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if let Some(want_date) = query.date
            && date != want_date
        {
            continue;
        }
        let comp_id = row
            .get("competition_id")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if let Some(want_comp) = query.competition_id
            && comp_id != want_comp
        {
            continue;
        }
        let opp_name = row
            .get("opponent_club_name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if let Some(want_opp) = query.opponent
            && !opp_name
                .to_ascii_lowercase()
                .contains(&want_opp.to_ascii_lowercase())
        {
            continue;
        }
        let opp_uid = row
            .get("opponent_club_uid")
            .and_then(Value::as_u64)
            .or_else(|| row.get("opponent_team_id").and_then(Value::as_u64))
            .unwrap_or(0);
        grouped
            .entry((date, comp_id, opp_uid))
            .or_default()
            .push(row);
    }

    // Build newest-first matches.
    let mut matches: Vec<Value> = Vec::new();
    for ((date, comp_id, opp_uid), rows) in grouped.into_iter().rev().take(query.limit) {
        let fixture = fixtures.iter().find(|f| {
            f.get("date").and_then(Value::as_str) == Some(date.as_str())
                && (belongs_to(f, "home_club_name", "home_club_uid", &club_name, club_uid)
                    || belongs_to(f, "away_club_name", "away_club_uid", &club_name, club_uid))
        });

        // Estimate full match length (90 or 120 if extra time) from the highest minutes played.
        let max_minutes = rows
            .iter()
            .filter_map(|r| r.get("minutes").and_then(Value::as_u64))
            .max()
            .unwrap_or(90);
        let full_length = if max_minutes > 95 { 120 } else { 90 };

        let opp_name = rows
            .first()
            .and_then(|r| r.get("opponent_club_name").and_then(Value::as_str))
            .map(str::to_string);

        let mut player_entries: Vec<(bool, u64, Value)> = Vec::new();
        let mut subs: Vec<(u64, Value)> = Vec::new();

        for r in &rows {
            let puid = r.get("player_uid").and_then(Value::as_u64).unwrap_or(0);
            let pname = r.get("player_name").and_then(Value::as_str).unwrap_or("?");
            let minutes = r.get("minutes").and_then(Value::as_u64).unwrap_or(0);
            let left_at = r.get("left_at_minute").and_then(Value::as_u64);
            let pos = r.get("position").and_then(Value::as_str);
            let role_code = r
                .get("unknown")
                .and_then(|u| u.get("role_code"))
                .and_then(Value::as_u64);

            // Starter inference: played the full match, or left at a recorded minute roughly equal
            // to minutes played (subbed off); otherwise came on as a substitute around
            // (full_length - minutes) (or left_at - minutes if subbed on then off).
            let (starter, entered_at) = match left_at {
                Some(off_min) => {
                    if minutes + 2 >= off_min {
                        (true, Some(0u64))
                    } else {
                        (false, Some(off_min.saturating_sub(minutes)))
                    }
                }
                None => {
                    if minutes + 2 >= full_length {
                        (true, Some(0u64))
                    } else if minutes > 0 {
                        (false, Some(full_length.saturating_sub(minutes)))
                    } else {
                        (false, None)
                    }
                }
            };

            if let Some(off_min) = left_at {
                subs.push((
                    off_min,
                    json!({
                        "direction": "off",
                        "minute": off_min,
                        "player_uid": puid,
                        "name": pname,
                        "position": pos,
                        "minutes_played": minutes,
                    }),
                ));
            }
            if !starter
                && let Some(on_min) = entered_at
                && on_min > 0
            {
                subs.push((
                    on_min,
                    json!({
                        "direction": "on",
                        "minute": on_min,
                        "player_uid": puid,
                        "name": pname,
                        "position": pos,
                        "minutes_played": minutes,
                        "inferred_minute": true,
                    }),
                ));
            }

            let passes_att = r.get("passes_attempted").and_then(Value::as_u64);
            let passes_cmp = r.get("passes_completed").and_then(Value::as_u64);
            let pass_pct = match (passes_cmp, passes_att) {
                (Some(c), Some(a)) if a > 0 => {
                    Some(((c as f64 / a as f64) * 1000.0).round() / 10.0)
                }
                _ => None,
            };

            player_entries.push((
                starter,
                minutes,
                json!({
                    "player_uid": puid,
                    "name": pname,
                    "position": pos,
                    "position_code": r.get("position_code"),
                    "role_code": role_code,
                    "starter": starter,
                    "minutes": minutes,
                    "entered_at_minute": entered_at,
                    "left_at_minute": left_at,
                    "goals": r.get("goals"),
                    "assists": r.get("assists"),
                    "rating": r.get("rating"),
                    "passes_completed": passes_cmp,
                    "passes_attempted": passes_att,
                    "pass_completion_percent": pass_pct,
                }),
            ));
        }

        // Starters first, then highest minutes.
        player_entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        subs.sort_by_key(|(min, _)| *min);

        let players_json: Vec<Value> = player_entries.into_iter().map(|(_, _, v)| v).collect();
        let subs_json: Vec<Value> = subs.into_iter().map(|(_, v)| v).collect();

        let (home, away, home_goals, away_goals, venue, round) = if let Some(f) = fixture {
            let is_home = belongs_to(f, "home_club_name", "home_club_uid", &club_name, club_uid);
            (
                f.get("home_club_name").cloned(),
                f.get("away_club_name").cloned(),
                f.get("home_goals").cloned(),
                f.get("away_goals").cloned(),
                Some(if is_home { "home" } else { "away" }),
                f.get("round").cloned(),
            )
        } else {
            (None, None, None, None, None, None)
        };

        matches.push(json!({
            "date": date,
            "competition_id": comp_id,
            "competition_name": comp_names.get(&comp_id),
            "opponent_club_uid": opp_uid,
            "opponent": opp_name,
            "venue": venue,
            "home": home,
            "away": away,
            "home_goals": home_goals,
            "away_goals": away_goals,
            "round": round,
            "players_count": players_json.len(),
            "players": players_json,
            "substitutions": subs_json,
        }));
    }

    Ok(json!({
        "save": path.display().to_string(),
        "game_date": game_date,
        "fog_of_war_safe": true,
        "club": club_name,
        "club_uid": club_uid,
        "returned": matches.len(),
        "matches": matches,
        "note": "Save match histories store position, role_code, minutes, left_at_minute, goals, assists, rating and passes per player. Sub-on minutes are inferred from match length minus minutes played; for live xG and shots per match use game_match_report_read or game_data_hub_read.",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_stat_resolves_common_aliases() {
        assert_eq!(canonical_stat("xg"), "expected_goals");
        assert_eq!(canonical_stat("xg_per_90"), "expected_goals_per_90");
        assert_eq!(canonical_stat("xA"), "expected_assists");
        assert_eq!(canonical_stat("tackles"), "tackles_completed");
        assert_eq!(canonical_stat("rating"), "average_rating");
        assert_eq!(canonical_stat("key_passes"), "key_passes");
    }

    #[test]
    fn position_filter_matches_exact_positions_and_lines() {
        let cb = vec!["DC".to_string()];
        let st = vec!["ST".to_string(), "AMR".to_string()];
        assert!(position_matches(&cb, "DC"));
        assert!(position_matches(&cb, "DEF"));
        assert!(!position_matches(&cb, "MID"));
        assert!(position_matches(&st, "ATT"));
        assert!(position_matches(&st, "ST"));
        assert!(!position_matches(&st, "GK"));
    }

    #[test]
    fn stat_value_reads_raw_and_per_90_rates() {
        let row = json!({
            "minutes": 900,
            "expected_goals": 4.5,
            "expected_goals_per_90": 0.45,
            "key_passes": 18,
            "average_rating": 7.25,
        });
        assert_eq!(
            stat_value(&row, "expected_goals", false),
            Some((4.5, Some(0.45)))
        );
        assert_eq!(
            stat_value(&row, "expected_goals", true),
            Some((0.45, Some(0.45)))
        );
        assert_eq!(stat_value(&row, "key_passes", true), Some((1.8, Some(1.8))));
        assert_eq!(
            stat_value(&row, "average_rating", false),
            Some((7.25, None))
        );
    }
}
