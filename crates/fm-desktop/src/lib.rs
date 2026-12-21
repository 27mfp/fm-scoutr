//! Scoutr Tauri v2 backend library: registers `scoutr-art://` custom URI protocol,
//! low-RAM SQLite/snapshot `AppState`, and all domain IPC commands.

pub mod artwork;
pub mod chat_bridge;
pub mod commands;
pub mod domain;
pub mod dto;
pub mod state;

use tauri::Manager;

use crate::commands::{catalog, chat, dashboard, manage, players, saves, settings, squad, views};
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
            players::player_edit_apply,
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
            squad::squad_bulk_apply,
            // Fixtures, Compare, Tables, NewGens
            views::fixtures_read,
            views::compare_snapshots,
            views::tables_list,
            views::table_read,
            views::newgens_read,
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
