//! Full NewGen realistic face manager IPC commands backed directly by `fm_store::newgen`
//! (complete parity with GPUI `crates/fm-app/src/app/newgen/mod.rs` and #313/#415).

use std::collections::{BTreeMap, HashMap};
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fm_store::Catalog;
use fm_store::newgen::{self, Action};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::state::{AppState, StagedNewGenPlan};

const MAX_MANIFEST: u64 = 32 * 1024 * 1024;
static PLAN_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredPackDto {
    pub path: String,
    pub label: String,
    pub images: usize,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGenSummaryDto {
    #[serde(alias = "total_players")]
    pub total_players: usize,
    pub verified: usize,
    pub unknown: usize,
    pub images: usize,
    pub assigned: usize,
    pub manual: usize,
    pub unassigned: usize,
    #[serde(alias = "clubs_assigned_total", default)]
    pub clubs_assigned_total: BTreeMap<String, [usize; 2]>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGenManagedRowDto {
    pub unique_id: u32,
    pub name: String,
    pub sex: String,
    pub face: Option<String>,
    pub manual: bool,
    pub club_uid: Option<i64>,
    pub club_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGenClubCoverageDto {
    pub club_uid: Option<i64>,
    pub club_name: String,
    pub total: usize,
    pub verified: usize,
    pub assigned: usize,
    pub unknown: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGenScanDto {
    pub snapshot_id: i64,
    pub pack_path: String,
    pub manifest_path: String,
    pub summary: NewGenSummaryDto,
    pub rows: Vec<NewGenManagedRowDto>,
    pub clubs: Vec<NewGenClubCoverageDto>,
    pub offset: usize,
    pub limit: usize,
    pub sync_would_change: Option<bool>,
    pub sync_switch_career: Option<bool>,
    pub sync_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGenTeamCoverageDto {
    pub team_id: Option<u32>,
    pub team_slot: String,
    pub total: usize,
    pub verified: usize,
    pub assigned: usize,
    pub unknown: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGenPlanDto {
    pub plan_id: String,
    pub mutation: String,
    pub switch_career: bool,
    pub would_change: bool,
    pub result: Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGenApplyOutcomeDto {
    pub mutation: String,
    pub graphics_changed: bool,
    pub restored: bool,
    pub changed: u64,
    pub result: Value,
}

fn roster_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let fail = |error: std::io::Error| error.to_string();
    let meta = path.symlink_metadata().map_err(fail)?;
    if !meta.is_file() || meta.len() > MAX_MANIFEST {
        return Err("Choose a regular manifest file (up to 32 MiB).".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(fail)?
        .take(MAX_MANIFEST + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() as u64 > MAX_MANIFEST {
        return Err("The manifest changed while being read.".into());
    }
    Ok(bytes)
}

pub(crate) fn validate_relative_png(pack: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(pack).ok()?;
    let mut checked = pack.to_path_buf();
    if checked.symlink_metadata().ok()?.file_type().is_symlink() {
        return None;
    }
    let mut pieces = Vec::new();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return None;
        };
        checked.push(name);
        if checked.symlink_metadata().ok()?.file_type().is_symlink() {
            return None;
        }
        let piece = name.to_str()?;
        if piece.starts_with('.')
            || piece.ends_with(['.', ' '])
            || piece
                .chars()
                .any(|c| c.is_control() || "<>:&\"'\\|?*".contains(c))
        {
            return None;
        }
        pieces.push(piece);
    }
    let meta = checked.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 || checked.extension()?.to_str()? != "png" {
        return None;
    }
    let (width, height) = image::ImageReader::with_format(
        std::io::BufReader::new(std::fs::File::open(checked).ok()?),
        image::ImageFormat::Png,
    )
    .into_dimensions()
    .ok()?;
    (width <= 2048 && height <= 2048).then(|| pieces.join("/"))
}

fn parse_mutation_action<'a>(
    mutation: &str,
    unique_id: Option<u32>,
    face: Option<&'a str>,
    replace: bool,
    activate: bool,
    preview_mode: bool,
) -> Result<Action<'a>, String> {
    match mutation {
        "import" => Ok(Action::Import),
        "import_discovered" => Ok(Action::ImportDiscovered),
        "assign_all" | "stage" => Ok(Action::AssignAll),
        "assign" => {
            let uid = unique_id.ok_or_else(|| "unique_id is required for assign".to_owned())?;
            let f = face
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "face relative path is required for assign".to_owned())?;
            Ok(Action::Assign {
                unique_id: uid,
                face: f,
                replace,
            })
        }
        "sync" => {
            if preview_mode {
                Ok(Action::Preview)
            } else {
                Ok(Action::Sync { activate })
            }
        }
        "restore" => Ok(Action::Restore),
        other => Err(format!("Unknown NewGen mutation {other:?}")),
    }
}

#[tauri::command]
pub async fn newgen_discover_packs() -> Result<Vec<DiscoveredPackDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let gfx_roots = crate::artwork::roots(crate::artwork::configured_folder().as_deref());
        let found = newgen::discover(&gfx_roots).map_err(|e| e.to_string())?;
        Ok(found
            .into_iter()
            .map(|p| DiscoveredPackDto {
                label: p
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.path.to_string_lossy().into_owned()),
                path: p.path.to_string_lossy().into_owned(),
                images: p.images,
            })
            .collect())
    })
    .await
    .map_err(|e| format!("newgen discover task failed: {e}"))?
}

#[tauri::command]
pub async fn newgen_choose_manifest(app: AppHandle) -> Result<Option<String>, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Choose Verified NewGen Manifest (JSON)")
        .add_filter("JSON Manifest", &["json"])
        .blocking_pick_file();
    let Some(fp) = picked else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|e| format!("Invalid manifest path: {e}"))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn newgen_choose_pack(app: AppHandle) -> Result<Option<String>, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Choose NewGen Facepack Folder")
        .blocking_pick_folder();
    let Some(fp) = picked else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|e| format!("Invalid pack folder path: {e}"))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn newgen_choose_face(
    app: AppHandle,
    pack_path: String,
) -> Result<Option<String>, String> {
    let pack = PathBuf::from(pack_path.trim());
    if !pack.is_dir() {
        return Err("Choose a valid facepack folder first.".into());
    }
    let picked = app
        .dialog()
        .file()
        .set_title("Choose Replacement PNG Portrait Inside Facepack")
        .set_directory(&pack)
        .add_filter("PNG Portrait", &["png"])
        .blocking_pick_file();
    let Some(fp) = picked else {
        return Ok(None);
    };
    let path = fp
        .into_path()
        .map_err(|e| format!("Invalid face path: {e}"))?;
    let rel = validate_relative_png(&pack, &path).ok_or_else(|| {
        "Choose a valid PNG image (<= 2048x2048, <= 16 MiB, no symlinks) inside the selected pack folder."
            .to_owned()
    })?;
    Ok(Some(rel))
}

#[tauri::command]
pub async fn newgen_scan(
    app: AppHandle,
    snapshot_id: i64,
    pack_path: String,
    manifest_path: String,
    offset: Option<usize>,
    limit: Option<usize>,
) -> Result<NewGenScanDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let pack = PathBuf::from(pack_path.trim());
        let manifest = PathBuf::from(manifest_path.trim());
        let off = offset.unwrap_or(0);
        let lim = limit.unwrap_or(50).clamp(1, 500);

        let status_val = newgen::run(
            &state.catalog_path,
            &pack,
            &manifest,
            snapshot_id,
            Action::Status,
            false,
        )
        .map_err(|e| e.to_string())?;
        let summary: NewGenSummaryDto =
            serde_json::from_value(status_val).map_err(|e| e.to_string())?;

        let mut list_val = newgen::run(
            &state.catalog_path,
            &pack,
            &manifest,
            snapshot_id,
            Action::List {
                offset: off,
                limit: lim,
            },
            false,
        )
        .map_err(|e| e.to_string())?;

        #[derive(Deserialize)]
        struct RawRow {
            unique_id: u32,
            sex: String,
            face: Option<String>,
            manual: bool,
            club_uid: Option<i64>,
        }
        let raw_rows: Vec<RawRow> =
            serde_json::from_value(list_val["rows"].take()).map_err(|e| e.to_string())?;

        let mut names: HashMap<u32, (String, Option<String>)> = HashMap::new();
        let mut clubs_map: BTreeMap<Option<i64>, (String, usize, usize, usize)> = BTreeMap::new();
        if let Ok(loaded) = state.ensure_players_snapshot(snapshot_id) {
            for p in loaded.players.iter() {
                let entry = clubs_map
                    .entry(p.row.club_uid)
                    .or_insert_with(|| (String::new(), 0, 0, 0));
                entry.1 += 1;
                if entry.0.is_empty()
                    && let Some(cname) = &p.row.club
                {
                    entry.0 = cname.clone();
                }
                if let Some(id) = p.row.unique_id.and_then(|id| u32::try_from(id).ok()) {
                    names.insert(id, (p.row.name.clone(), p.row.club.clone()));
                }
            }
        }
        for (key, &[assigned, verified]) in &summary.clubs_assigned_total {
            let entry = clubs_map
                .entry(key.parse().ok())
                .or_insert_with(|| (String::new(), 0, 0, 0));
            entry.2 = verified;
            entry.3 = assigned;
        }

        let rows: Vec<NewGenManagedRowDto> = raw_rows
            .into_iter()
            .map(|r| {
                let (name, club_name) = names
                    .remove(&r.unique_id)
                    .unwrap_or_else(|| (format!("UID {}", r.unique_id), None));
                NewGenManagedRowDto {
                    unique_id: r.unique_id,
                    name,
                    sex: r.sex,
                    face: r.face,
                    manual: r.manual,
                    club_uid: r.club_uid,
                    club_name,
                }
            })
            .collect();

        let mut clubs: Vec<NewGenClubCoverageDto> = clubs_map
            .into_iter()
            .filter(|(_, (_, _, verified, _))| *verified > 0)
            .map(
                |(club_uid, (name, total, verified, assigned))| NewGenClubCoverageDto {
                    club_uid,
                    club_name: if name.is_empty() {
                        "Free Agent / Unattached".into()
                    } else {
                        name
                    },
                    total,
                    verified,
                    assigned,
                    unknown: total.saturating_sub(verified),
                },
            )
            .collect();
        clubs.sort_by(|a, b| {
            b.verified
                .cmp(&a.verified)
                .then_with(|| a.club_name.cmp(&b.club_name))
        });

        let (sync_would_change, sync_switch_career, sync_error) =
            if summary.images > 0 && summary.verified > 0 {
                match newgen::run(
                    &state.catalog_path,
                    &pack,
                    &manifest,
                    snapshot_id,
                    Action::Preview,
                    false,
                ) {
                    Ok(preview) => (
                        Some(preview["disk"]["would_change"].as_bool() == Some(true)),
                        Some(preview["disk"]["switch_career"].as_bool() == Some(true)),
                        None,
                    ),
                    Err(e) => (None, None, Some(e.to_string())),
                }
            } else {
                (None, None, None)
            };

        Ok(NewGenScanDto {
            snapshot_id,
            pack_path,
            manifest_path,
            summary,
            rows,
            clubs,
            offset: off,
            limit: lim,
            sync_would_change,
            sync_switch_career,
            sync_error,
        })
    })
    .await
    .map_err(|e| format!("newgen scan task failed: {e}"))?
}

#[tauri::command]
pub async fn newgen_team_rows(
    app: AppHandle,
    snapshot_id: i64,
    pack_path: String,
    manifest_path: String,
    club_uid: Option<i64>,
) -> Result<Vec<NewGenTeamCoverageDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let pack = PathBuf::from(pack_path.trim());
        let manifest = PathBuf::from(manifest_path.trim());
        let status_val = newgen::run(
            &state.catalog_path,
            &pack,
            &manifest,
            snapshot_id,
            Action::Status,
            false,
        )
        .map_err(|e| e.to_string())?;
        let summary: NewGenSummaryDto =
            serde_json::from_value(status_val).map_err(|e| e.to_string())?;

        #[derive(Deserialize)]
        struct RawRow {
            unique_id: u32,
            face: Option<String>,
            club_uid: Option<i64>,
        }
        let mut verified = HashMap::new();
        for offset in (0..summary.verified).step_by(500) {
            let mut page = newgen::run(
                &state.catalog_path,
                &pack,
                &manifest,
                snapshot_id,
                Action::List { offset, limit: 500 },
                false,
            )
            .map_err(|e| e.to_string())?;
            let rows: Vec<RawRow> =
                serde_json::from_value(page["rows"].take()).map_err(|e| e.to_string())?;
            for row in rows.into_iter().filter(|r| r.club_uid == club_uid) {
                verified.insert(row.unique_id, row.face.is_some());
            }
        }

        #[derive(Deserialize)]
        struct Membership {
            unique_id: Option<u32>,
            club_uid: Option<i64>,
            team_id: Option<u32>,
            team_slot: Option<u32>,
        }
        let db = Catalog::open_read_only(&state.catalog_path).map_err(|e| e.to_string())?;
        let mut coverage: BTreeMap<Option<u32>, (String, usize, usize, usize)> = BTreeMap::new();
        let mut offset = 0u32;
        loop {
            let chunk = db
                .table_rows(snapshot_id, "players", offset, 512)
                .map_err(|e| e.to_string())?;
            if chunk.is_empty() {
                break;
            }
            offset = offset
                .checked_add(chunk.len() as u32)
                .ok_or("too many player rows")?;
            for raw in chunk {
                let m: Membership = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                if m.club_uid != club_uid {
                    continue;
                }
                let slot = coverage
                    .entry(m.team_id)
                    .or_insert_with(|| (String::new(), 0, 0, 0));
                if let Some(ts) = m.team_slot {
                    slot.0 = ts.to_string();
                }
                slot.1 += 1;
                if let Some(assigned) = m.unique_id.and_then(|id| verified.remove(&id)) {
                    slot.2 += 1;
                    slot.3 += usize::from(assigned);
                }
            }
        }
        Ok(coverage
            .into_iter()
            .map(
                |(team_id, (team_slot, total, ver, assigned))| NewGenTeamCoverageDto {
                    team_id,
                    team_slot,
                    total,
                    verified: ver,
                    assigned,
                    unknown: total.saturating_sub(ver),
                },
            )
            .collect())
    })
    .await
    .map_err(|e| format!("newgen team rows task failed: {e}"))?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn newgen_plan(
    app: AppHandle,
    snapshot_id: i64,
    pack_path: String,
    manifest_path: String,
    mutation: String,
    unique_id: Option<u32>,
    face: Option<String>,
    replace: Option<bool>,
) -> Result<NewGenPlanDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let pack = PathBuf::from(pack_path.trim());
        let manifest = PathBuf::from(manifest_path.trim());
        let rep = replace.unwrap_or(false);
        let manifest_bytes = roster_bytes(&manifest)?;
        let action =
            parse_mutation_action(&mutation, unique_id, face.as_deref(), rep, false, true)?;
        let result = newgen::run(
            &state.catalog_path,
            &pack,
            &manifest,
            snapshot_id,
            action,
            false,
        )
        .map_err(|e| e.to_string())?;
        if roster_bytes(&manifest)? != manifest_bytes {
            return Err("The manifest changed while planning; preview again.".into());
        }
        let switch_career = result["disk"]["switch_career"].as_bool() == Some(true);
        let would_change = result["disk"]["would_change"].as_bool() == Some(true)
            || result["changed"].as_u64().unwrap_or(0) > 0
            || result["would_import"].as_u64().unwrap_or(0) > 0
            || result["would_assign"].as_u64().unwrap_or(0) > 0;
        let plan_id = format!("ngplan-{}", PLAN_COUNTER.fetch_add(1, Ordering::Relaxed));
        *state
            .staged_newgen
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(StagedNewGenPlan {
            plan_id: plan_id.clone(),
            snapshot_id,
            pack_path: pack,
            manifest_path: manifest,
            mutation: mutation.clone(),
            unique_id,
            face,
            replace: rep,
            manifest_bytes,
            preview_result: result.clone(),
            switch_career,
        });
        Ok(NewGenPlanDto {
            plan_id,
            mutation,
            switch_career,
            would_change,
            result,
        })
    })
    .await
    .map_err(|e| format!("newgen plan task failed: {e}"))?
}

#[tauri::command]
pub async fn newgen_apply(
    app: AppHandle,
    plan_id: String,
    activate: Option<bool>,
) -> Result<NewGenApplyOutcomeDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let staged = state
            .staged_newgen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or_else(|| "No reviewed NewGen plan is staged; run Preview first.".to_owned())?;
        if staged.plan_id != plan_id.trim() {
            return Err("Staged NewGen plan expired or changed; run Preview again.".into());
        }
        // Re-verify manifest & preview result right before applying (exact GPUI store guard).
        let preview_action = parse_mutation_action(
            &staged.mutation,
            staged.unique_id,
            staged.face.as_deref(),
            staged.replace,
            false,
            true,
        )?;
        if roster_bytes(&staged.manifest_path)? != staged.manifest_bytes
            || newgen::run(
                &state.catalog_path,
                &staged.pack_path,
                &staged.manifest_path,
                staged.snapshot_id,
                preview_action,
                false,
            )
            .map_err(|e| e.to_string())?
                != staged.preview_result
            || roster_bytes(&staged.manifest_path)? != staged.manifest_bytes
        {
            return Err("The NewGen plan changed since Preview; review and preview again.".into());
        }
        let apply_action = parse_mutation_action(
            &staged.mutation,
            staged.unique_id,
            staged.face.as_deref(),
            staged.replace,
            activate.unwrap_or(staged.switch_career),
            false,
        )?;
        let result = newgen::run(
            &state.catalog_path,
            &staged.pack_path,
            &staged.manifest_path,
            staged.snapshot_id,
            apply_action,
            true,
        )
        .map_err(|e| e.to_string())?;
        let graphics_changed = result["disk"]["would_change"].as_bool() == Some(true);
        if graphics_changed {
            let _ = state.scan_graphics_now(None);
        }
        Ok(NewGenApplyOutcomeDto {
            restored: staged.mutation == "restore",
            mutation: staged.mutation,
            graphics_changed,
            changed: result["changed"].as_u64().unwrap_or(0),
            result,
        })
    })
    .await
    .map_err(|e| format!("newgen apply task failed: {e}"))?
}

#[tauri::command]
pub async fn newgen_reveal_pack(pack_path: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(pack_path.trim())
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if !path.is_dir() {
            return Err("Pack path is not a directory.".into());
        }
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(target_os = "windows") {
            "explorer.exe"
        } else {
            "xdg-open"
        };
        let status = std::process::Command::new(opener)
            .arg(&path)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() && !cfg!(target_os = "windows") {
            return Err("The system file manager could not open this folder.".into());
        }
        Ok(json!({ "opened": path.to_string_lossy() }))
    })
    .await
    .map_err(|e| format!("newgen reveal task failed: {e}"))?
}

#[cfg(test)]
mod newgen_validation_tests {
    use super::*;

    #[test]
    fn validate_relative_png_rejects_outside_and_non_png() {
        let dir = std::env::temp_dir().join(format!("scoutr_ng_test_{}", std::process::id()));
        let sub = dir.join("Mediterranean");
        let _ = std::fs::create_dir_all(&sub);
        let good = sub.join("face_001.png");
        let bad_ext = sub.join("notes.txt");
        let outside = std::env::temp_dir().join(format!("outside_{}.png", std::process::id()));
        let valid_1x1_png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        std::fs::write(&good, valid_1x1_png).unwrap();
        std::fs::write(&bad_ext, b"txt").unwrap();
        std::fs::write(&outside, b"png").unwrap();

        let rel = validate_relative_png(&dir, &good);
        assert_eq!(rel.as_deref(), Some("Mediterranean/face_001.png"));
        assert_eq!(validate_relative_png(&dir, &bad_ext), None);
        assert_eq!(validate_relative_png(&dir, &outside), None);

        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
