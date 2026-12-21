//! Windowed Clubs & Staff catalog queries, single-row profile reads, and club notes.

use std::collections::HashSet;

use fm_store::CatalogTable;
use fm_store::filters::fold;
use fm_store::notes::{self, NoteKind};
use tauri::State;

use crate::domain::{nations, profiles};
use crate::dto::{
    CatalogQueryRes, CatalogRowDto, ClubProfileDto, ClubStaffItemDto, ClubSummaryDto, KeyValueDto,
    ProfileGroupDto, StaffProfileDto,
};
use crate::state::AppState;

const MAX_PAGE_LIMIT: usize = 500;
const DEFAULT_PAGE_LIMIT: usize = 100;
const MAX_FTS: u32 = 200_000;

#[allow(clippy::too_many_arguments)]
fn query_catalog_table(
    state: &AppState,
    save_id: i64,
    kind: &str,
    table: &CatalogTable,
    search: &str,
    col_filters: &[(usize, &str)],
    sort_by: Option<&str>,
    sort_dir: Option<&str>,
    offset: usize,
    limit: usize,
) -> Result<CatalogQueryRes, String> {
    let query = search.trim();
    let fts: Option<HashSet<i64>> = if !query.is_empty() {
        let cat = state.open_catalog_ro()?;
        let uids = cat
            .search_kind(save_id, kind, query, MAX_FTS)
            .map_err(|e| e.to_string())?;
        Some(uids.into_iter().collect())
    } else {
        None
    };

    let folded_q = fold(query);
    let active_filters: Vec<(usize, String)> = col_filters
        .iter()
        .filter_map(|&(col, val)| {
            let folded = fold(val.trim());
            (!folded.is_empty()).then_some((col, folded))
        })
        .collect();

    let mut indices: Vec<usize> = (0..table.rows.len())
        .filter(|&i| {
            let r = &table.rows[i];
            for (col, needle) in &active_filters {
                let cell = r.cells.get(*col).and_then(|c| c.as_deref()).unwrap_or("");
                if !fold(cell).contains(needle.as_str()) {
                    return false;
                }
            }
            if query.is_empty() {
                return true;
            }
            if fts.as_ref().is_some_and(|set| set.contains(&r.uid)) {
                return true;
            }
            r.cells
                .iter()
                .flatten()
                .any(|cell| fold(cell).contains(&folded_q))
        })
        .collect();

    if let Some(col_key) = sort_by {
        let col_idx = col_key.parse::<usize>().ok().or_else(|| {
            table
                .headers
                .iter()
                .position(|h| h.eq_ignore_ascii_case(col_key))
        });
        if let Some(ci) = col_idx {
            let desc = sort_dir.is_some_and(|d| d.eq_ignore_ascii_case("desc"));
            indices.sort_by(|&a, &b| {
                let ca = table.rows[a].cells.get(ci).and_then(|c| c.as_deref());
                let cb = table.rows[b].cells.get(ci).and_then(|c| c.as_deref());
                let ord = match (
                    ca.and_then(|s| s.parse::<i64>().ok()),
                    cb.and_then(|s| s.parse::<i64>().ok()),
                ) {
                    (Some(na), Some(nb)) => na.cmp(&nb),
                    _ => ca
                        .unwrap_or("")
                        .to_lowercase()
                        .cmp(&cb.unwrap_or("").to_lowercase()),
                };
                if desc { ord.reverse() } else { ord }
            });
        }
    }

    let total = table.rows.len();
    let filtered = indices.len();
    let lim = if limit == 0 {
        DEFAULT_PAGE_LIMIT
    } else {
        limit.min(MAX_PAGE_LIMIT)
    };
    let off = offset.min(filtered);

    let rows = indices
        .into_iter()
        .skip(off)
        .take(lim)
        .map(|ord| {
            let r = &table.rows[ord];
            CatalogRowDto {
                ordinal: ord as i64,
                uid: r.uid,
                unique_id: r.unique_id,
                club_uid: r.club_uid,
                cells: r.cells.clone(),
            }
        })
        .collect();

    Ok(CatalogQueryRes {
        total,
        filtered,
        headers: table.headers.iter().map(|&h| h.to_owned()).collect(),
        rows,
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn clubs_query(
    state: State<'_, AppState>,
    save_id: i64,
    search: String,
    nation: Option<String>,
    sort_by: Option<String>,
    sort_dir: Option<String>,
    offset: usize,
    limit: usize,
) -> Result<CatalogQueryRes, String> {
    let table = state.ensure_clubs_snapshot(save_id)?;
    let mut filters: Vec<(usize, &str)> = Vec::new();
    if let Some(ref n) = nation {
        filters.push((2, n.as_str()));
    }
    query_catalog_table(
        &state,
        save_id,
        "clubs",
        &table,
        &search,
        &filters,
        sort_by.as_deref(),
        sort_dir.as_deref(),
        offset,
        limit,
    )
}

#[tauri::command]
pub fn club_profile_get(
    state: State<'_, AppState>,
    save_id: i64,
    uid: i64,
) -> Result<ClubProfileDto, String> {
    let cat = state.open_catalog_ro()?;
    let snap = cat.snapshot(save_id).map_err(|e| e.to_string())?;
    let raw = cat
        .club_profile(save_id, uid)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Club uid {uid} not found in snapshot {save_id}"))?;
    let nations_map = nations::for_snapshot(&cat, save_id).unwrap_or_default();
    let mapped = nations::profile_json(raw, &nations_map);
    let prefs = state
        .prefs
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let (summary, staff_roster, groups) = profiles::parse_club_profile(&mapped, &prefs)?;
    let notes_store = notes::load_from(&notes::data_path());
    let note = notes_store
        .get(&snap.save_name, NoteKind::Club, uid)
        .unwrap_or("")
        .to_owned();

    Ok(ClubProfileDto {
        save_id,
        uid,
        unique_id: summary.unique_id,
        name: summary.name.clone(),
        summary: ClubSummaryDto {
            name: summary.name,
            short_name: summary.short_name,
            nation: summary.nation,
            reputation: summary.reputation,
            gender: summary.gender,
            latest_balance: summary.latest_balance,
            transfer_budget: summary.transfer_budget,
            wage_budget: summary.wage_budget,
            stadium_name: summary.stadium_name,
            stadium_capacity: summary.stadium_capacity,
            staff_count: summary.staff_count,
        },
        staff_roster: staff_roster
            .into_iter()
            .map(|s| ClubStaffItemDto {
                uid: s.uid,
                unique_id: s.unique_id,
                name: s.name,
                job: s.job,
                age: s.age,
                ca: s.ca,
                pa: s.pa,
                wage: s.wage,
                contract_end: s.contract_end,
            })
            .collect(),
        groups: groups
            .into_iter()
            .map(|g| ProfileGroupDto {
                title: g.title,
                fields: g
                    .fields
                    .into_iter()
                    .map(|f| KeyValueDto {
                        label: f.label,
                        value: f.value,
                        note: f.note,
                    })
                    .collect(),
            })
            .collect(),
        note,
        raw_json: mapped,
    })
}

#[tauri::command]
pub fn club_note_save(career: String, uid: i64, note: String) -> Result<(), String> {
    let path = notes::data_path();
    let mut store = notes::try_load_from(&path)?;
    store.set(career.trim(), NoteKind::Club, uid, note);
    notes::save_to(&path, &store).map_err(|e| e.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn staff_query(
    state: State<'_, AppState>,
    save_id: i64,
    search: String,
    club: Option<String>,
    job: Option<String>,
    sort_by: Option<String>,
    sort_dir: Option<String>,
    offset: usize,
    limit: usize,
) -> Result<CatalogQueryRes, String> {
    let table = state.ensure_staff_snapshot(save_id)?;
    let mut filters: Vec<(usize, &str)> = Vec::new();
    if let Some(ref c) = club {
        filters.push((1, c.as_str()));
    }
    if let Some(ref j) = job {
        filters.push((2, j.as_str()));
    }
    query_catalog_table(
        &state,
        save_id,
        "staff",
        &table,
        &search,
        &filters,
        sort_by.as_deref(),
        sort_dir.as_deref(),
        offset,
        limit,
    )
}

#[tauri::command]
pub fn staff_profile_get(
    state: State<'_, AppState>,
    save_id: i64,
    ordinal: i64,
    uid: i64,
) -> Result<StaffProfileDto, String> {
    let cat = state.open_catalog_ro()?;
    let raw = cat
        .staff_profile(save_id, uid)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Staff uid {uid} not found in snapshot {save_id}"))?;
    let nations_map = nations::for_snapshot(&cat, save_id).unwrap_or_default();
    let mapped = nations::profile_json(raw, &nations_map);
    let prefs = state
        .prefs
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let parsed = profiles::parse_staff_profile(&mapped, &prefs)?;

    Ok(StaffProfileDto {
        save_id,
        ordinal,
        uid,
        unique_id: parsed.unique_id,
        name: parsed.name,
        job: parsed.job,
        club_name: parsed.club_name,
        club_uid: parsed.club_uid,
        nation: parsed.nation,
        wage: parsed.wage,
        contract_end: parsed.contract_end,
        ca: parsed.ca,
        pa: parsed.pa,
        age: parsed.age,
        groups: parsed
            .groups
            .into_iter()
            .map(|g| ProfileGroupDto {
                title: g.title,
                fields: g
                    .fields
                    .into_iter()
                    .map(|f| KeyValueDto {
                        label: f.label,
                        value: f.value,
                        note: f.note,
                    })
                    .collect(),
            })
            .collect(),
        raw_json: mapped,
    })
}
