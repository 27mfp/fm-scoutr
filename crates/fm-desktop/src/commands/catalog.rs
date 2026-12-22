//! Windowed Clubs & Staff catalog queries, single-row profile reads, and club notes.

use std::collections::HashSet;

use fm_store::CatalogTable;
use fm_store::filters::fold;
use fm_store::notes::{self, NoteKind};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, State};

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
                extra: None,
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

fn batch_enrich_clubs(
    cat: &fm_store::Catalog,
    save_id: i64,
    uids: &HashSet<i64>,
) -> std::collections::HashMap<i64, Value> {
    use std::collections::HashMap;
    let mut out: HashMap<i64, Value> = HashMap::with_capacity(uids.len());
    if uids.is_empty() {
        return out;
    }

    // 1. Single-pass finances index (typically ~223 rows = <1 ms).
    type FinSnap = (String, Option<i64>, Option<i64>, Option<i64>);
    let mut latest_fin: HashMap<i64, FinSnap> = HashMap::new();
    if let Ok(fin_rows) = cat.table_rows(save_id, "finances", 0, 50_000) {
        for raw in fin_rows {
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(cid) = v["club_uid"].as_i64() else {
                continue;
            };
            if !uids.contains(&cid) {
                continue;
            }
            let month = v["month"].as_str().unwrap_or("").to_owned();
            let balance = v["balance"].as_i64();
            let tb = v["transfer_budget_remaining"]
                .as_i64()
                .or_else(|| v["transfer_budget_allocated"].as_i64())
                .or_else(|| v["transfer_budget"].as_i64());
            let wb = v["wage_budget_weekly"]
                .as_i64()
                .or_else(|| v["wage_budget"].as_i64());
            match latest_fin.get(&cid) {
                Some((prev_m, _, _, _)) if prev_m.as_str() > month.as_str() => {}
                _ => {
                    latest_fin.insert(cid, (month, balance, tb, wb));
                }
            }
        }
    }

    // 2. Single-pass stadiums index (avoids 200x full-table stadium scans!).
    let mut stadium_by_club: HashMap<i64, (Option<String>, Option<i64>)> = HashMap::new();
    if let Ok(stad_rows) = cat.table_rows(save_id, "stadiums", 0, 50_000) {
        for raw in stad_rows {
            let Ok(st) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let owner = st["owner_club_uid"].as_i64();
            let home_match = st["home_club_uids"].as_array().and_then(|arr| {
                arr.iter()
                    .filter_map(Value::as_i64)
                    .find(|id| uids.contains(id))
            });
            let target_cid = owner.filter(|id| uids.contains(id)).or(home_match);
            if let Some(cid) = target_cid {
                stadium_by_club.entry(cid).or_insert_with(|| {
                    (
                        st["name"].as_str().map(str::to_owned),
                        st["total_capacity"]
                            .as_i64()
                            .or_else(|| st["capacity"].as_i64()),
                    )
                });
            }
        }
    }

    // 3. Single-pass club metadata (gender + fallback budgets) only for requested UIDs.
    type ClubMeta = (Option<&'static str>, Option<i64>, Option<i64>, Option<i64>);
    let mut club_meta: HashMap<i64, ClubMeta> = HashMap::new();
    if let Ok(club_rows) = cat.table_rows(save_id, "clubs", 0, 50_000) {
        for raw in club_rows {
            let Ok(club) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(cid) = club["uid"].as_i64() else {
                continue;
            };
            if !uids.contains(&cid) {
                continue;
            }
            let fin = club.get("finances").unwrap_or(&club);
            let bal = fin
                .get("balance")
                .and_then(Value::as_i64)
                .or_else(|| club.get("balance").and_then(Value::as_i64));
            let tb = fin
                .get("transfer_budget")
                .and_then(Value::as_i64)
                .or_else(|| club.get("transfer_budget").and_then(Value::as_i64));
            let wb = fin
                .get("wage_budget")
                .and_then(Value::as_i64)
                .or_else(|| club.get("wage_budget").and_then(Value::as_i64));
            let gender = match club
                .get("gender_code")
                .and_then(Value::as_i64)
                .or_else(|| club.get("gender").and_then(Value::as_i64))
            {
                Some(0) => Some("men"),
                Some(1) => Some("women"),
                _ => club.get("gender").and_then(Value::as_str).map(|s| {
                    if s.to_ascii_lowercase().contains("wom")
                        || s.to_ascii_lowercase().contains("fem")
                    {
                        "women"
                    } else {
                        "men"
                    }
                }),
            };
            club_meta.insert(cid, (gender, bal, tb, wb));
        }
    }

    for &cid in uids {
        let (_, f_bal, f_tb, f_wb) = latest_fin.get(&cid).cloned().unwrap_or_default();
        let (gender, c_bal, c_tb, c_wb) = club_meta.get(&cid).copied().unwrap_or_default();
        let (stadium_name, stadium_capacity) =
            stadium_by_club.get(&cid).cloned().unwrap_or((None, None));
        out.insert(
            cid,
            json!({
                "gender": gender,
                "balance": f_bal.or(c_bal),
                "transferBudget": f_tb.or(c_tb),
                "wageBudget": f_wb.or(c_wb),
                "stadiumName": stadium_name,
                "stadiumCapacity": stadium_capacity,
            }),
        );
    }
    out
}

#[allow(dead_code)]
fn enrich_club_row(cat: &fm_store::Catalog, save_id: i64, uid: i64) -> Option<Value> {
    let raw = cat.club_profile(save_id, uid).ok()??;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let club = v.get("club").unwrap_or(&v);
    let fin = club.get("finances").unwrap_or(club);

    let latest_fin = v
        .get("finances")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().max_by_key(|f| f["month"].as_str().unwrap_or("")));
    let latest_balance = latest_fin
        .and_then(|last| last["balance"].as_i64())
        .or_else(|| fin.get("balance").and_then(Value::as_i64))
        .or_else(|| club.get("balance").and_then(Value::as_i64));
    let transfer_budget = latest_fin
        .and_then(|last| {
            last["transfer_budget_remaining"]
                .as_i64()
                .or_else(|| last["transfer_budget_allocated"].as_i64())
                .or_else(|| last["transfer_budget"].as_i64())
        })
        .or_else(|| fin.get("transfer_budget").and_then(Value::as_i64))
        .or_else(|| club.get("transfer_budget").and_then(Value::as_i64));
    let wage_budget = latest_fin
        .and_then(|last| {
            last["wage_budget_weekly"]
                .as_i64()
                .or_else(|| last["wage_budget"].as_i64())
        })
        .or_else(|| fin.get("wage_budget").and_then(Value::as_i64))
        .or_else(|| club.get("wage_budget").and_then(Value::as_i64));
    let gender = match club
        .get("gender_code")
        .and_then(Value::as_i64)
        .or_else(|| club.get("gender").and_then(Value::as_i64))
    {
        Some(0) => Some("men"),
        Some(1) => Some("women"),
        _ => club.get("gender").and_then(Value::as_str).map(|s| {
            if s.to_ascii_lowercase().contains("wom") || s.to_ascii_lowercase().contains("fem") {
                "women"
            } else {
                "men"
            }
        }),
    };
    let (stadium_name, stadium_capacity) = v
        .get("stadiums")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .map(|st| {
            (
                st["name"].as_str().map(str::to_owned),
                st["total_capacity"]
                    .as_i64()
                    .or_else(|| st["capacity"].as_i64()),
            )
        })
        .unwrap_or((None, None));

    Some(json!({
        "gender": gender,
        "balance": latest_balance,
        "transferBudget": transfer_budget,
        "wageBudget": wage_budget,
        "stadiumName": stadium_name,
        "stadiumCapacity": stadium_capacity,
    }))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn clubs_query(
    app: AppHandle,
    save_id: i64,
    search: String,
    nation: Option<String>,
    gender: Option<String>,
    sort_by: Option<String>,
    sort_dir: Option<String>,
    offset: usize,
    limit: usize,
) -> Result<CatalogQueryRes, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let table = state.ensure_clubs_snapshot(save_id)?;
        let mut filters: Vec<(usize, &str)> = Vec::new();
        if let Some(ref n) = nation {
            filters.push((2, n.as_str()));
        }
        let mut res = query_catalog_table(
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
        )?;
        // Batch-enrich the visible windowed page (<= 200 rows) in a single pass (avoids 200x stadium/affiliate scans).
        if let Ok(cat) = state.open_catalog_ro() {
            let page_uids: HashSet<i64> = res.rows.iter().map(|r| r.uid).collect();
            let mut enriched = batch_enrich_clubs(&cat, save_id, &page_uids);
            for row in &mut res.rows {
                row.extra = enriched.remove(&row.uid);
            }
        }
        if let Some(g) = gender
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        {
            let target = g.to_ascii_lowercase();
            res.rows.retain(|r| {
                r.extra
                    .as_ref()
                    .and_then(|e| e["gender"].as_str())
                    .is_some_and(|rg| rg.eq_ignore_ascii_case(&target))
            });
        }
        Ok(res)
    })
    .await
    .map_err(|e| format!("clubs query task failed: {e}"))?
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

fn enrich_staff_row(
    cat: &fm_store::Catalog,
    save_id: i64,
    uid: i64,
    nations_map: &std::collections::HashMap<i64, String>,
) -> Option<Value> {
    let raw = cat.staff_profile(save_id, uid).ok()??;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let nation = v
        .get("nationality")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            v.get("nation_id")
                .or_else(|| v.get("nationality_id"))
                .and_then(Value::as_i64)
                .and_then(|id| nations_map.get(&id).cloned())
        });
    let contract = v.get("contract").unwrap_or(&v);
    let wage = contract
        .get("wage")
        .or_else(|| v.get("wage"))
        .and_then(Value::as_i64);
    let contract_end = contract
        .get("end")
        .or_else(|| contract.get("end_date"))
        .or_else(|| v.get("contract_end"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some(json!({
        "nation": nation,
        "wage": wage,
        "contractEnd": contract_end,
    }))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn staff_query(
    app: AppHandle,
    save_id: i64,
    search: String,
    club: Option<String>,
    job: Option<String>,
    sort_by: Option<String>,
    sort_dir: Option<String>,
    offset: usize,
    limit: usize,
) -> Result<CatalogQueryRes, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let table = state.ensure_staff_snapshot(save_id)?;
        let mut filters: Vec<(usize, &str)> = Vec::new();
        if let Some(ref c) = club {
            filters.push((1, c.as_str()));
        }
        if let Some(ref j) = job {
            filters.push((2, j.as_str()));
        }
        let mut res = query_catalog_table(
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
        )?;
        // Enrich only the visible windowed page (<= 200 rows) with nationality, wage, and contract end.
        if let Ok(cat) = state.open_catalog_ro() {
            let nations_map = nations::for_snapshot(&cat, save_id).unwrap_or_default();
            for row in &mut res.rows {
                row.extra = enrich_staff_row(&cat, save_id, row.uid, &nations_map);
            }
        }
        Ok(res)
    })
    .await
    .map_err(|e| format!("staff query task failed: {e}"))?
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
