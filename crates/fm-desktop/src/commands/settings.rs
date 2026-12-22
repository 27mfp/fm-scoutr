//! Display preferences and graphics-pack rescanning IPC commands.

use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::artwork::configured_folder;
use crate::domain::preferences::{
    self, ChatPreferences, ClaudeLogin, DateStyle, ImportTime, Language, Preferences, ThemeChoice,
    TimeStyle, WagePeriod, Zone,
};
use crate::dto::{ChatPreferencesDto, GraphicsSummaryDto, PreferencesDto};
use crate::state::{AppState, apply_engine_preferences};

fn enum_str<T: serde::Serialize>(val: &T) -> String {
    serde_json::to_value(val)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn parse_enum<T: serde::de::DeserializeOwned + Default>(raw: &str) -> T {
    serde_json::from_value(serde_json::Value::String(raw.trim().to_ascii_lowercase()))
        .unwrap_or_default()
}

pub fn prefs_to_dto(p: &Preferences) -> PreferencesDto {
    PreferencesDto {
        date_style: enum_str(&p.date_style),
        time_style: enum_str(&p.time_style),
        zone: enum_str(&p.zone),
        seconds: p.seconds,
        import_time: enum_str(&p.import_time),
        auto_import: p.auto_import,
        currency_code: p.currency_code.clone(),
        money_scale: p.money_scale,
        wage_period: enum_str(&p.wage_period),
        theme: enum_str(&p.theme),
        ui_scale: p.ui_scale,
        bridge_addr: p.bridge_addr.clone(),
        fog_of_war: p.fog_of_war,
        language: enum_str(&p.language),
        auto_poll_live: p.auto_poll_live,
        player_columns: p.player_columns.clone(),
        chat: ChatPreferencesDto {
            agent: p.chat.agent.clone(),
            custom_command: p.chat.custom_command.clone(),
            open: p.chat.open,
            width: p.chat.width,
            proposals: p.chat.proposals,
            claude_login: enum_str(&p.chat.claude_login),
            pi_local: p.chat.pi_local,
            choices: p.chat.choices.clone(),
        },
    }
}

pub fn dto_to_prefs(dto: PreferencesDto) -> Preferences {
    Preferences {
        date_style: parse_enum::<DateStyle>(&dto.date_style),
        time_style: parse_enum::<TimeStyle>(&dto.time_style),
        zone: parse_enum::<Zone>(&dto.zone),
        seconds: dto.seconds,
        import_time: parse_enum::<ImportTime>(&dto.import_time),
        auto_import: dto.auto_import,
        currency_code: dto.currency_code,
        money_scale: dto.money_scale,
        wage_period: parse_enum::<WagePeriod>(&dto.wage_period),
        theme: parse_enum::<ThemeChoice>(&dto.theme),
        ui_scale: dto.ui_scale,
        bridge_addr: dto.bridge_addr,
        fog_of_war: dto.fog_of_war,
        language: parse_enum::<Language>(&dto.language),
        auto_poll_live: dto.auto_poll_live,
        player_columns: if dto.player_columns.is_empty() {
            preferences::default_player_columns()
        } else {
            dto.player_columns
        },
        chat: ChatPreferences {
            agent: if dto.chat.agent.trim().is_empty() {
                "opencode".into()
            } else {
                dto.chat.agent
            },
            custom_command: dto.chat.custom_command,
            open: dto.chat.open,
            width: dto.chat.width,
            proposals: dto.chat.proposals,
            claude_login: parse_enum::<ClaudeLogin>(&dto.chat.claude_login),
            pi_local: dto.chat.pi_local,
            choices: dto.chat.choices,
        },
    }
    .sanitized()
}

pub fn graphics_summary_dto(state: &AppState) -> GraphicsSummaryDto {
    let gfx = state.graphics.read().unwrap_or_else(|e| e.into_inner());
    let (faces, club_logos, competition_logos, flags) = gfx.counts();
    GraphicsSummaryDto {
        summary: gfx.summary(),
        faces,
        club_logos,
        competition_logos,
        flags,
        roots: gfx.root_paths(),
        configured_folder: configured_folder().map(|p| p.display().to_string()),
    }
}

#[tauri::command]
pub fn preferences_get(state: State<'_, AppState>) -> Result<PreferencesDto, String> {
    let prefs = state.prefs.read().unwrap_or_else(|e| e.into_inner());
    Ok(prefs_to_dto(&prefs))
}

#[tauri::command]
pub fn preferences_save(
    app: AppHandle,
    state: State<'_, AppState>,
    prefs: PreferencesDto,
) -> Result<PreferencesDto, String> {
    let prev = state
        .prefs
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let next = dto_to_prefs(prefs);
    preferences::save_to(&state.prefs_path, &next).map_err(|e| e.to_string())?;
    apply_engine_preferences(&next, false);
    *state.prefs.write().unwrap_or_else(|e| e.into_inner()) = next.clone();
    state.chat.reset_if_policy_changed(&app, &prev, &next);
    Ok(prefs_to_dto(&next))
}

#[tauri::command]
pub async fn graphics_rescan(
    app: AppHandle,
    custom_folder: Option<String>,
) -> Result<GraphicsSummaryDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let custom = custom_folder
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        if let Some(ref p) = custom
            && !p.is_dir()
        {
            return Err(format!("Graphics folder does not exist: {}", p.display()));
        }
        let _ = state.scan_graphics_now(custom);
        Ok(graphics_summary_dto(&state))
    })
    .await
    .map_err(|e| format!("graphics rescan task failed: {e}"))?
}

#[tauri::command]
pub async fn graphics_choose_folder(app: AppHandle) -> Result<GraphicsSummaryDto, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title("Choose Football Manager Graphics Folder")
        .pick_folder(move |fp| {
            let _ = tx.send(fp.and_then(|p| p.into_path().ok()));
        });
    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .map_err(|e| format!("Graphics folder dialog failed: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if let Some(path) = picked {
            if !path.is_dir() {
                return Err(format!(
                    "Graphics folder does not exist: {}",
                    path.display()
                ));
            }
            let _ = state.scan_graphics_now(Some(path));
        }
        Ok(graphics_summary_dto(&state))
    })
    .await
    .map_err(|e| format!("graphics scan task failed: {e}"))?
}
