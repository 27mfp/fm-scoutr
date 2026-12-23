//! Windowed Rust-side player filtering/sorting, single-row profile decompression, notes,
//! shortlist, saved filters, CSV export, and verified save-copy player editing.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use chrono::{Months, NaiveDate};
use fm_core::patch::{self, Field};
use fm_store::filters::{CSV_HEADER, csv_line, fold};
use fm_store::notes::{self, NoteKind};
use fm_store::saved_filters::{self, SavedFilter};
use fm_store::shortlist;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};

use crate::domain::{labels, nations, player_edit, player_profile, tactical_ai};
use crate::dto::{
    AttributeGroupDto, AttributeItemDto, EditOutcomeDto, FieldEditDto, KeyValueDto,
    PlayerProfileDto, PlayerSummaryDto, PlayersQueryReq, PlayersQueryRes, PositionFamiliarityDto,
    ProgressionPointDto, RadarScoresDto, RoleRatingDto, SavedFilterDto, SeasonHistoryDto,
};
use crate::state::{ActivePlayersSnapshot, AppState};

const MAX_PAGE_LIMIT: usize = 500;
const DEFAULT_PAGE_LIMIT: usize = 100;
const MAX_FTS_MATCHES: u32 = 200_000;

type FilteredPlayers = (Vec<usize>, Option<HashMap<i64, f64>>);

fn filter_and_sort_indices(
    state: &AppState,
    snap: &ActivePlayersSnapshot,
    req: &PlayersQueryReq,
    shortlist_set: &HashSet<i64>,
) -> Result<FilteredPlayers, String> {
    let fts_matches: Option<HashSet<i64>> = if !req.search.trim().is_empty() {
        let cat = state.open_catalog_ro()?;
        let uids = cat
            .search_players(snap.save_id, req.search.trim(), MAX_FTS_MATCHES)
            .map_err(|e| e.to_string())?;
        Some(uids.into_iter().collect())
    } else {
        None
    };

    if fts_matches.as_ref().is_some_and(HashSet::is_empty) {
        return Ok((Vec::new(), None));
    }

    let managed_uid = snap.managed_club.as_ref().map(|(u, _)| *u);
    if req.my_club_only && managed_uid.is_none() {
        return Ok((Vec::new(), None));
    }

    let club_folded = fold(req.club.trim());
    let pos_folded = fold(req.position.trim());
    let nation_folded = fold(req.nationality.trim());
    let has_club = !club_folded.is_empty();
    let has_pos = !pos_folded.is_empty();
    let has_nation = !nation_folded.is_empty();

    let expiry_cutoff: Option<(String, String)> = req.expiring_months.and_then(|months| {
        let today = snap
            .game_date
            .as_deref()
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())?;
        let dl = today.checked_add_months(Months::new(months))?;
        Some((
            today.format("%Y-%m-%d").to_string(),
            dl.format("%Y-%m-%d").to_string(),
        ))
    });

    let mut indices: Vec<usize> = Vec::with_capacity(snap.players.len().min(4096));
    for (idx, pv) in snap.players.iter().enumerate() {
        let row = &pv.row;
        if req.my_club_only && row.club_uid != managed_uid {
            continue;
        }
        if req.free_agents_only && row.club_uid.is_some() {
            continue;
        }
        if req.shortlist_only && !shortlist_set.contains(&row.uid) {
            continue;
        }
        if req.same_gender_only
            && let (Some(want), Some(actual)) = (snap.managed_club_gender, row.club_gender)
            && actual != want
        {
            continue;
        }
        if req.wonderkids_only {
            let young = row.age.is_some_and(|a| a <= 21);
            let high_pa = row.potential_ability.is_some_and(|p| p >= 150);
            if !(young && high_pa) {
                continue;
            }
        }
        if req.min_ca.is_some_and(|m| row.current_ability < m)
            || req.max_ca.is_some_and(|m| row.current_ability > m)
        {
            continue;
        }
        if req.min_pa.is_some() || req.max_pa.is_some() {
            let Some(pa) = row.potential_ability else {
                continue;
            };
            if req.min_pa.is_some_and(|m| pa < m) || req.max_pa.is_some_and(|m| pa > m) {
                continue;
            }
        }
        if req.min_age.is_some() || req.max_age.is_some() {
            let Some(age) = row.age else { continue };
            if req.min_age.is_some_and(|m| age < m) || req.max_age.is_some_and(|m| age > m) {
                continue;
            }
        }
        if let Some(max_w) = req.max_wage {
            let Some(w) = row.wage else { continue };
            if w > max_w {
                continue;
            }
        }
        if let Some(max_v) = req.max_value {
            let Some(v) = row.transfer_value else {
                continue;
            };
            if v > max_v {
                continue;
            }
        }
        if let Some((ref start, ref end)) = expiry_cutoff {
            let Some(ce) = row.contract_end.as_deref() else {
                continue;
            };
            if ce < start.as_str() || ce > end.as_str() {
                continue;
            }
        }
        if has_pos
            && !row
                .positions
                .iter()
                .any(|p| p.to_ascii_lowercase().starts_with(&pos_folded))
        {
            continue;
        }
        if let Some(ref matched) = fts_matches
            && !matched.contains(&row.uid)
        {
            continue;
        }
        if has_club && !pv.club_key.contains(&club_folded) {
            continue;
        }
        if has_nation {
            let nation_name = row
                .nation_id
                .and_then(|id| snap.nations.get(&id))
                .map(String::as_str)
                .unwrap_or("");
            if !fold(nation_name).contains(&nation_folded) {
                continue;
            }
        }
        indices.push(idx);
    }

    // Optional role suitability filter / sort (computed lazily and cached per role code).
    let role_scores_map: Option<HashMap<i64, f64>> = if let Some(ref code) = req.role_code
        && !code.trim().is_empty()
    {
        let role_key = code.trim().to_ascii_uppercase();
        let mut cache = snap.role_scores.lock().unwrap_or_else(|e| e.into_inner());
        let entry = cache.entry(role_key.clone()).or_default();
        let missing: Vec<(usize, i64)> = indices
            .iter()
            .filter_map(|&i| {
                let uid = snap.players[i].row.uid;
                (!entry.contains_key(&uid)).then_some((i, uid))
            })
            .collect();
        if !missing.is_empty() {
            let cat = state.open_catalog_ro()?;
            // Cap lazy role scoring per query to keep response instant even on unfiltered 100k DBs.
            for (ord, uid) in missing.into_iter().take(2_500) {
                if let Ok(Some(json)) = cat.player_profile(snap.save_id, ord as i64, uid)
                    && let Some(score) = tactical_ai::score_role_for_json(&json, &role_key)
                {
                    entry.insert(uid, score);
                }
            }
        }
        let cloned = entry.clone();
        if let Some(min_s) = req.min_role_score {
            indices.retain(|&i| {
                cloned
                    .get(&snap.players[i].row.uid)
                    .is_some_and(|&s| s >= min_s)
            });
        }
        Some(cloned)
    } else {
        None
    };

    // Rust-side sorting.
    let sort_key = req.sort_by.as_deref().unwrap_or("ca");
    let desc = !req
        .sort_dir
        .as_deref()
        .is_some_and(|d| d.eq_ignore_ascii_case("asc"));
    let players = &snap.players;
    let nations_map = &snap.nations;

    indices.sort_by(|&a, &b| {
        let (pa, pb) = (&players[a], &players[b]);
        let (ra, rb) = (&pa.row, &pb.row);
        let ord = match sort_key {
            "name" => pa.name_key.cmp(&pb.name_key),
            "club" => pa.club_key.cmp(&pb.club_key),
            "position" => ra.position().cmp(rb.position()),
            "nation" => {
                let na = ra
                    .nation_id
                    .and_then(|id| nations_map.get(&id))
                    .map(String::as_str)
                    .unwrap_or("");
                let nb = rb
                    .nation_id
                    .and_then(|id| nations_map.get(&id))
                    .map(String::as_str)
                    .unwrap_or("");
                na.cmp(nb)
            }
            "age" => ra.age.cmp(&rb.age),
            "pa" | "potentialAbility" => ra.potential_ability.cmp(&rb.potential_ability),
            "wage" => ra.wage.cmp(&rb.wage),
            "value" | "transferValue" => ra.transfer_value.cmp(&rb.transfer_value),
            "contractEnd" => ra.contract_end.cmp(&rb.contract_end),
            "roleScore" => {
                let sa = role_scores_map
                    .as_ref()
                    .and_then(|m| m.get(&ra.uid))
                    .copied()
                    .unwrap_or(-1.0);
                let sb = role_scores_map
                    .as_ref()
                    .and_then(|m| m.get(&rb.uid))
                    .copied()
                    .unwrap_or(-1.0);
                sa.total_cmp(&sb)
            }
            _ => ra.current_ability.cmp(&rb.current_ability),
        };
        let directed = if desc { ord.reverse() } else { ord };
        directed.then_with(|| pa.name_key.cmp(&pb.name_key))
    });

    Ok((indices, role_scores_map))
}

#[tauri::command]
pub async fn players_query(
    app: AppHandle,
    req: PlayersQueryReq,
) -> Result<PlayersQueryRes, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        players_query_sync(&state, req)
    })
    .await
    .map_err(|e| format!("players query task failed: {e}"))?
}

fn players_query_sync(state: &AppState, req: PlayersQueryReq) -> Result<PlayersQueryRes, String> {
    let snap = state.ensure_players_snapshot(req.save_id)?;
    let sl = shortlist::load_from(&shortlist::data_path());
    let shortlist_set = sl.players(&snap.career);
    let notes_store = notes::load_from(&notes::data_path());

    let (indices, role_scores_map) = filter_and_sort_indices(state, &snap, &req, &shortlist_set)?;
    let total = snap.players.len();
    let filtered = indices.len();
    let limit = if req.limit == 0 {
        DEFAULT_PAGE_LIMIT
    } else {
        req.limit.min(MAX_PAGE_LIMIT)
    };
    let offset = req.offset.min(filtered);

    let rows: Vec<PlayerSummaryDto> = indices
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|ord| {
            let r = &snap.players[ord].row;
            let est = player_profile::estimate_market_value(
                r.age,
                Some(r.current_ability),
                r.potential_ability,
                r.wage,
                r.contract_end.as_deref(),
                snap.save_year,
            );
            PlayerSummaryDto {
                ordinal: ord as i64,
                uid: r.uid,
                unique_id: r.unique_id,
                name: r.name.clone(),
                club_uid: r.club_uid,
                club: r.club.clone(),
                club_gender: r.club_gender,
                nation_id: r.nation_id,
                nation: r.nation_id.and_then(|id| snap.nations.get(&id).cloned()),
                age: r.age,
                current_ability: r.current_ability,
                potential_ability: r.potential_ability,
                wage: r.wage,
                contract_end: r.contract_end.clone(),
                transfer_value: r.transfer_value,
                estimated_value_min: est.map(|(lo, _)| lo),
                estimated_value_max: est.map(|(_, hi)| hi),
                position: r.position().to_owned(),
                positions: r.positions.clone(),
                shortlisted: shortlist_set.contains(&r.uid),
                has_note: notes_store
                    .get(&snap.career, NoteKind::Player, r.uid)
                    .is_some(),
                role_score: role_scores_map
                    .as_ref()
                    .and_then(|m| m.get(&r.uid).copied()),
            }
        })
        .collect();

    Ok(PlayersQueryRes {
        total,
        filtered,
        rows,
        managed_club_uid: snap.managed_club.as_ref().map(|(u, _)| *u),
    })
}

#[tauri::command]
pub fn player_profile_get(
    state: State<'_, AppState>,
    save_id: i64,
    ordinal: i64,
    uid: i64,
) -> Result<PlayerProfileDto, String> {
    let cat = state.open_catalog_ro()?;
    let snap = cat.snapshot(save_id).map_err(|e| e.to_string())?;
    let raw_opt = if ordinal >= 0 {
        cat.player_profile(save_id, ordinal, uid)
            .map_err(|e| e.to_string())?
            .or(cat
                .player_profile_by_uid(save_id, uid)
                .map_err(|e| e.to_string())?)
    } else {
        cat.player_profile_by_uid(save_id, uid)
            .map_err(|e| e.to_string())?
    };
    let raw_unmapped =
        raw_opt.ok_or_else(|| format!("Player uid {uid} not found in snapshot {save_id}"))?;
    let nations_map = nations::for_snapshot(&cat, save_id).unwrap_or_default();
    let raw_json = nations::profile_json(raw_unmapped, &nations_map);
    let val: Value =
        serde_json::from_str(&raw_json).map_err(|e| format!("Invalid profile JSON: {e}"))?;
    let prefs = state
        .prefs
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();

    let empty_map = serde_json::Map::new();
    let attrs_map = val
        .get("attributes")
        .and_then(Value::as_object)
        .unwrap_or(&empty_map);

    let attribute_groups: Vec<AttributeGroupDto> = player_profile::ATTRIBUTE_GROUPS
        .iter()
        .map(|g| AttributeGroupDto {
            label: g.label.to_owned(),
            items: g
                .keys
                .iter()
                .map(|&k| AttributeItemDto {
                    key: k.to_owned(),
                    label: player_profile::attribute_label(k),
                    value: attrs_map
                        .get(k)
                        .and_then(Value::as_u64)
                        .map(|n| n.min(20) as u8),
                })
                .collect(),
        })
        .collect();

    let hidden: Vec<AttributeItemDto> = player_profile::HIDDEN_ATTRIBUTES
        .iter()
        .map(|&k| AttributeItemDto {
            key: k.to_owned(),
            label: player_profile::attribute_label(k),
            value: attrs_map
                .get(k)
                .and_then(Value::as_u64)
                .map(|n| n.min(20) as u8),
        })
        .collect();

    let role_ratings: Vec<RoleRatingDto> = tactical_ai::evaluate_player_value(&val)
        .into_iter()
        .take(19)
        .map(|r| RoleRatingDto {
            role_code: r.role_code.to_owned(),
            role_name: r.role_name.to_owned(),
            best_position: r.best_position.to_owned(),
            score: (r.score * 10.0).round() / 10.0,
            attribute_score: (r.attribute_score * 10.0).round() / 10.0,
            position_familiarity: r.position_familiarity,
        })
        .collect();

    let radar = player_profile::compute_radar(attrs_map);
    let radar_scores = RadarScoresDto {
        attacking: radar.attacking,
        technical: radar.technical,
        mental: radar.mental,
        physical: radar.physical,
        defending: radar.defending,
        speed: radar.speed,
    };

    let (traits, unmapped_traits) = player_profile::clean_traits(&val);
    let pos_fam: Vec<PositionFamiliarityDto> = player_profile::position_familiarity(&val)
        .into_iter()
        .map(|(position, rating)| PositionFamiliarityDto { position, rating })
        .collect();
    let positions: Vec<String> = val["natural_positions"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let mut info = Vec::new();
    let push_kv = |vec: &mut Vec<KeyValueDto>, label: &str, v: Option<String>| {
        if let Some(s) = v.filter(|s| !s.trim().is_empty()) {
            vec.push(KeyValueDto {
                label: label.into(),
                value: s,
                note: None,
            });
        }
    };
    push_kv(
        &mut info,
        "Birth Date",
        val["birth_date"].as_str().map(|d| prefs.game_date_text(d)),
    );
    push_kv(
        &mut info,
        "Height",
        val["height_cm"].as_i64().map(|h| format!("{h} cm")),
    );
    push_kv(
        &mut info,
        "Weight",
        val["weight_kg"].as_i64().map(|w| format!("{w} kg")),
    );
    push_kv(
        &mut info,
        "Left Foot",
        val["left_foot"].as_i64().map(|f| format!("{f}/20")),
    );
    push_kv(
        &mut info,
        "Right Foot",
        val["right_foot"].as_i64().map(|f| format!("{f}/20")),
    );
    push_kv(
        &mut info,
        "International Caps",
        val["international_caps"].as_i64().map(|n| n.to_string()),
    );
    push_kv(
        &mut info,
        "International Goals",
        val["international_goals"].as_i64().map(|n| n.to_string()),
    );

    let mut contract = Vec::new();
    if let Some(c) = val.get("contract").and_then(Value::as_object) {
        push_kv(
            &mut contract,
            "Wage",
            c.get("wage").and_then(Value::as_i64).map(|w| prefs.wage(w)),
        );
        push_kv(
            &mut contract,
            "Start",
            c.get("start")
                .and_then(Value::as_str)
                .map(|d| prefs.game_date_text(d)),
        );
        push_kv(
            &mut contract,
            "Expires",
            c.get("end")
                .and_then(Value::as_str)
                .map(|d| prefs.game_date_text(d)),
        );
        push_kv(
            &mut contract,
            "Squad Status",
            c.get("squad_status")
                .and_then(Value::as_str)
                .map(labels::label),
        );
        if let Some(clauses) = c.get("clauses").and_then(Value::as_array) {
            for cl in clauses {
                let kind = cl.get("kind").and_then(Value::as_str).unwrap_or("");
                let code = cl.get("code").and_then(Value::as_u64);
                let lbl = player_profile::clause_display_label(kind, code);
                let vstr = cl.get("value").and_then(Value::as_i64).map(|v| {
                    if player_profile::clause_is_monetary(kind) {
                        prefs.money(v)
                    } else {
                        v.to_string()
                    }
                });
                push_kv(&mut contract, &lbl, vstr);
            }
        }
    }
    push_kv(
        &mut contract,
        "Transfer Value",
        val["transfer_value"].as_i64().map(|v| prefs.money(v)),
    );

    let sl = shortlist::load_from(&shortlist::data_path());
    let notes_store = notes::load_from(&notes::data_path());
    let note = notes_store
        .get(&snap.save_name, NoteKind::Player, uid)
        .unwrap_or("")
        .to_owned();
    let shortlisted = sl.contains(&snap.save_name, uid);

    let club_uid = val["club_uid"].as_i64();
    let club = val["club_name"].as_str().map(str::to_owned).or_else(|| {
        state.active_players.lock().ok().and_then(|g| {
            g.as_ref().and_then(|s| {
                s.players
                    .iter()
                    .find(|p| p.row.uid == uid)
                    .and_then(|p| p.row.club.clone())
            })
        })
    });

    Ok(PlayerProfileDto {
        save_id,
        ordinal,
        uid,
        unique_id: val["unique_id"].as_i64(),
        name: val["name"].as_str().unwrap_or("Unnamed").to_owned(),
        club_uid,
        club,
        nation: val["nation_id"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| val["nation_id"].as_i64().map(|n| n.to_string())),
        age: val["age"].as_i64(),
        current_ability: val["ability"]["current"].as_i64(),
        potential_ability: val["ability"]["potential"].as_i64(),
        potential_range: player_profile::potential_range_label(&val),
        positions,
        position_familiarity: pos_fam,
        attribute_groups,
        role_ratings,
        radar_scores,
        info,
        contract,
        traits,
        unmapped_traits,
        hidden,
        note,
        shortlisted,
        condition: player_profile::condition_percent(&val),
        sharpness: player_profile::sharpness_percent(&val),
        reputation: player_profile::reputation_summary(&val)
            .into_iter()
            .map(|(l, v)| KeyValueDto {
                label: l.to_owned(),
                value: v.to_string(),
                note: None,
            })
            .collect(),
        raw_json,
    })
}

#[tauri::command]
pub fn player_history_get(
    state: State<'_, AppState>,
    save_id: i64,
    uid: i64,
) -> Result<Vec<SeasonHistoryDto>, String> {
    let cat = state.open_catalog_ro()?;
    let rows = cat
        .player_season_history(save_id, uid)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    Ok(player_profile::season_lines(&rows)
        .into_iter()
        .map(|s| SeasonHistoryDto {
            season: s.season,
            club: s.club,
            kind: s.kind.to_owned(),
            appearances: s.appearances,
            goals: s.goals,
            assists: s.assists,
            rating: s.rating,
        })
        .collect())
}

#[tauri::command]
pub fn player_progression_get(
    state: State<'_, AppState>,
    career: String,
    uid: i64,
) -> Result<Vec<ProgressionPointDto>, String> {
    let cat = state.open_catalog_ro()?;
    let pts = cat
        .player_progression(career.trim(), uid)
        .map_err(|e| e.to_string())?;
    Ok(pts
        .into_iter()
        .map(|p| ProgressionPointDto {
            save_id: p.save_id,
            game_date: p.game_date,
            imported_at: p.imported_at,
            age: p.age,
            club: p.club,
            current_ability: p.current_ability,
            potential_ability: p.potential_ability,
            transfer_value: p.transfer_value,
            wage: p.wage,
            attributes: p.attributes,
        })
        .collect())
}

#[tauri::command]
pub fn player_note_save(career: String, uid: i64, note: String) -> Result<(), String> {
    let path = notes::data_path();
    let mut store = notes::try_load_from(&path)?;
    store.set(career.trim(), NoteKind::Player, uid, note);
    notes::save_to(&path, &store).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn player_shortlist_toggle(career: String, uid: i64) -> Result<bool, String> {
    let path = shortlist::data_path();
    let mut sl = shortlist::try_load_from(&path)?;
    let added = sl.toggle(career.trim(), uid);
    shortlist::save_to(&path, &sl).map_err(|e| e.to_string())?;
    Ok(added)
}

#[tauri::command]
pub async fn player_edit_apply(
    app: AppHandle,
    save_path: String,
    uid: u32,
    changes: Vec<FieldEditDto>,
    allow_borrowed: bool,
) -> Result<EditOutcomeDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        player_edit_apply_sync(&state, &save_path, uid, changes, allow_borrowed)
    })
    .await
    .map_err(|e| format!("player edit task failed: {e}"))?
}

fn player_edit_apply_sync(
    state: &AppState,
    save_path: &str,
    uid: u32,
    changes: Vec<FieldEditDto>,
    allow_borrowed: bool,
) -> Result<EditOutcomeDto, String> {
    if changes.is_empty() {
        return Err("No field changes provided.".into());
    }
    let save = PathBuf::from(save_path.trim());
    if !save.is_file() {
        return Err(format!("Save file not found: {}", save.display()));
    }
    let edits: Vec<(u32, Field, u32)> = changes
        .into_iter()
        .map(|c| {
            let field = Field::named(&c.field)
                .ok_or_else(|| format!("{} is not a writable player field", c.field))?;
            Ok((uid, field, c.value))
        })
        .collect::<Result<_, String>>()?;

    let out = player_edit::edited_output_path(&save, "edited");
    let journal = player_edit::journal_path(&state.catalog_path, &save);
    if let Some(parent) = journal.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("journal dir: {e}"))?;
    }
    let started = Instant::now();
    let report = patch::apply(&save, &out, &edits, false, Some(&journal), allow_borrowed)
        .map_err(|e| e.to_string())?;
    let changed_count = report.edits.iter().filter(|e| e.changed).count();
    Ok(EditOutcomeDto {
        output_path: report.output.to_string_lossy().into_owned(),
        journal_path: Some(journal.to_string_lossy().into_owned()),
        edits: changed_count,
        players: 1,
        ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

#[tauri::command]
pub fn players_export_csv(
    state: State<'_, AppState>,
    req: PlayersQueryReq,
) -> Result<String, String> {
    let snap = state.ensure_players_snapshot(req.save_id)?;
    let sl = shortlist::load_from(&shortlist::data_path());
    let shortlist_set = sl.players(&snap.career);
    let (indices, _) = filter_and_sort_indices(&state, &snap, &req, &shortlist_set)?;

    let mut out = String::with_capacity(indices.len() * 64 + 128);
    out.push_str(CSV_HEADER);
    out.push('\n');
    for idx in indices {
        out.push_str(&csv_line(&snap.players[idx].row));
        out.push('\n');
    }
    Ok(out)
}

#[tauri::command]
pub fn saved_filters_list() -> Result<Vec<SavedFilterDto>, String> {
    let store = saved_filters::load_from(&saved_filters::config_path());
    Ok(store
        .filters
        .into_iter()
        .map(|f| {
            let t = f.texts();
            SavedFilterDto {
                name: f.name,
                search: t[0].clone(),
                club: t[1].clone(),
                position: t[2].clone(),
                min_ca: t[3].clone(),
                max_ca: t[4].clone(),
                min_pa: t[5].clone(),
                max_pa: t[6].clone(),
                min_age: t[7].clone(),
                max_age: t[8].clone(),
                max_wage: t[9].clone(),
                contract_before: t[10].clone(),
                max_value: t[11].clone(),
                min_familiarity: t[12].clone(),
                my_club_only: f.my_club,
                shortlist_only: f.shortlist,
            }
        })
        .collect())
}

#[tauri::command]
pub fn saved_filter_save(filter: SavedFilterDto) -> Result<(), String> {
    let path = saved_filters::config_path();
    let mut store = saved_filters::try_load_from(&path)?;
    let texts: [String; 13] = [
        filter.search,
        filter.club,
        filter.position,
        filter.min_ca,
        filter.max_ca,
        filter.min_pa,
        filter.max_pa,
        filter.min_age,
        filter.max_age,
        filter.max_wage,
        filter.contract_before,
        filter.max_value,
        filter.min_familiarity,
    ];
    store.save(SavedFilter::new(
        filter.name.trim(),
        &texts,
        filter.my_club_only,
        filter.shortlist_only,
    ));
    saved_filters::save_to(&path, &store).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn saved_filter_delete(name: String) -> Result<(), String> {
    let path = saved_filters::config_path();
    let mut store = saved_filters::try_load_from(&path)?;
    store.remove(name.trim());
    saved_filters::save_to(&path, &store).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn player_edit_fields(
    app: AppHandle,
    save_id: i64,
    uid: i64,
) -> Result<Vec<crate::dto::PlayerEditFieldDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let snap = state.ensure_players_snapshot(save_id)?;
        let ordinal = snap
            .players
            .iter()
            .position(|p| p.row.uid == uid)
            .ok_or_else(|| format!("Player uid {uid} not found in snapshot {save_id}"))?
            as i64;
        let cat = state.open_catalog_ro()?;
        let raw = cat
            .player_profile(save_id, ordinal, uid)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Archived profile missing for player uid {uid}"))?;
        extract_player_edit_fields(&raw)
    })
    .await
    .map_err(|e| format!("player edit fields task failed: {e}"))?
}

pub(crate) fn extract_player_edit_fields(
    json_str: &str,
) -> Result<Vec<crate::dto::PlayerEditFieldDto>, String> {
    use fm_core::patch::{ContractField, Field, FixedField};
    let val: Value = serde_json::from_str(json_str)
        .map_err(|e| format!("Archived profile is not valid JSON: {e}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| String::from("Archived profile is not a JSON object"))?;

    let mut out = Vec::new();
    let mut push_field = |key: String,
                          label: String,
                          group: &str,
                          kind: &str,
                          range: (u32, u32),
                          step: u32,
                          v: Option<&Value>| {
        if let Some(raw) = v.and_then(|x| u32::try_from(x.as_u64()?).ok()) {
            let (min, max) = range;
            out.push(crate::dto::PlayerEditFieldDto {
                key,
                label,
                group: group.to_owned(),
                kind: kind.to_owned(),
                original: raw.clamp(min, max),
                min,
                max,
                step,
            });
        }
    };

    type CoreEditSpec = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        (u32, u32),
        u32,
    );
    let core_specs: [CoreEditSpec; 12] = [
        (
            "ability.current",
            "ability.current",
            "Current Ability",
            "Ability",
            "ability",
            Field::AbilityCurrent.range(),
            1,
        ),
        (
            "ability.potential",
            "ability.potential",
            "Potential Ability",
            "Ability",
            "ability",
            Field::AbilityPotential.range(),
            1,
        ),
        (
            "condition",
            "raw_condition",
            "Condition",
            "Match Readiness",
            "condition",
            FixedField::Condition.range(),
            100,
        ),
        (
            "match_sharpness",
            "raw_match_sharpness",
            "Match Sharpness",
            "Match Readiness",
            "sharpness",
            FixedField::MatchSharpness.range(),
            100,
        ),
        (
            "transfer_value",
            "transfer_value",
            "Transfer Value",
            "Club & Contract",
            "money",
            FixedField::TransferValue.range(),
            100_000,
        ),
        (
            "contract.wage",
            "contract.wage",
            "Weekly Wage",
            "Club & Contract",
            "wage",
            ContractField::Wage.range(),
            500,
        ),
        (
            "height",
            "height_cm",
            "Height (cm)",
            "Club & Contract",
            "height",
            FixedField::Height.range(),
            1,
        ),
        (
            "reputation.home",
            "reputation.home",
            "Home Reputation",
            "Reputation",
            "reputation",
            FixedField::ReputationHome.range(),
            100,
        ),
        (
            "reputation.current",
            "reputation.current",
            "Current Reputation",
            "Reputation",
            "reputation",
            FixedField::ReputationCurrent.range(),
            100,
        ),
        (
            "reputation.world",
            "reputation.world",
            "World Reputation",
            "Reputation",
            "reputation",
            FixedField::ReputationWorld.range(),
            100,
        ),
        (
            "left_foot",
            "left_foot",
            "Left Foot",
            "Feet",
            "foot",
            Field::Attribute(String::new()).range(),
            1,
        ),
        (
            "right_foot",
            "right_foot",
            "Right Foot",
            "Feet",
            "foot",
            Field::Attribute(String::new()).range(),
            1,
        ),
    ];

    for (key, path, label, group, kind, range, step) in core_specs {
        let v = match path.split_once('.') {
            Some((s, j)) => obj.get(s).and_then(|sub| sub.get(j)),
            None => obj.get(path),
        };
        push_field(
            key.to_owned(),
            label.to_owned(),
            group,
            kind,
            range,
            step,
            v,
        );
    }

    if let Some(attrs) = obj.get("attributes").and_then(Value::as_object) {
        let attr_range = Field::Attribute(String::new()).range();
        for g in &player_profile::ATTRIBUTE_GROUPS {
            for &ak in g.keys {
                let fk = format!("attribute.{ak}");
                if Field::named(&fk).is_some() {
                    push_field(
                        fk,
                        player_profile::attribute_label(ak),
                        g.label,
                        "attribute",
                        attr_range,
                        1,
                        attrs.get(ak),
                    );
                }
            }
        }
        for &hk in &player_profile::HIDDEN_ATTRIBUTES {
            let fk = format!("attribute.{hk}");
            if Field::named(&fk).is_some() {
                push_field(
                    fk,
                    player_profile::attribute_label(hk),
                    "Hidden",
                    "attribute",
                    attr_range,
                    1,
                    attrs.get(hk),
                );
            }
        }
    }

    Ok(out)
}

#[tauri::command]
pub async fn player_shortlist_sync_live(
    app: AppHandle,
    career: String,
    save_id: i64,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let live_res = fm_mcp::tools::call("game_shortlist_read", &serde_json::json!({}))
            .ok_or_else(|| String::from("game_shortlist_read tool is unavailable"))?;
        if live_res["isError"].as_bool() == Some(true) {
            let msg = live_res["content"][0]["text"]
                .as_str()
                .unwrap_or("Live shortlist read failed");
            return Err(msg.to_owned());
        }
        let snap = state.ensure_players_snapshot(save_id)?;

        // Match live shortlist entries by uid, unique_id, or folded name.
        let mut live_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut live_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
        let rows = live_res["players"]
            .as_array()
            .or_else(|| live_res["rows"].as_array())
            .or_else(|| live_res["shortlist"].as_array());
        if let Some(arr) = rows {
            for item in arr {
                if let Some(uid) = item["uid"].as_i64().or_else(|| item["player_uid"].as_i64()) {
                    live_ids.insert(uid);
                }
                if let Some(uniq) = item["unique_id"].as_i64() {
                    live_ids.insert(uniq);
                }
                if let Some(name) = item["name"].as_str().or_else(|| item["player"].as_str()) {
                    let folded = fm_store::filters::fold(name.trim());
                    if !folded.is_empty() {
                        live_names.insert(folded);
                    }
                }
            }
        }

        let path = shortlist::data_path();
        let mut sl = shortlist::try_load_from(&path)?;
        let mut matched = 0usize;
        let mut added = 0usize;
        for p in snap.players.iter() {
            let hit = live_ids.contains(&p.row.uid)
                || p.row.unique_id.is_some_and(|u| live_ids.contains(&u))
                || live_names.contains(&fm_store::filters::fold(&p.row.name));
            if hit {
                matched += 1;
                if !sl.contains(career.trim(), p.row.uid) {
                    sl.toggle(career.trim(), p.row.uid);
                    added += 1;
                }
            }
        }
        if added > 0 {
            shortlist::save_to(&path, &sl).map_err(|e| e.to_string())?;
        }
        Ok(serde_json::json!({
            "liveCount": rows.map_or(0, Vec::len),
            "matched": matched,
            "added": added,
        }))
    })
    .await
    .map_err(|e| format!("shortlist sync task failed: {e}"))?
}

#[cfg(test)]
mod edit_field_tests {
    use super::*;

    #[test]
    fn extract_player_edit_fields_maps_core_and_attributes() {
        let sample = serde_json::json!({
            "ability": { "current": 152, "potential": 185 },
            "raw_condition": 9800,
            "raw_match_sharpness": 9200,
            "transfer_value": 45_000_000,
            "contract": { "wage": 120_000 },
            "height_cm": 183,
            "reputation": { "home": 7500, "current": 7000, "world": 6500 },
            "left_foot": 14,
            "right_foot": 20,
            "attributes": {
                "finishing": 17,
                "pace": 18,
                "decisions": 16,
                "professionalism": 19
            }
        });
        let fields = extract_player_edit_fields(&sample.to_string()).expect("valid json");
        let ca = fields
            .iter()
            .find(|f| f.key == "ability.current")
            .expect("ca");
        assert_eq!(ca.original, 152);
        assert_eq!(
            (ca.min, ca.max),
            fm_core::patch::Field::AbilityCurrent.range()
        );

        let wage = fields
            .iter()
            .find(|f| f.key == "contract.wage")
            .expect("wage");
        assert_eq!(wage.original, 120_000);

        let finishing = fields
            .iter()
            .find(|f| f.key == "attribute.finishing")
            .expect("finishing");
        assert_eq!(finishing.original, 17);
        assert_eq!((finishing.min, finishing.max), (1, 20));

        let pace = fields
            .iter()
            .find(|f| f.key == "attribute.pace")
            .expect("pace");
        assert_eq!(pace.group, "Physical");
        assert_eq!(pace.original, 18);
    }

    #[test]
    fn extract_player_edit_fields_clamps_out_of_range_values() {
        let sample = serde_json::json!({
            "ability": { "current": 999, "potential": 0 },
            "attributes": { "finishing": 99 }
        });
        let fields = extract_player_edit_fields(&sample.to_string()).expect("valid json");
        let ca = fields
            .iter()
            .find(|f| f.key == "ability.current")
            .expect("ca");
        let pa = fields
            .iter()
            .find(|f| f.key == "ability.potential")
            .expect("pa");
        let fin = fields
            .iter()
            .find(|f| f.key == "attribute.finishing")
            .expect("finishing");
        assert_eq!(ca.original, fm_core::patch::Field::AbilityCurrent.range().1);
        assert_eq!(pa.original, 1);
        assert_eq!(fin.original, 20);
    }
}
