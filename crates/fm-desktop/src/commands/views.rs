//! Fixtures, Snapshot Comparison, Native Tables browser, and NewGens views.

use std::path::Path;

use fm_core::{SaveFile, tables};
use serde_json::{Value, json};
use tauri::State;

use crate::commands::dashboard::{fixture_to_dto, load_competitions};
use crate::domain::{dashboard, labels, squad};
use crate::dto::{
    FixturesDto, SnapshotDiffDto, SnapshotDto, TableDiffDto, TableMetaDto, TablePageDto,
};
use crate::state::AppState;

const MAX_TABLE_LIMIT: usize = 500;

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
const DEFAULT_TABLE_LIMIT: usize = 100;

#[tauri::command]
pub fn fixtures_read(state: State<'_, AppState>, save_path: String) -> Result<FixturesDto, String> {
    let opened = SaveFile::open(Path::new(save_path.trim())).map_err(|e| e.to_string())?;
    let in_game_date = opened.info().game_date.map(|d| d.to_string());
    let managed = opened
        .table_limited("managed-clubs", 1)
        .map_err(|e| e.to_string())?
        .and_then(|t| squad::parse_managed_club(t.rows.first()?));
    let Some((club_uid, club_name)) = managed else {
        return Err("No human-managed club found in this save.".into());
    };
    let comps = load_competitions(&opened, &state);
    let rows = opened
        .table_limited("fixtures", 100_000)
        .map_err(|e| e.to_string())?
        .map_or_default(|t| t.rows);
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
            .map(|f| fixture_to_dto(f, &state))
            .collect(),
        played: played
            .into_iter()
            .map(|f| fixture_to_dto(f, &state))
            .collect(),
    })
}

#[tauri::command]
pub fn compare_snapshots(
    state: State<'_, AppState>,
    old_id: i64,
    new_id: i64,
) -> Result<SnapshotDiffDto, String> {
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
}

#[tauri::command]
pub fn tables_list(
    state: State<'_, AppState>,
    save_id: Option<i64>,
) -> Result<Vec<TableMetaDto>, String> {
    let counts: std::collections::HashMap<String, i64> = save_id
        .and_then(|sid| state.open_catalog_ro().ok()?.table_counts(sid).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default();
    Ok(tables::IMPLEMENTED
        .iter()
        .map(|&name| TableMetaDto {
            row_count: counts
                .get(name)
                .or_else(|| counts.get(&name.replace('-', "_")))
                .copied()
                .unwrap_or(0),
            name: name.to_owned(),
            label: labels::label(name),
            carries_season: name == "player-season-history",
        })
        .collect())
}

#[tauri::command]
pub fn table_read(
    save_path: String,
    table: String,
    offset: usize,
    limit: usize,
    search: Option<String>,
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
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let fetch_cap = if q.is_some() {
        50_000
    } else {
        offset.saturating_add(lim)
    };
    let opened = SaveFile::open(Path::new(save_path.trim())).map_err(|e| e.to_string())?;
    let read = opened
        .table_limited(name, fetch_cap)
        .map_err(|e| e.to_string())?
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
pub fn newgens_read(state: State<'_, AppState>, save_path: String) -> Result<Value, String> {
    let gfx_roots = crate::artwork::roots(crate::artwork::configured_folder().as_deref());
    let discovered = fm_store::newgen::discover(&gfx_roots).ok().flatten();
    let path = Path::new(save_path.trim());
    let canon = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned();

    let snapshot = if state.catalog_path.exists() {
        state
            .open_catalog_ro()
            .ok()
            .and_then(|c| c.snapshots().ok()?.into_iter().find(|s| s.source == canon))
    } else {
        None
    };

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

    let face_unique_ids: Vec<i64> = if let Some(ref snap) = snapshot
        && let Ok(loaded) = state.ensure_players_snapshot(snap.id)
    {
        let gfx = state.graphics.read().unwrap_or_else(|e| e.into_inner());
        loaded
            .players
            .iter()
            .filter_map(|p| {
                let uid = p.row.unique_id?;
                let age_ok = p.row.age.is_some_and(|a| a <= 21);
                if (uid >= 1_900_000_000 || age_ok) && gfx.has_face(uid) {
                    Some(uid)
                } else {
                    None
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(json!({
        "savePath": save_path,
        "snapshotId": snapshot.as_ref().map(|s| s.id),
        "career": snapshot.as_ref().map(|s| s.save_name.clone()),
        "build": snapshot.as_ref().map(|s| s.build.clone()),
        "discoveredPacks": packs,
        "faceUniqueIds": face_unique_ids,
    }))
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
