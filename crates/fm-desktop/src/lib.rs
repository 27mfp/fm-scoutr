//! Scoutr Tauri v2 backend library: registers `scoutr-art://` custom URI protocol,
//! low-RAM SQLite/snapshot `AppState`, and all domain IPC commands.

pub mod artwork;
pub mod chat_bridge;
pub mod commands;
pub mod domain;
pub mod dto;
pub mod state;

use tauri::Manager;

use crate::commands::{
    catalog, chat, dashboard, manage, newgen, players, saves, settings, squad, views,
};
use crate::state::AppState;

/// Start the Tauri v2 desktop application.
pub fn run() {
    let app_state = AppState::initialize();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .setup(|app| {
            // Warm local graphics-pack index off the main thread so window open stays instant.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let st = handle.state::<AppState>();
                let _ = st.scan_graphics_now(None);
            });
            // 3-second Save Watcher (GPUI parity #419): detects modified .fm files and triggers
            // saves:changed events (+ debounced auto-import when preferences.auto_import is on).
            let watch_handle = app.handle().clone();
            let _ = std::thread::Builder::new()
                .name("scoutr-save-watcher".into())
                .spawn(move || {
                    use std::collections::HashMap;
                    use std::sync::atomic::Ordering;
                    use std::time::{Duration, UNIX_EPOCH};
                    use tauri::Emitter;

                    let mut seen: HashMap<String, (u64, u128)> = HashMap::new();
                    loop {
                        std::thread::sleep(Duration::from_secs(3));
                        let st = watch_handle.state::<AppState>();
                        let entries = st
                            .saves_cache
                            .read()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        if entries.is_empty() {
                            continue;
                        }
                        let auto_import = st
                            .prefs
                            .read()
                            .unwrap_or_else(|e| e.into_inner())
                            .auto_import;
                        let mut changed_paths: Vec<(String, String)> = Vec::new();
                        for e in &entries {
                            let Ok(meta) = std::fs::metadata(&e.path) else {
                                continue;
                            };
                            let sz = meta.len();
                            let mtime = meta
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                .map_or(0, |d| d.as_millis());
                            let key = e.path.to_string_lossy().into_owned();
                            if let Some(&(prev_sz, prev_mt)) = seen.get(&key) {
                                if (prev_sz, prev_mt) != (sz, mtime) {
                                    seen.insert(key.clone(), (sz, mtime));
                                    changed_paths.push((key, e.name.clone()));
                                }
                            } else {
                                seen.insert(key, (sz, mtime));
                            }
                        }
                        if !changed_paths.is_empty() {
                            let _ = st.scan_saves();
                            for (path, name) in &changed_paths {
                                let _ = watch_handle.emit(
                                    "saves:changed",
                                    serde_json::json!({ "path": path, "name": name }),
                                );
                            }
                            if auto_import
                                && !st.import_running.load(Ordering::SeqCst)
                                && let Some((first_path, _)) = changed_paths.first()
                            {
                                let _ = crate::commands::saves::save_import_start(
                                    watch_handle.clone(),
                                    watch_handle.state::<AppState>(),
                                    first_path.clone(),
                                );
                            }
                        }
                    }
                });
            Ok(())
        })
        .register_uri_scheme_protocol("scoutr-art", artwork::handle_uri_scheme)
        .invoke_handler(tauri::generate_handler![
            // App & Saves
            saves::app_bootstrap,
            saves::saves_scan,
            saves::saves_choose_folder,
            saves::save_import_start,
            saves::save_remove_to_trash,
            saves::save_backups_list,
            saves::save_backup_create,
            saves::save_backup_restore,
            saves::save_edit_journals_list,
            saves::save_edit_journal_undo,
            saves::catalog_prune,
            // Home Dashboard
            dashboard::dashboard_read,
            // Players, Profiles, Notes, Shortlist, Edits, Filters
            players::players_query,
            players::player_profile_get,
            players::player_history_get,
            players::player_progression_get,
            players::player_note_save,
            players::player_shortlist_toggle,
            players::player_edit_fields,
            players::player_edit_apply,
            players::player_shortlist_sync_live,
            players::players_export_csv,
            players::saved_filters_list,
            players::saved_filter_save,
            players::saved_filter_delete,
            // Clubs & Staff Catalog
            catalog::clubs_query,
            catalog::club_profile_get,
            catalog::club_note_save,
            catalog::staff_query,
            catalog::staff_profile_get,
            // Squad & Tactics
            squad::squad_read,
            squad::squad_best_xi,
            squad::squad_bulk_presets,
            squad::squad_writable_fields,
            squad::squad_bulk_preset_save,
            squad::squad_bulk_preset_delete,
            squad::squad_bulk_apply,
            // Fixtures, Compare, Tables, NewGens
            views::fixtures_read,
            views::compare_snapshots,
            views::compare_table_rows,
            views::tables_list,
            views::table_seasons,
            views::table_read,
            views::fixture_match_stats_read,
            views::competitions_read,
            views::newgens_read,
            // Full NewGen Realistic Face Manager (fm_store::newgen)
            newgen::newgen_discover_packs,
            newgen::newgen_choose_manifest,
            newgen::newgen_choose_pack,
            newgen::newgen_choose_face,
            newgen::newgen_scan,
            newgen::newgen_team_rows,
            newgen::newgen_plan,
            newgen::newgen_apply,
            newgen::newgen_reveal_pack,
            // Live Game Manage
            manage::manage_catalog,
            manage::manage_live_probe,
            manage::manage_action_run,
            manage::manage_doctor,
            manage::manage_setup_plugin,
            // Preferences & Graphics
            settings::preferences_get,
            settings::preferences_save,
            settings::graphics_rescan,
            settings::graphics_choose_folder,
            // Chat / OpenCode Agent
            chat::chat_agents_status,
            chat::chat_session_start,
            chat::chat_send,
            chat::chat_cancel,
            chat::chat_set_option,
            chat::chat_answer_permission,
            chat::chat_new_conversation,
            chat::chat_history_list,
            chat::chat_conversation_open,
            chat::chat_conversation_delete,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Scoutr desktop application");
}
