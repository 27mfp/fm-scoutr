//! Fixtures, Snapshot Comparison (with row/field diffs), Native Tables browser, and NewGens views.

use std::path::Path;

use fm_core::{SaveFile, tables};
use fm_store::Change;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use crate::commands::dashboard::{find_matching_snapshot, fixture_to_dto, load_competitions};
use crate::domain::{dashboard, labels, names, squad};
use crate::dto::{
    FieldChangeDto, FixturesDto, RowDiffDto, SnapshotDiffDto, SnapshotDto, TableDiffDto,
    TableMetaDto, TablePageDto,
};
use crate::state::AppState;

const MAX_TABLE_LIMIT: usize = 500;
const DEFAULT_TABLE_LIMIT: usize = 100;

fn filter_table_page(
    rows: Vec<String>,
    needle: Option<&str>,
    offset: usize,
    limit: usize,
) -> (usize, Vec<Value>, usize) {
    let mut total = 0usize;
    let mut page = Vec::with_capacity(limit);
    let end = offset.saturating_add(limit);
    for raw in rows {
        if let Some(q) = needle {
            let matched = if raw.is_ascii() && q.is_ascii() {
                let (hb, nb) = (raw.as_bytes(), q.as_bytes());
                hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb))
            } else {
                raw.to_lowercase().contains(q)
            };
            if !matched {
                continue;
            }
        }
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        if total >= offset && total < end {
            page.push(val);
        }
        total += 1;
    }
    let effective_offset = if offset >= total { 0 } else { offset };
    (total, page, effective_offset)
}

#[tauri::command]
pub async fn fixtures_read(app: AppHandle, save_path: String) -> Result<FixturesDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        fixtures_read_sync(&state, &save_path)
    })
    .await
    .map_err(|e| format!("fixtures task failed: {e}"))?
}

fn fixtures_read_sync(state: &AppState, save_path: &str) -> Result<FixturesDto, String> {
    let path = Path::new(save_path.trim());

    // SQLite-first when an imported snapshot matches this save.
    let (club_uid, club_name, in_game_date, comps, rows) = if let Some(snap) =
        find_matching_snapshot(state, path)
        && let Ok(cat) = state.open_catalog_ro()
        && let Some((uid_i64, cname)) = cat.managed_club(snap.id).ok().flatten()
        && let Ok(uid) = u32::try_from(uid_i64)
    {
        let comp_rows = cat
            .table_rows(snap.id, "competitions", 0, 20_000)
            .unwrap_or_default();
        let mut comps = dashboard::parse_competition_names(&comp_rows);
        if let Ok(Some(ext)) = names::load() {
            for raw in &comp_rows {
                if let Ok(v) = serde_json::from_str::<Value>(raw)
                    && let Some(id) = v["id"].as_u64()
                    && let Some(db_id) = v["database_id"]
                        .as_u64()
                        .and_then(|d| u32::try_from(d).ok())
                    && let Some(n) = ext.name(db_id)
                {
                    comps.insert(id, n.to_owned());
                }
            }
        }
        let fix_rows = cat
            .table_rows(snap.id, "fixtures", 0, 100_000)
            .unwrap_or_default();
        (uid, cname, snap.game_date, comps, fix_rows)
    } else {
        let opened = SaveFile::open(path).map_err(|e| e.to_string())?;
        let in_game_date = opened.info().game_date.map(|d| d.to_string());
        let managed = opened
            .table_limited("managed-clubs", 1)
            .map_err(|e| e.to_string())?
            .and_then(|t| squad::parse_managed_club(t.rows.first()?));
        let Some((club_uid, club_name)) = managed else {
            return Err("No human-managed club found in this save.".into());
        };
        let comps = load_competitions(&opened, state);
        let rows = opened
            .table_limited("fixtures", 100_000)
            .map_err(|e| e.to_string())?
            .map_or_default(|t| t.rows);
        (club_uid, club_name, in_game_date, comps, rows)
    };

    let (upcoming, played) = dashboard::parse_club_fixtures_with_competitions(
        &rows,
        club_uid,
        &club_name,
        in_game_date.as_deref(),
        &comps,
    );
    let club_unique_id = state
        .graphics
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .club_unique_id(i64::from(club_uid));
    Ok(FixturesDto {
        club_name: Some(club_name),
        club_uid: Some(club_uid),
        club_unique_id,
        in_game_date,
        upcoming: upcoming
            .into_iter()
            .map(|f| fixture_to_dto(f, state))
            .collect(),
        played: played
            .into_iter()
            .map(|f| fixture_to_dto(f, state))
            .collect(),
    })
}

#[tauri::command]
pub async fn compare_snapshots(
    app: AppHandle,
    old_id: i64,
    new_id: i64,
) -> Result<SnapshotDiffDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let cat = state.open_catalog_ro()?;
        let diff = cat.compare(old_id, new_id).map_err(|e| e.to_string())?;
        Ok(SnapshotDiffDto {
            old: SnapshotDto::from(diff.old),
            new: SnapshotDto::from(diff.new),
            tables: diff
                .tables
                .into_iter()
                .map(|t| TableDiffDto {
                    label: labels::label(t.table),
                    table: t.table.to_owned(),
                    key: t.key.iter().map(|&k| k.to_owned()).collect(),
                    old_imported: t.old_imported,
                    new_imported: t.new_imported,
                    comparable: t.comparable,
                    old_rows: t.old_rows,
                    new_rows: t.new_rows,
                    unchanged: t.unchanged,
                    added: t.added,
                    removed: t.removed,
                    keys_added: t.keys_added,
                    keys_removed: t.keys_removed,
                    keys_changed: t.keys_changed,
                })
                .collect(),
        })
    })
    .await
    .map_err(|e| format!("compare task failed: {e}"))?
}

#[tauri::command]
pub async fn compare_table_rows(
    app: AppHandle,
    old_id: i64,
    new_id: i64,
    table: String,
    limit: Option<u32>,
) -> Result<Vec<RowDiffDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let cat = state.open_catalog_ro()?;
        let lim = limit.unwrap_or(100).clamp(1, 500);
        let rows = cat
            .compare_rows(old_id, new_id, table.trim(), lim)
            .map_err(|e| e.to_string())?;
        Ok(rows
            .into_iter()
            .map(|r| RowDiffDto {
                key: r.key,
                name: r.name,
                change: match r.change {
                    Change::Added => "added",
                    Change::Removed => "removed",
                    Change::Changed => "changed",
                }
                .to_owned(),
                fields: r
                    .fields
                    .into_iter()
                    .map(|f| FieldChangeDto {
                        path: f.path,
                        old: f.old,
                        new: f.new,
                    })
                    .collect(),
            })
            .collect())
    })
    .await
    .map_err(|e| format!("compare rows task failed: {e}"))?
}

#[tauri::command]
pub async fn tables_list(
    app: AppHandle,
    save_id: Option<i64>,
) -> Result<Vec<TableMetaDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let cat_opt = save_id.and_then(|_| state.open_catalog_ro().ok());
        let counts: std::collections::HashMap<String, i64> = save_id
            .and_then(|sid| cat_opt.as_ref()?.table_counts(sid).ok())
            .map(|v| v.into_iter().collect())
            .unwrap_or_default();

        Ok(tables::IMPLEMENTED
            .iter()
            .map(|&name| {
                let row_count = counts
                    .get(name)
                    .or_else(|| counts.get(&name.replace('-', "_")))
                    .copied()
                    .unwrap_or(0);
                let mut columns = Vec::new();
                let mut compressed_bytes = 0u64;
                if row_count > 0
                    && let Some(sid) = save_id
                    && let Some(cat) = cat_opt.as_ref()
                    && let Ok(sample) = cat.table_rows(sid, name, 0, 1)
                    && let Some(first) = sample.first()
                {
                    // Estimate decoded footprint from first row sample so sidebar never shows 0 B / 0 cols.
                    compressed_bytes = (first.len() as u64).saturating_mul(row_count as u64) / 3;
                    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(first) {
                        columns.extend(map.keys().cloned());
                    }
                }
                TableMetaDto {
                    row_count,
                    name: name.to_owned(),
                    label: labels::label(name),
                    carries_season: name == "player-season-history",
                    compressed_bytes,
                    columns,
                }
            })
            .collect())
    })
    .await
    .map_err(|e| format!("tables list task failed: {e}"))?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn table_read(
    app: AppHandle,
    save_path: String,
    table: String,
    offset: usize,
    limit: usize,
    search: Option<String>,
    season: Option<u16>,
) -> Result<TablePageDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        table_read_sync(
            &state,
            &save_path,
            &table,
            offset,
            limit,
            search.as_deref(),
            season,
        )
    })
    .await
    .map_err(|e| format!("table read task failed: {e}"))?
}

#[allow(clippy::too_many_arguments)]
fn table_read_sync(
    state: &AppState,
    save_path: &str,
    table: &str,
    offset: usize,
    limit: usize,
    search: Option<&str>,
    season: Option<u16>,
) -> Result<TablePageDto, String> {
    let name = table.trim();
    if !tables::is_implemented(name) {
        return Err(format!("Unknown save table {name:?}"));
    }
    let lim = if limit == 0 {
        DEFAULT_TABLE_LIMIT
    } else {
        limit.min(MAX_TABLE_LIMIT)
    };
    let q = search
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    // SQLite-first: avoid re-opening and decompressing the 450 MB `.fm` file on every page flip!
    let path = Path::new(save_path.trim());
    if let Some(snap) = find_matching_snapshot(state, path)
        && let Ok(cat) = state.open_catalog_ro()
        && let Ok(counts) = cat.table_counts(snap.id)
        && let Some((_, total_in_cat)) = counts.into_iter().find(|(n, _)| n == name)
    {
        if q.is_none() && (season.is_none() || name != "player-season-history") {
            let off_u32 = u32::try_from(offset).unwrap_or(0);
            let lim_u32 = u32::try_from(lim).unwrap_or(DEFAULT_TABLE_LIMIT as u32);
            if let Ok(raw_rows) = cat.table_rows(snap.id, name, off_u32, lim_u32) {
                let page_rows: Vec<Value> = raw_rows
                    .iter()
                    .filter_map(|r| serde_json::from_str::<Value>(r).ok())
                    .collect();
                let mut columns = Vec::new();
                if let Some(Value::Object(first)) = page_rows.first() {
                    columns.extend(first.keys().cloned());
                }
                let total = total_in_cat.max(0) as usize;
                let effective_offset = if offset >= total { 0 } else { offset };
                return Ok(TablePageDto {
                    table: name.to_owned(),
                    total,
                    offset: effective_offset,
                    limit: lim,
                    columns,
                    rows: page_rows,
                    summary: format!("{} rows (SQLite catalog)", total),
                });
            }
        } else if let Ok(mut raw_rows) = cat.table_rows(snap.id, name, 0, 50_000) {
            if let (Some(yr), true) = (season, name == "player-season-history") {
                let needle_num = format!("\"season\":{yr}");
                let needle_sp = format!("\"season\": {yr}");
                raw_rows.retain(|r| r.contains(&needle_num) || r.contains(&needle_sp));
            }
            let (total, page_rows, effective_offset) =
                filter_table_page(raw_rows, q.as_deref(), offset, lim);
            let mut columns = Vec::new();
            if let Some(Value::Object(first)) = page_rows.first() {
                columns.extend(first.keys().cloned());
            }
            return Ok(TablePageDto {
                table: name.to_owned(),
                total,
                offset: effective_offset,
                limit: lim,
                columns,
                rows: page_rows,
                summary: format!("{} matching rows (SQLite catalog)", total),
            });
        }
    }

    let fetch_cap = if q.is_some() {
        50_000
    } else {
        offset.saturating_add(lim)
    };
    let opened = SaveFile::open(path).map_err(|e| e.to_string())?;
    let read = if season.is_some() && name == "player-season-history" {
        fm_core::tables::read_filtered(opened.container(), opened.info(), name, season, fetch_cap)
            .map_err(|e| e.to_string())?
    } else {
        opened
            .table_limited(name, fetch_cap)
            .map_err(|e| e.to_string())?
    }
    .ok_or_else(|| format!("Table {name:?} has no reader in this build"))?;

    let (total, page_rows, effective_offset) =
        filter_table_page(read.rows, q.as_deref(), offset, lim);

    let mut columns = Vec::new();
    if let Some(Value::Object(first)) = page_rows.first() {
        columns.extend(first.keys().cloned());
    }

    Ok(TablePageDto {
        table: name.to_owned(),
        total,
        offset: effective_offset,
        limit: lim,
        columns,
        rows: page_rows,
        summary: read.summary,
    })
}

#[tauri::command]
pub async fn newgens_read(app: AppHandle, save_path: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let gfx_roots = crate::artwork::roots(crate::artwork::configured_folder().as_deref());
        let discovered = fm_store::newgen::discover(&gfx_roots).ok().flatten();
        let path = Path::new(save_path.trim());
        let snapshot = find_matching_snapshot(&state, path);

        let packs: Vec<Value> = discovered
            .into_iter()
            .map(|p| {
                json!({
                    "path": p.path.to_string_lossy(),
                    "label": p.path.file_name().unwrap_or_default().to_string_lossy(),
                    "images": p.images,
                })
            })
            .collect();

        // Real FM NewGens have generated person IDs >= 1_900_000_000 (never misclassify real U-21s!).
        let mut newgen_rows: Vec<Value> = Vec::new();
        let mut face_unique_ids: Vec<i64> = Vec::new();
        if let Some(ref snap) = snapshot
            && let Ok(loaded) = state.ensure_players_snapshot(snap.id)
        {
            let gfx = state.graphics.read().unwrap_or_else(|e| e.into_inner());
            for p in loaded.players.iter() {
                let Some(uniq) = p.row.unique_id else {
                    continue;
                };
                if uniq < 1_900_000_000 {
                    continue;
                }
                let has_face = gfx.has_face(uniq);
                if has_face {
                    face_unique_ids.push(uniq);
                }
                let nation = p
                    .row
                    .nation_id
                    .and_then(|id| loaded.nations.get(&id).cloned())
                    .unwrap_or_default();
                newgen_rows.push(json!({
                    "uid": p.row.uid,
                    "uniqueId": uniq,
                    "name": p.row.name,
                    "clubName": p.row.club.as_deref().unwrap_or("Free Agent"),
                    "nationality": nation,
                    "position": p.row.position().to_string(),
                    "age": p.row.age.unwrap_or(0),
                    "ca": p.row.current_ability,
                    "pa": p.row.potential_ability,
                    "hasFace": has_face,
                }));
            }
        }

        Ok(json!({
            "savePath": save_path,
            "snapshotId": snapshot.as_ref().map(|s| s.id),
            "career": snapshot.as_ref().map(|s| s.save_name.clone()),
            "build": snapshot.as_ref().map(|s| s.build.clone()),
            "discoveredPacks": packs,
            "faceUniqueIds": face_unique_ids,
            "rows": newgen_rows,
        }))
    })
    .await
    .map_err(|e| format!("newgens task failed: {e}"))?
}

#[tauri::command]
pub async fn table_seasons(
    app: AppHandle,
    save_path: String,
    table: String,
) -> Result<Vec<u16>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let name = table.trim();
        if name != "player-season-history" {
            return Ok(Vec::new());
        }
        let state = app.state::<AppState>();
        let path = Path::new(save_path.trim());
        if let Some(snap) = find_matching_snapshot(&state, path)
            && let Ok(cat) = state.open_catalog_ro()
            && let Ok(rows) = cat.table_rows(snap.id, name, 0, 50_000)
        {
            let mut set = std::collections::BTreeSet::new();
            for raw in rows {
                if let Ok(v) = serde_json::from_str::<Value>(&raw)
                    && let Some(yr) = v["season"]
                        .as_u64()
                        .or_else(|| v["year"].as_u64())
                        .and_then(|n| u16::try_from(n).ok())
                {
                    set.insert(yr);
                }
            }
            if !set.is_empty() {
                return Ok(set.into_iter().rev().collect());
            }
        }
        if path.is_file() {
            let opened = SaveFile::open(path).map_err(|e| e.to_string())?;
            return fm_core::tables::seasons(opened.container(), opened.info(), name)
                .map_err(|e| e.to_string());
        }
        Ok(Vec::new())
    })
    .await
    .map_err(|e| format!("table seasons task failed: {e}"))?
}

#[tauri::command]
pub async fn fixture_match_stats_read(
    app: AppHandle,
    save_path: String,
    match_date: String,
    opponent_name: Option<String>,
) -> Result<Vec<crate::dto::FixtureMatchStatDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let path = Path::new(save_path.trim());
        let date_needle = match_date.trim();
        if date_needle.is_empty() {
            return Ok(Vec::new());
        }
        let opp_folded = opponent_name
            .as_deref()
            .map(|s| fm_store::filters::fold(s.trim()))
            .filter(|s| !s.is_empty());

        let raw_rows: Vec<String> = if let Some(snap) = find_matching_snapshot(&state, path)
            && let Ok(cat) = state.open_catalog_ro()
        {
            cat.table_rows(snap.id, "player-match-stats", 0, 50_000)
                .unwrap_or_default()
        } else if path.is_file() {
            SaveFile::open(path)
                .ok()
                .and_then(|opened| {
                    opened
                        .table_limited("player-match-stats", 50_000)
                        .ok()
                        .flatten()
                })
                .map_or_default(|t| t.rows)
        } else {
            Vec::new()
        };

        let mut stats = Vec::new();
        for raw in raw_rows {
            if !raw.contains(date_needle) {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let row_date = v["date"]
                .as_str()
                .or_else(|| v["match_date"].as_str())
                .unwrap_or("");
            if !row_date.starts_with(date_needle) {
                continue;
            }
            if let Some(ref opp) = opp_folded {
                let row_opp = v["opponent_club_name"]
                    .as_str()
                    .or_else(|| v["opponent"].as_str())
                    .map(fm_store::filters::fold)
                    .unwrap_or_default();
                if !row_opp.is_empty()
                    && !row_opp.contains(opp.as_str())
                    && !opp.contains(row_opp.as_str())
                {
                    continue;
                }
            }
            let player_name = v["player_name"]
                .as_str()
                .or_else(|| v["name"].as_str())
                .unwrap_or("Unknown")
                .to_owned();
            stats.push(crate::dto::FixtureMatchStatDto {
                player_uid: v["player_uid"].as_i64().or_else(|| v["uid"].as_i64()),
                player_name,
                position: v["position"].as_str().map(str::to_owned),
                minutes: v["minutes"].as_u64().and_then(|n| u32::try_from(n).ok()),
                goals: v["goals"].as_u64().and_then(|n| u32::try_from(n).ok()),
                assists: v["assists"].as_u64().and_then(|n| u32::try_from(n).ok()),
                rating: v["rating"].as_f64(),
                passes_completed: v["passes_completed"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok()),
                passes_attempted: v["passes_attempted"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok()),
            });
        }
        stats.sort_by(|a, b| {
            b.rating
                .unwrap_or(0.0)
                .total_cmp(&a.rating.unwrap_or(0.0))
                .then_with(|| b.minutes.unwrap_or(0).cmp(&a.minutes.unwrap_or(0)))
        });
        Ok(stats)
    })
    .await
    .map_err(|e| format!("fixture match stats task failed: {e}"))?
}

#[tauri::command]
pub async fn competitions_read(
    app: AppHandle,
    save_path: String,
) -> Result<crate::dto::CompetitionsOverviewDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let path = Path::new(save_path.trim());

        let (managed_uid, managed_name, comps, league_rows, stat_rows, snap_opt) =
            if let Some(snap) = find_matching_snapshot(&state, path)
                && let Ok(cat) = state.open_catalog_ro()
            {
                let managed = cat.managed_club(snap.id).ok().flatten();
                let comp_rows = cat
                    .table_rows(snap.id, "competitions", 0, 20_000)
                    .unwrap_or_default();
                let mut comps = dashboard::parse_competition_names(&comp_rows);
                if let Ok(Some(ext)) = names::load() {
                    for raw in &comp_rows {
                        if let Ok(v) = serde_json::from_str::<Value>(raw)
                            && let Some(id) = v["id"].as_u64()
                            && let Some(db_id) = v["database_id"]
                                .as_u64()
                                .and_then(|d| u32::try_from(d).ok())
                            && let Some(n) = ext.name(db_id)
                        {
                            comps.insert(id, n.to_owned());
                        }
                    }
                }
                let league_rows = cat
                    .table_rows(snap.id, "league-tables", 0, 500)
                    .unwrap_or_default();
                let stat_rows = cat
                    .table_rows(snap.id, "player-season-stats", 0, 30_000)
                    .unwrap_or_default();
                (
                    managed.as_ref().and_then(|(u, _)| u32::try_from(*u).ok()),
                    managed.map(|(_, n)| n),
                    comps,
                    league_rows,
                    stat_rows,
                    Some(snap),
                )
            } else {
                let opened = SaveFile::open(path).map_err(|e| e.to_string())?;
                let managed = opened
                    .table_limited("managed-clubs", 1)
                    .ok()
                    .flatten()
                    .and_then(|t| squad::parse_managed_club(t.rows.first()?));
                let comps = load_competitions(&opened, &state);
                let league_rows = opened
                    .table_limited("league-tables", 500)
                    .ok()
                    .flatten()
                    .map_or_default(|t| t.rows);
                let stat_rows = opened
                    .table_limited("player-season-stats", 30_000)
                    .ok()
                    .flatten()
                    .map_or_default(|t| t.rows);
                (
                    managed.as_ref().map(|(u, _)| *u),
                    managed.map(|(_, n)| n),
                    comps,
                    league_rows,
                    stat_rows,
                    None,
                )
            };

        let gfx = state.graphics.read().unwrap_or_else(|e| e.into_inner());
        let mut tables_out: Vec<crate::dto::CompetitionTableDto> = Vec::new();
        for (idx, raw) in league_rows.iter().enumerate() {
            let Ok(v) = serde_json::from_str::<Value>(raw) else {
                continue;
            };
            let comp_id = v["competition_id"].as_u64().or_else(|| v["id"].as_u64());
            let comp_name = v["competition_name"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| comp_id.and_then(|id| comps.get(&id).cloned()))
                .unwrap_or_else(|| {
                    comp_id.map_or_else(|| format!("League #{}", idx + 1), |id| format!("Competition #{id}"))
                });
            let Some(arr) = v["rows"].as_array() else {
                continue;
            };
            let mut contains_managed = false;
            let mut rows_out = Vec::with_capacity(arr.len());
            for (r_idx, r) in arr.iter().enumerate() {
                let stats = r.get("overall").unwrap_or(r);
                let club_uid = r["club_uid"].as_i64();
                let is_managed = managed_uid.is_some() && club_uid == managed_uid.map(i64::from);
                if is_managed {
                    contains_managed = true;
                }
                let gf = stats["goals_for"].as_i64().unwrap_or(0);
                let ga = stats["goals_against"].as_i64().unwrap_or(0);
                rows_out.push(crate::dto::CompetitionStandingRowDto {
                    position: r["position"].as_i64().unwrap_or((r_idx + 1) as i64),
                    club_uid,
                    club_unique_id: club_uid.and_then(|u| gfx.club_unique_id(u)),
                    club_name: r["club_name"]
                        .as_str()
                        .or_else(|| r["club_short_name"].as_str())
                        .unwrap_or("Unknown Club")
                        .to_owned(),
                    is_managed,
                    played: stats["played"].as_i64().unwrap_or(0),
                    won: stats["won"].as_i64().unwrap_or(0),
                    drawn: stats["drawn"].as_i64().unwrap_or(0),
                    lost: stats["lost"].as_i64().unwrap_or(0),
                    goals_for: gf,
                    goals_against: ga,
                    goal_difference: stats["goal_difference"].as_i64().unwrap_or(gf - ga),
                    points: stats["points"].as_i64().unwrap_or(0),
                });
            }
            if !rows_out.is_empty() {
                tables_out.push(crate::dto::CompetitionTableDto {
                    competition_id: comp_id,
                    competition_name: comp_name,
                    club_count: rows_out.len(),
                    contains_managed,
                    rows: rows_out,
                });
            }
        }
        drop(gfx);

        // Sort managed club's league first, then by club_count desc.
        tables_out.sort_by(|a, b| {
            b.contains_managed
                .cmp(&a.contains_managed)
                .then_with(|| b.club_count.cmp(&a.club_count))
                .then_with(|| a.competition_name.cmp(&b.competition_name))
        });

        // Build player-season-stats leaderboards enriched from active snapshot if present.
        let mut player_meta: std::collections::HashMap<i64, (Option<i64>, String, String, String)> =
            std::collections::HashMap::new();
        if let Some(ref snap) = snap_opt
            && let Ok(loaded) = state.ensure_players_snapshot(snap.id)
        {
            for p in loaded.players.iter() {
                player_meta.insert(
                    p.row.uid,
                    (
                        p.row.unique_id,
                        p.row.name.clone(),
                        p.row.club.clone().unwrap_or_else(|| "Free Agent".into()),
                        p.row.position().to_string(),
                    ),
                );
            }
        }

        let mut leaders: Vec<crate::dto::CompetitionLeaderDto> = Vec::new();
        for raw in stat_rows {
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(uid) = v["player_uid"].as_i64().or_else(|| v["uid"].as_i64()) else {
                continue;
            };
            let apps = v["appearances"]
                .as_i64()
                .or_else(|| v["apps"].as_i64())
                .unwrap_or(0);
            let mins = v["minutes"].as_i64().unwrap_or(0);
            let goals = v["goals"].as_i64().unwrap_or(0);
            let assists = v["assists"].as_i64().unwrap_or(0);
            let rating = v["average_rating"]
                .as_f64()
                .or_else(|| v["avg_rating"].as_f64())
                .or_else(|| v["rating"].as_f64());
            let xg = v["xg"].as_f64().or_else(|| v["expected_goals"].as_f64());
            if apps <= 0 && mins <= 0 && goals <= 0 && assists <= 0 {
                continue;
            }
            let (unique_id, name, club, position) = player_meta.get(&uid).cloned().unwrap_or_else(|| {
                (
                    v["unique_id"].as_i64(),
                    v["player_name"]
                        .as_str()
                        .or_else(|| v["name"].as_str())
                        .unwrap_or("Unknown")
                        .to_owned(),
                    v["club_name"].as_str().unwrap_or("—").to_owned(),
                    v["position"].as_str().unwrap_or("—").to_owned(),
                )
            });
            leaders.push(crate::dto::CompetitionLeaderDto {
                player_uid: uid,
                unique_id,
                name,
                club,
                position,
                appearances: apps,
                minutes: mins,
                goals,
                assists,
                avg_rating: rating,
                xg,
            });
        }

        let mut top_scorers = leaders.clone();
        top_scorers.sort_by(|a, b| b.goals.cmp(&a.goals).then_with(|| a.minutes.cmp(&b.minutes)));
        top_scorers.truncate(25);

        let mut top_assists = leaders.clone();
        top_assists.sort_by(|a, b| b.assists.cmp(&a.assists).then_with(|| a.minutes.cmp(&b.minutes)));
        top_assists.truncate(25);

        let mut top_rated: Vec<_> = leaders
            .into_iter()
            .filter(|l| l.avg_rating.is_some() && (l.appearances >= 3 || l.minutes >= 180))
            .collect();
        top_rated.sort_by(|a, b| {
            b.avg_rating
                .unwrap_or(0.0)
                .total_cmp(&a.avg_rating.unwrap_or(0.0))
                .then_with(|| b.minutes.cmp(&a.minutes))
        });
        top_rated.truncate(25);

        Ok(crate::dto::CompetitionsOverviewDto {
            managed_club_uid: managed_uid,
            managed_club_name: managed_name,
            tables: tables_out,
            top_scorers,
            top_assists,
            top_rated,
        })
    })
    .await
    .map_err(|e| format!("competitions task failed: {e}"))?
}

#[cfg(test)]
mod table_page_tests {
    use super::*;

    #[test]
    fn streaming_filter_skips_bad_json_and_clamps_offset() {
        let rows = vec![
            r#"{"name":"Alice"}"#.to_owned(),
            "not-json".to_owned(),
            r#"{"name":"Bob"}"#.to_owned(),
            r#"{"name":"Alicia"}"#.to_owned(),
        ];
        let (total, page, off) = filter_table_page(rows.clone(), Some("ali"), 0, 1);
        assert_eq!(total, 2);
        assert_eq!(page.len(), 1);
        assert_eq!(off, 0);

        let (total2, page2, off2) = filter_table_page(rows, Some("ali"), 99, 10);
        assert_eq!(total2, 2);
        assert!(page2.is_empty());
        assert_eq!(off2, 0);
    }
}
