//! Chat / OpenCode ACP agent IPC commands.

use tauri::{AppHandle, State};

use crate::dto::{AgentInfoDto, ChatContextDto, ChatStateDto, ConversationSummaryDto};
use crate::state::AppState;

#[tauri::command]
pub fn chat_agents_status(state: State<'_, AppState>) -> Result<Vec<AgentInfoDto>, String> {
    Ok(state.chat.agents_status())
}

#[tauri::command]
pub fn chat_session_start(
    app: AppHandle,
    state: State<'_, AppState>,
    agent: Option<String>,
) -> Result<ChatStateDto, String> {
    let prefs = state
        .prefs
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    state.chat.start_session(&app, &prefs, agent)
}

#[tauri::command]
pub fn chat_send(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    context: ChatContextDto,
) -> Result<(), String> {
    let prefs = state
        .prefs
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    state.chat.send(&app, &prefs, text, context)
}

#[tauri::command]
pub fn chat_cancel(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.chat.cancel(&app)
}

#[tauri::command]
pub fn chat_set_option(
    state: State<'_, AppState>,
    option_id: String,
    value_id: String,
) -> Result<(), String> {
    state.chat.set_option(&option_id, &value_id)?;
    let agent_id = state.chat.active_agent_id();
    let mut prefs = state.prefs.write().unwrap_or_else(|e| e.into_inner());
    prefs
        .chat
        .choices
        .entry(agent_id)
        .or_default()
        .insert(option_id, value_id);
    let _ = crate::domain::preferences::save_to(&state.prefs_path, &prefs);
    Ok(())
}

#[tauri::command]
pub fn chat_answer_permission(
    app: AppHandle,
    state: State<'_, AppState>,
    request_id: String,
    option_id: String,
) -> Result<(), String> {
    state.chat.answer_permission(&app, &request_id, &option_id)
}

#[tauri::command]
pub fn chat_new_conversation(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ChatStateDto, String> {
    Ok(state.chat.new_conversation(&app))
}

#[tauri::command]
pub fn chat_history_list(
    state: State<'_, AppState>,
    career: String,
) -> Result<Vec<ConversationSummaryDto>, String> {
    state.chat.history_list(career.trim())
}

#[tauri::command]
pub fn chat_conversation_open(state: State<'_, AppState>, id: i64) -> Result<ChatStateDto, String> {
    state.chat.open_conversation(id)
}

#[tauri::command]
pub fn chat_conversation_delete(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.chat.delete_conversation(id)
}

#[tauri::command]
pub fn chat_authenticate(
    app: AppHandle,
    state: State<'_, AppState>,
    method_id: String,
) -> Result<(), String> {
    state.chat.authenticate(&app, &method_id)
}
