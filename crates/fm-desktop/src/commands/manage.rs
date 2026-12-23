//! Live Game Manage IPC commands exposing all ~300 `fm_mcp::engine` actions, live probing,
//! diagnostics (`doctor`), and BepInEx/FmAgent plugin setup.

use std::time::Instant;

use fm_mcp::engine::{self, ParamKind};
use fm_mcp::setup::{self, GameState, Machine, SetupOptions, Status};
use serde_json::Value;
use tauri::State;

use crate::dto::{
    ActionErrorDto, ActionRunDto, DoctorCheckDto, LiveStatusDto, ManageActionSpecDto,
    ManageParamSpecDto, SetupStepDto,
};
use crate::state::AppState;

#[tauri::command]
pub fn manage_catalog() -> Result<Vec<ManageActionSpecDto>, String> {
    let specs = engine::catalog();
    Ok(specs
        .into_iter()
        .map(|s| {
            let params = s
                .params
                .into_iter()
                .map(|p| {
                    let (kind, enum_values, minimum, maximum) = match p.kind {
                        ParamKind::String => ("string".into(), Vec::new(), None, None),
                        ParamKind::Integer { minimum, maximum } => {
                            ("integer".into(), Vec::new(), minimum, maximum)
                        }
                        ParamKind::Number => ("number".into(), Vec::new(), None, None),
                        ParamKind::Boolean => ("boolean".into(), Vec::new(), None, None),
                        ParamKind::Enum(vals) => ("enum".into(), vals, None, None),
                        ParamKind::Json => ("json".into(), Vec::new(), None, None),
                    };
                    ManageParamSpecDto {
                        name: p.name,
                        description: p.description,
                        required: p.required,
                        kind,
                        enum_values,
                        minimum,
                        maximum,
                        default_value: p.default,
                    }
                })
                .collect();
            let requires_apply = !s.read_only;
            let backend = match s.backend {
                fm_mcp::reply::Backend::GameBridge => "game",
                fm_mcp::reply::Backend::SaveReader => "save",
                fm_mcp::reply::Backend::DesktopFallback => "desktop",
                fm_mcp::reply::Backend::None => "server",
            }
            .to_owned();
            ManageActionSpecDto {
                name: s.name.to_owned(),
                title: s.title.to_owned(),
                description: s.description,
                domain: s.domain.slug().to_owned(),
                domain_label: s.domain.label().to_owned(),
                backend,
                read_only: s.read_only,
                destructive: s.destructive,
                has_expect_guard: s.has_expect_guard,
                requires_apply,
                params,
                input_schema: s.input_schema,
            }
        })
        .collect())
}

#[tauri::command]
pub async fn manage_live_probe() -> Result<LiveStatusDto, String> {
    tauri::async_runtime::spawn_blocking(manage_live_probe_sync)
        .await
        .map_err(|e| format!("probe task failed: {e}"))?
}

fn manage_live_probe_sync() -> Result<LiveStatusDto, String> {
    let live = engine::probe_live();
    let mut in_game_date = None;
    let mut club_name = None;
    let mut incoming_offer = None;
    let mut blockers = Vec::new();

    if live.connected
        && let Ok(val) = engine::execute("game_state", &serde_json::json!({}))
    {
        in_game_date = val
            .get("in_game_date")
            .or_else(|| val.get("date"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        club_name = val
            .get("club_name")
            .or_else(|| val.get("managed_club"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(offer) = val.get("incoming_offer").and_then(Value::as_str) {
            incoming_offer = Some(offer.to_owned());
        }
        if let Some(arr) = val.get("blockers").and_then(Value::as_array) {
            blockers = arr
                .iter()
                .filter_map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .or_else(|| v.get("title").and_then(Value::as_str).map(str::to_owned))
                })
                .collect();
        }
    }

    Ok(LiveStatusDto {
        connected: live.connected,
        addr: live.addr,
        error: live.error,
        flow_state: live.flow_state.or(live.phase),
        is_live_match: live.is_live_match.unwrap_or(false),
        match_screen: live.match_screen,
        in_game_date,
        club_name,
        incoming_offer,
        blockers,
    })
}

#[tauri::command]
pub async fn manage_action_run(
    action: String,
    args: Value,
    apply: bool,
) -> Result<ActionRunDto, String> {
    tauri::async_runtime::spawn_blocking(move || manage_action_run_sync(action, args, apply))
        .await
        .map_err(|e| format!("action task failed: {e}"))?
}

fn manage_action_run_sync(
    action: String,
    args: Value,
    apply: bool,
) -> Result<ActionRunDto, String> {
    let started = Instant::now();
    let title = engine::action(&action)
        .map(|s| s.title.to_owned())
        .unwrap_or_else(|| action.clone());

    let mut payload = match args {
        Value::Object(map) => Value::Object(map),
        Value::Null => serde_json::json!({}),
        other => other,
    };
    if let Value::Object(ref mut map) = payload
        && engine::requires_apply(&action, &Value::Object(map.clone()))
    {
        map.insert("apply".into(), Value::Bool(apply));
    }

    let result = engine::execute(&action, &payload);
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    match result {
        Ok(data) => Ok(ActionRunDto {
            action,
            title,
            applied: apply,
            ms,
            ok: true,
            data: Some(data),
            error: None,
        }),
        Err(err) => Ok(ActionRunDto {
            action,
            title,
            applied: apply,
            ms,
            ok: false,
            data: None,
            error: Some(ActionErrorDto {
                code: format!("{:?}", err.code),
                message: err.message,
                next_step: err.next_step,
                retryable: err.retryable,
            }),
        }),
    }
}

#[tauri::command]
pub fn manage_doctor(state: State<'_, AppState>) -> Result<Vec<DoctorCheckDto>, String> {
    let saves = state.saves_cache.read().unwrap_or_else(|e| e.into_inner());
    let newest = saves.first().map(|s| s.file_name.clone());
    let count = saves.len();
    drop(saves);

    let checks = engine::run_doctor(count, newest);
    Ok(checks
        .into_iter()
        .map(|c| DoctorCheckDto {
            name: c.name.to_owned(),
            status: match c.status {
                Status::Ok => "ok",
                Status::Warn => "warn",
                Status::Fail => "fail",
            }
            .to_owned(),
            detail: c.detail,
            next_step: c.next,
        })
        .collect())
}

#[tauri::command]
pub fn manage_setup_plugin(dry_run: bool) -> Result<Vec<SetupStepDto>, String> {
    let machine = Machine::from_env(None);
    let game_dir = machine.find_game();
    let gs = game_dir.map_or(GameState::Unknown, |d| setup::game_state(&d));
    let exe = std::env::current_exe().ok();
    let opts = SetupOptions {
        dry_run,
        skip_skill: true,
        ..SetupOptions::default()
    };
    let steps = setup::setup(&machine, &opts, exe.as_deref(), gs)?;
    Ok(steps
        .into_iter()
        .map(|s| SetupStepDto {
            what: s.what,
            done: s.done,
        })
        .collect())
}
