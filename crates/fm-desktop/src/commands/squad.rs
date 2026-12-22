//! Squad inspection, positional Depth Chart, Hungarian Best XI solver, and bulk presets.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use fm_core::SaveFile;
use fm_core::patch::{self, Field, Preset, PresetField, PresetOp};
use fm_store::custom_presets;
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Manager};

use crate::commands::dashboard::find_matching_snapshot;
use crate::domain::{dashboard, player_edit, squad, tactical_ai};
use crate::dto::{
    BestXiBenchDto, BestXiDto, BestXiStarterDto, BulkPresetDto, CustomFieldOpDto,
    DepthChartLineDto, DepthChartPlayerDto, EditOutcomeDto, SquadDto, SquadOverviewDto,
    SquadPlayerDto,
};
use crate::state::AppState;
use crate::state::CachedClubSquad;

fn resolve_club(opened: &SaveFile, requested: Option<u32>) -> Result<(u32, String), String> {
    if let Some(uid) = requested {
        let name = opened
            .table("clubs")
            .ok()
            .flatten()
            .and_then(|t| {
                t.rows.into_iter().find_map(|raw| {
                    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
                    (v["uid"].as_u64() == Some(u64::from(uid)))
                        .then(|| v["name"].as_str().map(str::to_owned))
                        .flatten()
                })
            })
            .unwrap_or_else(|| format!("Club #{uid}"));
        return Ok((uid, name));
    }
    opened
        .table_limited("managed-clubs", 1)
        .map_err(|e| e.to_string())?
        .and_then(|t| squad::parse_managed_club(t.rows.first()?))
        .ok_or_else(|| String::from("No human-managed club found in this save."))
}

fn build_depth_chart(rows: &[SquadPlayerDto]) -> Vec<DepthChartLineDto> {
    let mut by_line: HashMap<&'static str, Vec<&SquadPlayerDto>> = HashMap::new();
    for r in rows {
        if let Some(line) = squad::canonical_depth_line(&r.position) {
            by_line.entry(line).or_default().push(r);
        }
    }

    squad::DEPTH_LINES
        .iter()
        .map(|&line| {
            let mut players = by_line.remove(line).unwrap_or_default();
            players.sort_by(|a, b| b.ca.cmp(&a.ca).then_with(|| a.name.cmp(&b.name)));
            let starter_slots = match line {
                "DC" | "MC" => 2,
                _ => 1,
            };
            let mut starters = Vec::new();
            let mut backups = Vec::new();
            let mut youth = Vec::new();

            for p in players {
                let is_youth = p.team_slot.is_some_and(|s| s > 0)
                    || p.age.is_some_and(|a| a <= 19 && p.team_slot != Some(0));
                let (tier, bucket) = if is_youth {
                    ("youth", &mut youth)
                } else if starters.len() < starter_slots {
                    ("starter", &mut starters)
                } else {
                    ("backup", &mut backups)
                };
                bucket.push(DepthChartPlayerDto {
                    uid: p.uid,
                    unique_id: p.unique_id,
                    name: p.name.clone(),
                    age: p.age,
                    ca: p.ca,
                    pa: p.pa,
                    position: p.position.clone(),
                    injured: p.injured,
                    tier: tier.to_owned(),
                });
            }

            DepthChartLineDto {
                position: line.to_owned(),
                starters,
                backups,
                youth,
            }
        })
        .collect()
}

fn match_formation_token(raw: &str) -> Option<&'static str> {
    let text = raw.trim();
    if let Some(exact) = tactical_ai::FORMATIONS
        .iter()
        .find(|spec| text.eq_ignore_ascii_case(spec.name))
    {
        return Some(exact.name);
    }
    let bytes = text.as_bytes();
    let mut specs: Vec<_> = tactical_ai::FORMATIONS.iter().collect();
    specs.sort_by_key(|s| std::cmp::Reverse(s.name.len()));
    for spec in specs {
        let pat = spec.name.as_bytes();
        let mut idx = 0;
        while let Some(pos) = text[idx..].find(spec.name) {
            let start = idx + pos;
            let end = start + pat.len();
            let left_ok = start == 0
                || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'-');
            let right_ok = end == bytes.len()
                || !(bytes[end].is_ascii_alphanumeric()
                    || (bytes[end] == b'-' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)));
            if left_ok && right_ok {
                return Some(spec.name);
            }
            idx = start + 1;
        }
    }
    None
}

fn pick_club_formation(rows: &[String], club_uid: u32) -> Option<String> {
    let mut candidates: Vec<(u64, serde_json::Value)> = rows
        .iter()
        .filter_map(|raw| {
            let v: serde_json::Value = serde_json::from_str(raw).ok()?;
            if v["club_uid"].as_u64() != Some(u64::from(club_uid)) {
                return None;
            }
            let slot = v["tactic_index"].as_u64().unwrap_or(u64::MAX);
            Some((slot, v))
        })
        .collect();
    candidates.sort_by_key(|(slot, _)| *slot);
    let (_, primary) = candidates.first()?;
    if let Some(f) = primary["formation"].as_str() {
        return match_formation_token(f).map(str::to_owned);
    }
    primary["name"]
        .as_str()
        .and_then(match_formation_token)
        .map(str::to_owned)
}

fn file_modified_ms(path: &Path) -> Option<u128> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis())
}

fn load_club_squad_cached(
    state: &AppState,
    save_path: &str,
    club_uid: Option<u32>,
) -> Result<Arc<CachedClubSquad>, String> {
    let trimmed = save_path.trim();
    let path = Path::new(trimmed);
    let mod_ms = file_modified_ms(path);

    // Check bounded single-club cache first (makes squad_best_xi and formation switches instant!).
    {
        let guard = state.active_squad.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = guard.as_ref()
            && cached.save_path == trimmed
            && cached.modified_ms == mod_ms
            && (club_uid.is_none() || club_uid == Some(cached.club_uid))
        {
            return Ok(Arc::clone(cached));
        }
    }

    // Try SQLite-first when a matching imported snapshot exists (zero 450 MB .fm decompression!).
    let loaded = if let Some(snap) = find_matching_snapshot(state, path)
        && let Ok(cat) = state.open_catalog_ro()
        && let Ok(players_snap) = state.ensure_players_snapshot(snap.id)
    {
        let resolved: Option<(u32, String)> = if let Some(req_uid) = club_uid {
            let cname = state
                .ensure_clubs_snapshot(snap.id)
                .ok()
                .and_then(|tbl| {
                    tbl.rows
                        .iter()
                        .find(|r| r.uid == i64::from(req_uid))
                        .and_then(|r| r.cells.first().and_then(|c| c.clone()))
                })
                .unwrap_or_else(|| format!("Club #{req_uid}"));
            Some((req_uid, cname))
        } else {
            players_snap
                .managed_club
                .as_ref()
                .and_then(|(u, n)| u32::try_from(*u).ok().map(|uid| (uid, n.clone())))
        };

        if let Some((uid, club_name)) = resolved {
            let target_uid = i64::from(uid);
            let mut player_jsons = Vec::new();
            for (ord, p) in players_snap.players.iter().enumerate() {
                if p.row.club_uid == Some(target_uid)
                    && let Ok(Some(raw)) = cat.player_profile(snap.id, ord as i64, p.row.uid)
                {
                    player_jsons.push(raw);
                }
            }
            let parsed = squad::parse_squad_rows(&player_jsons);
            let uid_set: HashSet<u64> = parsed.iter().map(|r| r.uid).collect();
            let inj_rows = cat
                .table_rows(snap.id, "injuries", 0, 20_000)
                .unwrap_or_default();
            let injured_uids =
                dashboard::injured_uid_set(&inj_rows, &uid_set, snap.game_date.as_deref());
            let tactic_rows = cat
                .table_rows(snap.id, "tactics", 0, 1024)
                .unwrap_or_default();
            let formation = pick_club_formation(&tactic_rows, uid);
            Some(CachedClubSquad {
                save_path: trimmed.to_owned(),
                modified_ms: mod_ms,
                club_uid: uid,
                club_name,
                in_game_date: snap.game_date.clone(),
                formation,
                player_jsons,
                injured_uids,
            })
        } else {
            None
        }
    } else {
        None
    };

    let cached = match loaded {
        Some(c) => Arc::new(c),
        None => {
            let opened = SaveFile::open(path).map_err(|e| e.to_string())?;
            let in_game_date = opened.info().game_date.map(|d| d.to_string());
            let (uid, club_name) = resolve_club(&opened, club_uid)?;
            let player_jsons = fm_core::players::read_club(opened.container(), opened.info(), uid)
                .map_err(|e| e.to_string())?;
            let parsed = squad::parse_squad_rows(&player_jsons);
            let uid_set: HashSet<u64> = parsed.iter().map(|r| r.uid).collect();
            let inj_rows = opened
                .table("injuries")
                .ok()
                .flatten()
                .map_or_default(|t| t.rows);
            let injured_uids =
                dashboard::injured_uid_set(&inj_rows, &uid_set, in_game_date.as_deref());
            let formation = opened
                .table_limited("tactics", 1024)
                .ok()
                .flatten()
                .and_then(|t| pick_club_formation(&t.rows, uid));
            Arc::new(CachedClubSquad {
                save_path: trimmed.to_owned(),
                modified_ms: mod_ms,
                club_uid: uid,
                club_name,
                in_game_date,
                formation,
                player_jsons,
                injured_uids,
            })
        }
    };

    *state.active_squad.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&cached));
    Ok(cached)
}

#[tauri::command]
pub async fn squad_read(
    app: AppHandle,
    save_path: String,
    club_uid: Option<u32>,
) -> Result<SquadDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        squad_read_sync(&state, &save_path, club_uid)
    })
    .await
    .map_err(|e| format!("squad read task failed: {e}"))?
}

fn squad_read_sync(
    state: &AppState,
    save_path: &str,
    club_uid: Option<u32>,
) -> Result<SquadDto, String> {
    let cached = load_club_squad_cached(state, save_path, club_uid)?;
    let uid = cached.club_uid;
    let club_name = cached.club_name.clone();
    let in_game_date = cached.in_game_date.clone();
    let injured_uids = &cached.injured_uids;
    let parsed = squad::parse_squad_rows(&cached.player_jsons);
    let ov = squad::analyze_overview(&parsed, in_game_date.as_deref());

    let rows: Vec<SquadPlayerDto> = parsed
        .into_iter()
        .map(|p| SquadPlayerDto {
            injured: injured_uids.contains(&p.uid),
            uid: p.uid,
            unique_id: p.unique_id,
            name: p.name,
            age: p.age,
            position: p.position,
            positions: p.positions,
            ca: p.ca,
            pa: p.pa,
            value: p.value,
            wage: p.wage,
            contract_end: p.contract_end,
            team_slot: p.team_slot,
            on_loan: p.on_loan,
            suspended: p.suspended,
            condition: p.condition,
            sharpness: p.sharpness,
        })
        .collect();

    let depth_chart = build_depth_chart(&rows);
    let club_unique_id = state
        .graphics
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .club_unique_id(i64::from(uid));
    let formation = cached.formation.clone();

    Ok(SquadDto {
        club_name,
        club_uid: uid,
        club_unique_id,
        formation,
        in_game_date,
        overview: SquadOverviewDto {
            total: ov.total,
            first_team: ov.first_team,
            youth_and_reserves: ov.youth_and_reserves,
            avg_age: ov.avg_age,
            avg_ca: ov.avg_ca,
            avg_pa: ov.avg_pa,
            gk: ov.gk,
            def: ov.def,
            mid: ov.mid,
            fwd: ov.fwd,
            expiring_soon: ov.expiring_soon,
            loaned_in: ov.loaned_in,
            suspended: ov.suspended,
            injured: injured_uids.len(),
        },
        rows,
        depth_chart,
    })
}

#[tauri::command]
pub async fn squad_best_xi(
    app: AppHandle,
    save_path: String,
    formation: String,
    first_team_only: bool,
    club_uid: Option<u32>,
) -> Result<BestXiDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let cached = load_club_squad_cached(&state, &save_path, club_uid)?;
        let injured_uids = &cached.injured_uids;
        let res = tactical_ai::solve_best_xi(&formation, &cached.player_jsons, first_team_only);
        Ok(build_best_xi_dto(res, injured_uids))
    })
    .await
    .map_err(|e| format!("best xi task failed: {e}"))?
}

fn build_best_xi_dto(res: tactical_ai::BestXiResult, injured_uids: &HashSet<u64>) -> BestXiDto {
    let starters = res
        .starters
        .into_iter()
        .map(|s| BestXiStarterDto {
            slot_label: s.slot.label.to_owned(),
            role_code: s.role_code.to_owned(),
            role_name: s.role_name.to_owned(),
            pitch_row: s.slot.pitch_row,
            pitch_col: s.slot.pitch_col,
            injured: injured_uids.contains(&s.player_uid),
            player_uid: s.player_uid,
            unique_id: s.unique_id,
            player_name: s.player_name,
            score: (s.score * 10.0).round() / 10.0,
            age: s.age,
            ca: s.current_ability,
            natural_position: s.natural_position,
            position_familiarity: s.position_familiarity,
        })
        .collect();
    let bench = res
        .bench
        .into_iter()
        .map(|b| BestXiBenchDto {
            injured: injured_uids.contains(&b.player_uid),
            player_uid: b.player_uid,
            unique_id: b.unique_id,
            player_name: b.player_name,
            age: b.age,
            ca: b.current_ability,
            natural_position: b.natural_position,
            best_role_code: b.best_role_code.to_owned(),
            best_role_name: b.best_role_name.to_owned(),
            best_score: (b.best_score * 10.0).round() / 10.0,
        })
        .collect();

    BestXiDto {
        formation: res.formation.to_owned(),
        average_rating: (res.average_rating * 10.0).round() / 10.0,
        considered_players: res.considered_players,
        starters,
        bench,
        available_formations: tactical_ai::FORMATIONS
            .iter()
            .map(|f| f.name.to_owned())
            .collect(),
    }
}

fn preset_op_to_dto(op: PresetOp) -> (String, i64) {
    match op {
        PresetOp::Set(v) => ("set".into(), i64::from(v)),
        PresetOp::AtLeast(v) => ("at_least".into(), i64::from(v)),
        PresetOp::Add(v) => ("add".into(), i64::from(v)),
    }
}

fn dto_to_preset_op(dto: &CustomFieldOpDto) -> Result<PresetOp, String> {
    match dto.op.trim().to_ascii_lowercase().as_str() {
        "set" => u32::try_from(dto.value)
            .map(PresetOp::Set)
            .map_err(|_| format!("Invalid non-negative value {} for 'set'", dto.value)),
        "at_least" | "atleast" | "min" => u32::try_from(dto.value)
            .map(PresetOp::AtLeast)
            .map_err(|_| format!("Invalid non-negative value {} for 'at_least'", dto.value)),
        "add" | "delta" => i32::try_from(dto.value)
            .map(PresetOp::Add)
            .map_err(|_| format!("Invalid delta {} for 'add'", dto.value)),
        other => Err(format!(
            "Unknown preset op {other:?}; expected set, at_least, or add"
        )),
    }
}

#[tauri::command]
pub fn squad_bulk_presets() -> Result<Vec<BulkPresetDto>, String> {
    let mut out: Vec<BulkPresetDto> = patch::builtin_presets()
        .into_iter()
        .map(|p| BulkPresetDto {
            name: p.name,
            builtin: true,
            fields: p
                .fields
                .into_iter()
                .map(|f| {
                    let (op, value) = preset_op_to_dto(f.op);
                    CustomFieldOpDto {
                        field: f.field.name(),
                        op,
                        value,
                    }
                })
                .collect(),
        })
        .collect();

    let saved = custom_presets::load_from(&custom_presets::config_path());
    for sp in saved.presets {
        if let Ok(core) = sp.to_core_preset() {
            out.push(BulkPresetDto {
                name: core.name,
                builtin: false,
                fields: core
                    .fields
                    .into_iter()
                    .map(|f| {
                        let (op, value) = preset_op_to_dto(f.op);
                        CustomFieldOpDto {
                            field: f.field.name(),
                            op,
                            value,
                        }
                    })
                    .collect(),
            });
        }
    }
    Ok(out)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn squad_bulk_apply(
    app: AppHandle,
    save_path: String,
    preset_name: String,
    first_team_only: bool,
    player_uids: Option<Vec<u32>>,
    custom_fields: Option<Vec<CustomFieldOpDto>>,
    allow_borrowed: bool,
) -> Result<EditOutcomeDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        squad_bulk_apply_sync(
            &state,
            &save_path,
            preset_name,
            first_team_only,
            player_uids,
            custom_fields,
            allow_borrowed,
        )
    })
    .await
    .map_err(|e| format!("squad bulk apply task failed: {e}"))?
}

#[allow(clippy::too_many_arguments)]
fn squad_bulk_apply_sync(
    state: &AppState,
    save_path: &str,
    preset_name: String,
    first_team_only: bool,
    player_uids: Option<Vec<u32>>,
    custom_fields: Option<Vec<CustomFieldOpDto>>,
    allow_borrowed: bool,
) -> Result<EditOutcomeDto, String> {
    let save = PathBuf::from(save_path.trim());
    let opened = SaveFile::open(&save).map_err(|e| e.to_string())?;
    let (club_uid, _) = resolve_club(&opened, None)?;
    let jsons = fm_core::players::read_club(opened.container(), opened.info(), club_uid)
        .map_err(|e| e.to_string())?;
    let parsed = squad::parse_squad_rows(&jsons);

    let selected: Option<std::collections::HashSet<u32>> = player_uids
        .filter(|v| !v.is_empty())
        .map(|v| v.into_iter().collect());

    let mut uids: Vec<u32> = parsed
        .into_iter()
        .filter(|r| {
            if let Some(ref set) = selected {
                set.contains(&(r.uid as u32))
            } else {
                !first_team_only || r.team_slot == Some(0)
            }
        })
        .map(|r| r.uid as u32)
        .collect();
    uids.sort_unstable();
    uids.dedup();
    if uids.is_empty() {
        return Err("No players in the selected squad scope.".into());
    }

    let preset = if let Some(fields_dto) = custom_fields.filter(|f| !f.is_empty()) {
        let fields = fields_dto
            .iter()
            .map(|d| {
                let field = Field::named(&d.field)
                    .ok_or_else(|| format!("Unknown writable field {:?}", d.field))?;
                let op = dto_to_preset_op(d)?;
                Ok(PresetField { field, op })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Preset {
            name: if preset_name.trim().is_empty() {
                "Custom Bulk Edit".into()
            } else {
                preset_name
            },
            fields,
        }
    } else if let Some(bi) = patch::builtin_preset(preset_name.trim()) {
        bi
    } else {
        let saved = custom_presets::load_from(&custom_presets::config_path());
        saved
            .find(preset_name.trim())
            .ok_or_else(|| format!("Unknown preset {preset_name:?}"))?
            .to_core_preset()?
    };

    let out = player_edit::edited_output_path(&save, "bulk edited");
    let journal = player_edit::journal_path(&state.catalog_path, &save);
    if let Some(parent) = journal.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("journal dir: {e}"))?;
    }
    let started = Instant::now();
    let report = patch::apply_preset(
        &save,
        &out,
        &uids,
        &preset,
        false,
        Some(&journal),
        allow_borrowed,
    )
    .map_err(|e| e.to_string())?;
    let changed = report.edits.iter().filter(|e| e.changed).count();
    Ok(EditOutcomeDto {
        output_path: report.output.to_string_lossy().into_owned(),
        journal_path: Some(journal.to_string_lossy().into_owned()),
        edits: changed,
        players: uids.len(),
        ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

#[tauri::command]
pub fn squad_writable_fields() -> Result<Vec<crate::dto::WritableFieldSpecDto>, String> {
    let specs = custom_presets::all_writable_fields();
    Ok(specs
        .into_iter()
        .filter_map(|s| {
            let f = Field::named(s.key)?;
            let (min, max) = f.range();
            let step = match s.key {
                "condition" | "match_sharpness" | "reputation.home" | "reputation.current"
                | "reputation.world" => 100,
                "transfer_value" => 100_000,
                "contract.wage" => 500,
                _ => 1,
            };
            Some(crate::dto::WritableFieldSpecDto {
                key: s.key.to_owned(),
                label: s.label.to_owned(),
                group: s.group.to_owned(),
                min,
                max,
                step,
            })
        })
        .collect())
}

#[tauri::command]
pub fn squad_bulk_preset_save(
    name: String,
    fields: Vec<CustomFieldOpDto>,
) -> Result<Vec<BulkPresetDto>, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Preset name cannot be empty.".into());
    }
    if fields.is_empty() {
        return Err("Add at least one field operation to save a preset.".into());
    }
    let saved_fields = fields
        .iter()
        .map(|d| {
            let _ = Field::named(&d.field)
                .ok_or_else(|| format!("Unknown writable field {:?}", d.field))?;
            let op = dto_to_preset_op(d)?;
            Ok(custom_presets::SavedPresetField {
                field: d.field.clone(),
                op: custom_presets::CustomOp::from(op),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let preset = custom_presets::SavedPreset {
        name: trimmed.to_owned(),
        fields: saved_fields,
    };
    let _ = preset.to_core_preset()?;
    let path = custom_presets::config_path();
    let mut store = custom_presets::try_load_from(&path)?;
    store.upsert(preset);
    custom_presets::save_to(&path, &store).map_err(|e| e.to_string())?;
    squad_bulk_presets()
}

#[tauri::command]
pub fn squad_bulk_preset_delete(name: String) -> Result<Vec<BulkPresetDto>, String> {
    let path = custom_presets::config_path();
    let mut store = custom_presets::try_load_from(&path)?;
    store.remove(name.trim());
    custom_presets::save_to(&path, &store).map_err(|e| e.to_string())?;
    squad_bulk_presets()
}

#[cfg(test)]
mod formation_tests {
    use super::*;

    #[test]
    fn formation_matcher_respects_boundaries_and_primary_slot() {
        assert_eq!(match_formation_token("4-3-3"), Some("4-3-3"));
        assert_eq!(match_formation_token("4-3-3 DM Wide"), Some("4-3-3"));
        assert_eq!(match_formation_token("4-3-3-0"), None);
        assert_eq!(match_formation_token("Anti-4-3-3"), None);

        let rows = vec![
            r#"{"club_uid":7,"tactic_index":1,"name":"4-4-2 Counter"}"#.to_owned(),
            r#"{"club_uid":7,"tactic_index":0,"name":"Custom 4-1-2-1-2"}"#.to_owned(),
        ];
        assert_eq!(pick_club_formation(&rows, 7), None);

        let rows2 = vec![
            r#"{"club_uid":7,"tactic_index":1,"name":"4-4-2 Counter"}"#.to_owned(),
            r#"{"club_uid":7,"tactic_index":0,"formation":"4-2-3-1","name":"Main"}"#.to_owned(),
        ];
        assert_eq!(pick_club_formation(&rows2, 7).as_deref(), Some("4-2-3-1"));
    }
}

#[cfg(test)]
mod squad_writable_tests {
    use super::*;

    #[test]
    fn squad_writable_fields_exposes_all_core_and_attribute_specs() {
        let list = squad_writable_fields().expect("writable fields");
        assert!(
            list.iter()
                .any(|f| f.key == "attribute.pace" && f.group == "Physical")
        );
    }
}
