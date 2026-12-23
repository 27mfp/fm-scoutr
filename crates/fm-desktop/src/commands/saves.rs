//! App bootstrap, save discovery, background catalog import, backups, Trash removal, and pruning.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use fm_core::backup;
use fm_store::Snapshot;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::commands::settings::{graphics_summary_dto, prefs_to_dto};
use crate::domain::{names, saves};
use crate::dto::{
    BackupDto, BootstrapState, CareerGroupDto, EditJournalDto, ImportProgressEvent, PruneResultDto,
    SaveEntryDto, SnapshotDto, UndoOutcomeDto,
};
use crate::state::AppState;

const IMPORT_EVENT: &str = "import:progress";

fn system_time_ms(t: Option<SystemTime>) -> Option<u64> {
    t.and_then(|st| st.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
}

fn imported_at_time(raw: &str) -> Option<SystemTime> {
    let dt = chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S"))
        .ok()?;
    let secs = dt.and_utc().timestamp();
    (secs >= 0).then(|| UNIX_EPOCH + std::time::Duration::from_secs(secs as u64))
}

fn build_save_dtos(entries: &[saves::SaveEntry], snapshots: &[Snapshot]) -> Vec<SaveEntryDto> {
    let mut latest_by_source: HashMap<String, &Snapshot> = HashMap::new();
    let mut latest_by_name: HashMap<&str, &Snapshot> = HashMap::new();
    for snap in snapshots {
        latest_by_source.entry(snap.source.clone()).or_insert(snap);
        latest_by_name
            .entry(snap.save_name.as_str())
            .or_insert(snap);
    }

    entries
        .iter()
        .map(|e| {
            let canon = e
                .path
                .canonicalize()
                .unwrap_or_else(|_| e.path.clone())
                .to_string_lossy()
                .into_owned();
            let matched = latest_by_source
                .get(&canon)
                .or_else(|| latest_by_name.get(e.name.as_str()))
                .copied();
            let written_since_import = matched.is_some_and(|s| {
                e.modified
                    .zip(imported_at_time(&s.imported_at))
                    .is_some_and(|(m, imp)| m > imp)
            });
            SaveEntryDto {
                path: e.path.to_string_lossy().into_owned(),
                name: e.name.clone(),
                file_name: e.file_name.clone(),
                size_bytes: e.size_bytes,
                modified_ms: system_time_ms(e.modified),
                last_saved_label: saves::last_saved_label(e.modified),
                game: e.info.as_ref().map(|i| i.game.clone()),
                build: e.info.as_ref().map(|i| i.build.clone()),
                known_build: e.info.as_ref().is_some_and(|i| i.known_build),
                game_date: e
                    .info
                    .as_ref()
                    .and_then(|i| i.game_date)
                    .map(|d| d.to_string()),
                error: e.error.clone(),
                read_ms: e.read_ms,
                snapshot_id: matched.map(|s| s.id),
                written_since_import,
            }
        })
        .collect()
}

fn read_snapshots(state: &AppState) -> Vec<Snapshot> {
    if !state.catalog_path.exists() {
        return Vec::new();
    }
    state
        .open_catalog_ro()
        .and_then(|cat| cat.snapshots().map_err(|e| e.to_string()))
        .unwrap_or_default()
}

#[tauri::command]
pub async fn app_bootstrap(app: AppHandle) -> Result<BootstrapState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        app_bootstrap_sync(&state)
    })
    .await
    .map_err(|e| format!("bootstrap task failed: {e}"))?
}

fn app_bootstrap_sync(state: &AppState) -> Result<BootstrapState, String> {
    let entries = state.scan_saves();
    let snapshots = read_snapshots(state);
    let save_dtos = build_save_dtos(&entries, &snapshots);
    let groups = saves::group_saves(&entries);
    let careers = groups
        .into_iter()
        .map(|g| CareerGroupDto {
            name: g.name,
            saves: g
                .saves
                .into_iter()
                .filter_map(|i| save_dtos.get(i).cloned())
                .collect(),
        })
        .collect();
    let prefs = state
        .prefs
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let graphics_summary = graphics_summary_dto(state);

    Ok(BootstrapState {
        preferences: prefs_to_dto(&prefs),
        saves: save_dtos,
        careers,
        snapshots: snapshots.into_iter().map(SnapshotDto::from).collect(),
        graphics_summary,
        catalog_path: state.catalog_path.to_string_lossy().into_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}

#[tauri::command]
pub async fn saves_scan(app: AppHandle) -> Result<Vec<SaveEntryDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let entries = state.scan_saves();
        let snapshots = read_snapshots(&state);
        Ok(build_save_dtos(&entries, &snapshots))
    })
    .await
    .map_err(|e| format!("saves scan task failed: {e}"))?
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChooseFolderResult {
    pub folder: Option<String>,
    pub saves: Vec<SaveEntryDto>,
}

#[tauri::command]
pub async fn saves_choose_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: Option<String>,
) -> Result<ChooseFolderResult, String> {
    let picked: Option<PathBuf> = match folder.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(PathBuf::from(raw)),
        None => {
            let (tx, rx) = std::sync::mpsc::channel();
            app.dialog()
                .file()
                .set_title("Choose Football Manager Saves Folder")
                .pick_folder(move |fp| {
                    let _ = tx.send(fp.and_then(|p| p.into_path().ok()));
                });
            tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
                .await
                .map_err(|e| format!("Folder dialog task failed: {e}"))?
        }
    };

    let Some(path) = picked else {
        return Ok(ChooseFolderResult {
            folder: None,
            saves: Vec::new(),
        });
    };
    if !path.is_dir() {
        return Err(format!("Folder does not exist: {}", path.display()));
    }
    {
        let mut extra = state
            .custom_save_roots
            .write()
            .unwrap_or_else(|e| e.into_inner());
        if !extra.contains(&path) {
            extra.push(path.clone());
            crate::state::save_custom_save_roots(&state.prefs_path, &extra);
        }
    }
    let entries = state.scan_saves();
    let snapshots = read_snapshots(&state);
    Ok(ChooseFolderResult {
        folder: Some(path.to_string_lossy().into_owned()),
        saves: build_save_dtos(&entries, &snapshots),
    })
}

#[tauri::command]
pub fn save_import_start(
    app: AppHandle,
    state: State<'_, AppState>,
    save_path: String,
) -> Result<(), String> {
    let save = PathBuf::from(save_path.trim());
    if !save.is_file() {
        return Err(format!("Save file not found: {}", save.display()));
    }
    if state
        .import_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("An import is already running.".into());
    }

    let catalog_path = state.catalog_path.clone();
    let save_path_str = save_path.clone();
    let app_handle = app.clone();

    std::thread::spawn(move || {
        let total = fm_core::tables::IMPLEMENTED.len();
        let emit = |table: String,
                    completed: usize,
                    done: bool,
                    error: Option<String>,
                    snapshot_id: Option<i64>| {
            let _ = app_handle.emit(
                IMPORT_EVENT,
                ImportProgressEvent {
                    save_path: save_path_str.clone(),
                    table,
                    completed,
                    total,
                    done,
                    error,
                    snapshot_id,
                },
            );
        };

        emit("opening save".into(), 0, false, None, None);

        let comp_names = match names::load() {
            Ok(n) => n,
            Err(e) => {
                emit("failed".into(), 0, true, Some(e.to_string()), None);
                if let Some(st) = tauri::Manager::try_state::<AppState>(&app_handle) {
                    st.import_running.store(false, Ordering::SeqCst);
                }
                return;
            }
        };

        if let Some(parent) = catalog_path.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            emit("failed".into(), 0, true, Some(e.to_string()), None);
            if let Some(st) = tauri::Manager::try_state::<AppState>(&app_handle) {
                st.import_running.store(false, Ordering::SeqCst);
            }
            return;
        }

        let res = fm_store::Catalog::open(&catalog_path).and_then(|mut cat| {
            cat.ingest_with_names(&save, comp_names.as_ref(), |p| {
                emit(p.table.to_owned(), p.completed, false, None, None);
            })
        });

        if let Some(st) = tauri::Manager::try_state::<AppState>(&app_handle) {
            st.invalidate_snapshot_caches();
            st.import_running.store(false, Ordering::SeqCst);
        }

        match res {
            Ok(snap_id) => emit("complete".into(), total, true, None, Some(snap_id)),
            Err(e) => emit("failed".into(), 0, true, Some(e.to_string()), None),
        }
    });

    Ok(())
}

#[tauri::command]
pub fn save_remove_to_trash(
    state: State<'_, AppState>,
    save_path: String,
) -> Result<String, String> {
    let path = PathBuf::from(save_path.trim());
    let is_fm = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("fm"));
    if !is_fm {
        return Err("Refusing to remove a non-.fm file.".into());
    }
    let canon_path = path
        .canonicalize()
        .map_err(|e| format!("Save file not accessible: {e}"))?;
    let extra = state
        .custom_save_roots
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let allowed = saves::roots(&extra).into_iter().any(|r| {
        let rr = r.canonicalize().unwrap_or(r);
        canon_path.starts_with(&rr)
    });
    if !allowed {
        return Err(
            "Refusing to remove a file outside known Football Manager save folders.".into(),
        );
    }
    let canon = canon_path.to_string_lossy().into_owned();
    saves::move_to_trash(&path)?;

    let chat_note = if state.catalog_path.exists() {
        match state.open_catalog_rw().and_then(|c| {
            c.delete_conversations_for_source(&canon)
                .map_err(|e| e.to_string())
        }) {
            Ok(_) => "its Chat conversations were deleted".to_owned(),
            Err(e) => format!("its Chat conversations could not be deleted: {e}"),
        }
    } else {
        "no Chat conversations to remove".to_owned()
    };

    state
        .saves_cache
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|e| e.path != path);
    let file_name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    Ok(format!(
        "{file_name} moved to Trash. Imported snapshots and backups were kept; {chat_note}."
    ))
}

fn backup_to_dto(b: backup::Backup, label: Option<String>) -> BackupDto {
    let file_name = b
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    BackupDto {
        path: b.path.to_string_lossy().into_owned(),
        file_name,
        save_name: b.save_name,
        created_at: chrono::DateTime::<chrono::Utc>::from(b.created).to_rfc3339(),
        size_bytes: b.bytes,
        game_date: b.game_date.map(|d| d.to_string()),
        label,
    }
}

fn backup_labels_path(root: &Path) -> PathBuf {
    root.join("backup-labels.json")
}

fn load_backup_labels(root: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(backup_labels_path(root))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[tauri::command]
pub fn save_backups_list(save_path: String) -> Result<Vec<BackupDto>, String> {
    let save = PathBuf::from(save_path.trim());
    let root = backup::root();
    let labels = load_backup_labels(&root);
    let list = backup::list_save(&save, &root).map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .map(|b| {
            let lbl = labels.get(&b.path.to_string_lossy().into_owned()).cloned();
            backup_to_dto(b, lbl)
        })
        .collect())
}

#[tauri::command]
pub fn save_backup_create(save_path: String, label: Option<String>) -> Result<BackupDto, String> {
    let save = PathBuf::from(save_path.trim());
    if !save.is_file() {
        return Err(format!("Save file not found: {}", save.display()));
    }
    let root = backup::root();
    let (created, evicted) =
        backup::backup(&save, &root, backup::DEFAULT_KEEP).map_err(|e| e.to_string())?;
    let clean_label = label.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if clean_label.is_some() || !evicted.is_empty() {
        let mut map = load_backup_labels(&root);
        for ev in &evicted {
            map.remove(&ev.to_string_lossy().into_owned());
        }
        if let Some(ref lbl) = clean_label {
            map.insert(created.path.to_string_lossy().into_owned(), lbl.to_owned());
        }
        let lpath = backup_labels_path(&root);
        if let Some(parent) = lpath.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&map) {
            let tmp = lpath.with_extension("json.tmp");
            if std::fs::write(&tmp, &json).is_ok() {
                let _ = std::fs::rename(&tmp, &lpath);
            }
        }
    }
    Ok(backup_to_dto(created, clean_label))
}

#[tauri::command]
pub async fn save_backup_restore(
    save_path: String,
    backup_path: String,
    force: Option<bool>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let save = PathBuf::from(save_path.trim());
        let bak = PathBuf::from(backup_path.trim());
        let root = backup::root();
        let replaced = backup::restore(&bak, &save, &root, force.unwrap_or(false))
            .map_err(|e| e.to_string())?;
        let safety = replaced
            .copy
            .as_ref()
            .map(|c| format!(" (safety copy kept at {})", c.path.display()))
            .unwrap_or_default();
        Ok(format!(
            "Restored {} over {}{safety}.",
            bak.file_name().unwrap_or_default().to_string_lossy(),
            save.file_name().unwrap_or_default().to_string_lossy(),
        ))
    })
    .await
    .map_err(|e| format!("restore task failed: {e}"))?
}

#[tauri::command]
pub async fn save_edit_journals_list(
    app: AppHandle,
    save_path: Option<String>,
) -> Result<Vec<EditJournalDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let Some(edits_dir) = state.catalog_path.parent().map(|p| p.join("edits")) else {
            return Ok(Vec::new());
        };
        if !edits_dir.is_dir() {
            return Ok(Vec::new());
        }
        let filter_stem = save_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|p| Path::new(p).file_stem())
            .map(|s| s.to_string_lossy().to_ascii_lowercase());

        let mut list = Vec::new();
        for entry in std::fs::read_dir(&edits_dir)
            .map_err(|e| e.to_string())?
            .flatten()
        {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let file_name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let meta = entry.metadata().ok();
            let size_bytes = meta.as_ref().map_or(0, |m| m.len());
            let modified_ms = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);

            let (save_name, edits) = match fm_core::patch::Journal::read(&path) {
                Ok(j) => {
                    let sname = Path::new(&j.header.output)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    (sname, j.edits.len())
                }
                Err(_) => (file_name.clone(), 0),
            };
            if let Some(ref stem) = filter_stem
                && !file_name.to_ascii_lowercase().contains(stem)
                && !save_name.to_ascii_lowercase().contains(stem)
            {
                continue;
            }
            list.push(EditJournalDto {
                path: path.to_string_lossy().into_owned(),
                file_name,
                save_name,
                modified_ms,
                edits,
                size_bytes,
            });
        }
        list.sort_by_key(|a| std::cmp::Reverse(a.modified_ms));
        Ok(list)
    })
    .await
    .map_err(|e| format!("journals list task failed: {e}"))?
}

#[tauri::command]
pub async fn save_edit_journal_undo(
    app: AppHandle,
    journal_path: String,
) -> Result<UndoOutcomeDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let jpath = PathBuf::from(journal_path.trim());
        let Some(edits_dir) = state.catalog_path.parent().map(|p| p.join("edits")) else {
            return Err("Edit journal folder not configured.".into());
        };
        let canon_j = jpath
            .canonicalize()
            .map_err(|e| format!("Journal not found: {e}"))?;
        let canon_dir = edits_dir.canonicalize().unwrap_or(edits_dir);
        if !canon_j.starts_with(&canon_dir) {
            return Err("Refusing to undo a journal outside the Scoutr edits folder.".into());
        }
        let journal = fm_core::patch::Journal::read(&canon_j).map_err(|e| e.to_string())?;
        let target = PathBuf::from(&journal.header.output);
        let report = journal.undo(&target, true).map_err(|e| e.to_string())?;
        Ok(UndoOutcomeDto {
            output_path: report.path.to_string_lossy().into_owned(),
            restored_fields: report.edits,
        })
    })
    .await
    .map_err(|e| format!("undo task failed: {e}"))?
}

#[tauri::command]
pub async fn catalog_prune(
    app: AppHandle,
    source: String,
    keep: usize,
    dry_run: Option<bool>,
) -> Result<PruneResultDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let started = Instant::now();
        let keep_u32 = u32::try_from(keep).map_err(|_| String::from("Invalid keep count"))?;
        let sz = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
        let bytes_before = sz(&state.catalog_path);
        let src = source.trim();
        let deleted = if dry_run.unwrap_or(false) {
            let cat = state.open_catalog_ro()?;
            cat.prunable(keep_u32, (!src.is_empty()).then_some(src))
                .map_err(|e| e.to_string())?
        } else {
            let mut cat = state.open_catalog_rw()?;
            let del = if src.is_empty() {
                cat.prune(keep_u32).map_err(|e| e.to_string())?
            } else {
                cat.prune_source(src, keep_u32).map_err(|e| e.to_string())?
            };
            state.invalidate_snapshot_caches();
            del
        };
        let bytes_after = sz(&state.catalog_path);
        let deleted_ids: Vec<i64> = deleted.iter().map(|s| s.id).collect();
        Ok(PruneResultDto {
            deleted_count: deleted_ids.len(),
            deleted_ids,
            bytes_before,
            bytes_after,
            ms: started.elapsed().as_secs_f64() * 1000.0,
        })
    })
    .await
    .map_err(|e| format!("prune task failed: {e}"))?
}
