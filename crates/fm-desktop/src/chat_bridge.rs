//! Thin Tauri v2 streaming bridge over `fm-chat` (ACP agents including OpenCode, Claude, Codex, Gemini, Pi).
//!
//! Translates `fm_chat::acp::Event` callbacks into Tauri `chat:event` emissions and persists
//! conversations per career in `fm_store::Catalog`.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use fm_chat::acp::{
    self, Connection, ContentBlock, Event, PermissionOptionId, RequestId, SessionConfigKind,
    SessionConfigOption, SessionConfigOptionCategory, SessionConfigSelectOptions, SessionId,
    SessionUpdate, StopReason,
};
use fm_chat::commands as chat_commands;
use fm_chat::thread::{Entry, Thread};
use fm_chat::{
    CLAUDE_API_KEY_ENV, CUSTOM, Context as AskContext, Fence, HostEnv, PRESETS, Preset, Rules,
    SERVER_NAME,
};
use fm_mcp::Policy;
use fm_mcp::fog::FogOfWar;
use fm_store::Catalog;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};

use crate::domain::preferences::{ClaudeLogin, Language, Preferences};
use crate::dto::{
    AgentInfoDto, ChatConfigOptionDto, ChatContextDto, ChatEventEnvelope, ChatOptionChoiceDto,
    ChatStateDto, ChatUsageDto, ConversationSummaryDto,
};

const CHAT_EVENT_NAME: &str = "chat:event";
const TITLE_CHARS: usize = 60;
const CHUNK_COALESCE_MS: u64 = 20;

struct PendingDelta {
    index: usize,
    kind: &'static str,
    delta: String,
}

struct Inner {
    status: String,
    agent_id: String,
    conversation_id: Option<i64>,
    resume_session_id: Option<String>,
    agent_of_conversation: Option<String>,
    career: Option<String>,
    source: Option<String>,
    thread: Thread,
    config_options: Vec<SessionConfigOption>,
    permissions: HashMap<String, RequestId>,
    queued: VecDeque<(String, AskContext)>,
    connection: Option<Connection>,
    system_prompt_sent: bool,
    instructions: String,
    login_hint: Option<String>,
    error: Option<String>,
    generation: u64,
    pending_delta: Option<PendingDelta>,
    flush_scheduled: bool,
    resumed: bool,
    saved_choices: std::collections::BTreeMap<String, String>,
    auth_methods: Vec<crate::dto::ChatAuthMethodDto>,
    agent_commands: Vec<crate::dto::ChatCommandDto>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            status: "off".into(),
            agent_id: "opencode".into(),
            conversation_id: None,
            resume_session_id: None,
            agent_of_conversation: None,
            career: None,
            source: None,
            thread: Thread::new(SERVER_NAME),
            config_options: Vec::new(),
            permissions: HashMap::new(),
            queued: VecDeque::new(),
            connection: None,
            system_prompt_sent: false,
            instructions: String::new(),
            login_hint: None,
            error: None,
            generation: 0,
            pending_delta: None,
            flush_scheduled: false,
            resumed: false,
            saved_choices: std::collections::BTreeMap::new(),
            auth_methods: Vec::new(),
            agent_commands: Vec::new(),
        }
    }
}

pub struct ChatBridge {
    catalog_path: PathBuf,
    inner: Arc<Mutex<Inner>>,
}

impl ChatBridge {
    pub fn new(catalog_path: PathBuf) -> Self {
        Self {
            catalog_path,
            inner: Arc::new(Mutex::new(Inner::default())),
        }
    }

    pub fn agents_status(&self) -> Vec<AgentInfoDto> {
        let mut out: Vec<AgentInfoDto> = PRESETS
            .iter()
            .map(|p| AgentInfoDto {
                id: p.id.to_owned(),
                label: p.label.to_owned(),
                installed: program_on_path(p.program),
                login_hint: p.login_hint.to_owned(),
                fenced: p.fence != Fence::None,
            })
            .collect();
        out.push(AgentInfoDto {
            id: CUSTOM.id.to_owned(),
            label: CUSTOM.label.to_owned(),
            installed: true,
            login_hint: CUSTOM.login_hint.to_owned(),
            fenced: false,
        });
        out
    }

    pub fn active_agent_id(&self) -> String {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .agent_id
            .clone()
    }

    pub fn state_dto(&self) -> ChatStateDto {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        snapshot_dto(&g)
    }

    pub fn start_session(
        &self,
        app: &AppHandle,
        prefs: &Preferences,
        requested_agent: Option<String>,
    ) -> Result<ChatStateDto, String> {
        let agent_id = requested_agent
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| prefs.chat.agent.clone());
        let preset = resolve_preset(&agent_id)
            .ok_or_else(|| format!("Unknown chat agent preset {agent_id:?}"))?;

        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("fm-scoutr-next"));
        let data_dir = self
            .catalog_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir);
        let cwd = fm_chat::work_dir(&data_dir).map_err(|e| format!("chat work_dir: {e}"))?;

        let policy = Policy {
            read_only: true,
            proposals: prefs.chat.proposals,
            fog_of_war: Some(if prefs.fog_of_war {
                FogOfWar::On
            } else {
                FogOfWar::Off
            }),
        };
        let rules = Rules {
            fog_of_war: policy.fog_of_war,
            read_only: true,
            proposals: prefs.chat.proposals,
            language: Some(
                match prefs.language {
                    Language::English => "English",
                    Language::Portuguese => "Portuguese (Portugal)",
                }
                .to_owned(),
            ),
        };
        let instructions = rules.instructions();
        let host_env = HostEnv {
            saves: fm_core::paths::env_override("FM_SCOUTR_SAVES", "FM_SCOUT_SAVES")
                .map(|s| s.to_string_lossy().into_owned()),
            catalog: Some(self.catalog_path.clone()),
            bridge_addr: (!prefs.bridge_addr.trim().is_empty())
                .then(|| prefs.bridge_addr.trim().to_owned()),
        };

        if preset.id == "claude"
            && prefs.chat.claude_login == ClaudeLogin::ApiKey
            && std::env::var_os(CLAUDE_API_KEY_ENV)
                .is_none_or(|key| key.to_str().is_none_or(|s| s.trim().is_empty()))
        {
            let msg = match prefs.language {
                Language::English => format!(
                    "{CLAUDE_API_KEY_ENV} is not set. Set it in the environment Scoutr starts from; Scoutr never stores the key."
                ),
                Language::Portuguese => format!(
                    "{CLAUDE_API_KEY_ENV} não está definida. Define-a no ambiente a partir do qual o Scoutr arranca; o Scoutr nunca guarda a chave."
                ),
            };
            {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.status = "no_login".into();
                g.login_hint = Some(msg.clone());
                g.error = Some(msg.clone());
            }
            emit_event(
                app,
                "status",
                json!({ "status": "no_login", "loginHint": msg }),
            );
            return Err(msg);
        }

        // Fail closed: never launch a fenced agent if we cannot inspect its personal MCP servers.
        let own = if preset.needs_own_servers() {
            match preset.list_own_servers() {
                Ok(servers) => servers,
                Err(e) => {
                    let msg = format!(
                        "Could not inspect {} MCP servers to fence session safely: {e}",
                        preset.label
                    );
                    {
                        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                        g.status = "failed".into();
                        g.error = Some(msg.clone());
                    }
                    emit_event(app, "status", json!({ "status": "failed", "message": msg }));
                    return Err(msg);
                }
            }
        } else {
            Vec::new()
        };
        preset
            .prepare_work_dir_with_servers(&cwd, &exe, &own)
            .map_err(|e| format!("prepare work_dir: {e}"))?;
        let mut launch = if preset.id == CUSTOM.id {
            fm_chat::custom_launch(&prefs.chat.custom_command)?
        } else {
            preset.launch(&own)
        };
        if preset.fence == Fence::Pi {
            launch.program = exe.to_string_lossy().into_owned();
            launch.args = vec![fm_chat::pi::COMMAND.to_owned()];
            launch.unset.push(fm_chat::pi::local::APPROVAL.to_owned());
            if prefs.chat.pi_local {
                let chat_prefs = fm_chat::ChatPreferences {
                    agent: prefs.chat.agent.clone(),
                    custom_command: prefs.chat.custom_command.clone(),
                    proposals: prefs.chat.proposals,
                    claude_login: match prefs.chat.claude_login {
                        ClaudeLogin::Subscription => fm_chat::ClaudeLogin::Subscription,
                        ClaudeLogin::ApiKey => fm_chat::ClaudeLogin::ApiKey,
                    },
                    pi_local: true,
                    choices: prefs.chat.choices.clone(),
                };
                if let Ok(profile) = fm_chat::pi::local::Profile::current()
                    && let Some(selection) = profile.selected(&chat_prefs)
                    && let Ok(token) = selection.approval()
                {
                    launch.args.push(fm_chat::pi::local::FLAG.to_owned());
                    launch
                        .env
                        .push((fm_chat::pi::local::APPROVAL.to_owned(), token));
                }
            }
        }
        if preset.id == "claude" && prefs.chat.claude_login == ClaudeLogin::Subscription {
            launch.unset.push(CLAUDE_API_KEY_ENV.to_owned());
        }

        let server = fm_chat::scoutr_server(&exe, policy, &host_env);
        let mut setup = preset.session(cwd, server, Some(instructions.clone()));

        let (session_gen, old_conn) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let old = g.connection.take();
            if g.agent_id != preset.id {
                g.queued.clear();
            }
            let same_agent = g.agent_of_conversation.as_deref() == Some(preset.id);
            setup.resume = g
                .resume_session_id
                .clone()
                .filter(|_| same_agent)
                .map(SessionId::new);
            g.generation = g.generation.wrapping_add(1);
            g.status = "starting".into();
            g.agent_id = preset.id.to_owned();
            g.config_options.clear();
            g.permissions.clear();
            g.system_prompt_sent = false;
            g.instructions = instructions;
            g.login_hint = Some(preset.login_hint.to_owned());
            g.error = None;
            g.pending_delta = None;
            g.flush_scheduled = false;
            g.resumed = false;
            g.auth_methods.clear();
            g.agent_commands.clear();
            g.saved_choices = prefs
                .chat
                .choices
                .get(preset.id)
                .cloned()
                .unwrap_or_default();
            (g.generation, old)
        };
        if let Some(old) = old_conn {
            old.close();
        }
        emit_event(
            app,
            "status",
            json!({ "status": "starting", "agentId": preset.id }),
        );

        let app_clone = app.clone();
        let inner_arc = Arc::clone(&self.inner);
        let cat_path = self.catalog_path.clone();
        let preset_hint = preset.login_hint.to_owned();
        let conn = Connection::start(&launch, setup, move |ev| {
            handle_acp_event(
                &app_clone,
                &inner_arc,
                &cat_path,
                session_gen,
                &preset_hint,
                ev,
            );
        })
        .map_err(|e| {
            let msg = format!("Could not start {}: {e}", preset.label);
            let is_current = {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if g.generation == session_gen {
                    g.status = "failed".into();
                    g.error = Some(msg.clone());
                    true
                } else {
                    false
                }
            };
            if is_current {
                emit_event(app, "status", json!({ "status": "failed", "message": msg }));
            }
            msg
        })?;

        let (dto, dispatched_after_start, dispatch_err, stale_conn) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.generation != session_gen {
                (snapshot_dto(&g), false, None, Some(conn))
            } else {
                g.connection = Some(conn);
                let mut dispatched = false;
                let mut d_err = None;
                if g.status == "ready"
                    && let Some((q, ask_ctx)) = g.queued.pop_front()
                {
                    match dispatch_prompt_locked(&mut g, &q, &ask_ctx) {
                        Ok(()) => dispatched = true,
                        Err(msg) => {
                            g.status = "ready".into();
                            g.error = Some(msg.clone());
                            g.queued.clear();
                            let _ = g.thread.error(msg.clone());
                            d_err = Some(msg);
                        }
                    }
                }
                (snapshot_dto(&g), dispatched, d_err, None)
            }
        };
        if let Some(old) = stale_conn {
            old.close();
        }
        if let Some(msg) = dispatch_err {
            emit_event(app, "error", json!({ "message": msg }));
        }
        if dispatched_after_start {
            emit_event(app, "status", json!({ "status": "answering" }));
        }
        Ok(dto)
    }

    pub fn send(
        &self,
        app: &AppHandle,
        prefs: &Preferences,
        text: String,
        ctx: ChatContextDto,
    ) -> Result<(), String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Message is empty.".into());
        }
        let question = expand_scoutr_command(trimmed, prefs.language);
        let needs_start = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.connection.is_none() || matches!(g.status.as_str(), "off" | "failed" | "no_login")
        };
        if needs_start {
            self.start_session(app, prefs, None)?;
        }

        let ask_ctx = AskContext {
            save: ctx.save_path.as_deref().map(PathBuf::from),
            managed_club: ctx.managed_club.clone(),
            in_game_date: ctx.in_game_date.clone(),
            view: ctx.view.clone(),
            selection: ctx.selection.clone(),
        };

        let (entry_val, entry_index, dispatched_now) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            flush_pending_delta(app, &mut g);
            if let Some(career) = ctx.career.filter(|s| !s.is_empty()) {
                g.career = Some(career);
            }
            if let Some(src) = ctx.save_path.filter(|s| !s.is_empty()) {
                g.source = Some(src);
            }
            let splice = g.thread.ask(&question);
            let entry_val =
                serde_json::to_value(&g.thread.entries[splice.start]).unwrap_or(Value::Null);
            let dispatched_now = match g.status.as_str() {
                "ready" => {
                    if let Err(err) = dispatch_prompt_locked(&mut g, &question, &ask_ctx) {
                        g.thread.entries.truncate(splice.start);
                        return Err(err);
                    }
                    true
                }
                "starting" | "answering" => {
                    g.queued.push_back((question, ask_ctx));
                    false
                }
                _ => {
                    g.thread.entries.truncate(splice.start);
                    return Err("Chat session is not ready to accept prompts.".into());
                }
            };
            (entry_val, splice.start, dispatched_now)
        };
        emit_event(
            app,
            "entry_append",
            json!({ "index": entry_index, "entry": entry_val }),
        );
        if dispatched_now {
            emit_event(app, "status", json!({ "status": "answering" }));
        }
        Ok(())
    }

    pub fn cancel(&self, app: &AppHandle) -> Result<(), String> {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            flush_pending_delta(app, &mut g);
            g.queued.clear();
            if let Some(conn) = g.connection.as_ref() {
                conn.cancel().map_err(|e| e.to_string())?;
            }
        }
        emit_event(app, "status", json!({ "status": "ready" }));
        Ok(())
    }

    pub fn reset_if_policy_changed(&self, app: &AppHandle, prev: &Preferences, next: &Preferences) {
        let changed = prev.fog_of_war != next.fog_of_war
            || prev.bridge_addr.trim() != next.bridge_addr.trim()
            || prev.language != next.language
            || prev.chat.proposals != next.chat.proposals
            || prev.chat.agent != next.chat.agent
            || prev.chat.custom_command != next.chat.custom_command
            || prev.chat.claude_login != next.chat.claude_login
            || prev.chat.pi_local != next.chat.pi_local;
        if !changed {
            return;
        }
        let (had_session, old_conn) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let active = g.connection.is_some() || g.status != "off";
            let old = g.connection.take();
            g.generation = g.generation.wrapping_add(1);
            g.status = "off".into();
            g.agent_id = next.chat.agent.clone();
            g.config_options.clear();
            g.permissions.clear();
            g.queued.clear();
            g.system_prompt_sent = false;
            g.error = None;
            g.pending_delta = None;
            g.flush_scheduled = false;
            (active, old)
        };
        if let Some(old) = old_conn {
            old.close();
        }
        if had_session {
            emit_event(
                app,
                "status",
                json!({ "status": "off", "agentId": next.chat.agent }),
            );
        }
    }

    pub fn set_option(&self, option_id: &str, value_id: &str) -> Result<(), String> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.saved_choices
            .insert(option_id.to_owned(), value_id.to_owned());
        let conn = g
            .connection
            .as_ref()
            .ok_or_else(|| String::from("No active chat session."))?;
        conn.set_config_option(option_id, value_id)
            .map_err(|e| e.to_string())
    }

    pub fn authenticate(&self, app: &AppHandle, method_id: &str) -> Result<(), String> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let conn = g
            .connection
            .as_ref()
            .ok_or_else(|| String::from("No active chat session to authenticate."))?;
        conn.authenticate(fm_chat::acp::AuthMethodId::new(method_id.trim().to_owned()))
            .map_err(|e| e.to_string())?;
        g.status = "starting".into();
        g.auth_methods.clear();
        drop(g);
        emit_event(app, "status", json!({ "status": "starting" }));
        Ok(())
    }

    pub fn answer_permission(
        &self,
        app: &AppHandle,
        request_id: &str,
        option_id: &str,
    ) -> Result<(), String> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let req = g
            .permissions
            .remove(request_id)
            .ok_or_else(|| format!("No pending permission with id {request_id:?}"))?;
        let opt = (!option_id.is_empty()).then(|| PermissionOptionId::new(option_id.to_owned()));
        if let Some(conn) = g.connection.as_ref() {
            conn.answer_permission(&req, opt)
                .map_err(|e| e.to_string())?;
        }
        let delta = g
            .thread
            .answer(&req, (!option_id.is_empty()).then_some(option_id))
            .and_then(|splice| {
                g.thread
                    .entries
                    .get(splice.start)
                    .cloned()
                    .map(|entry| (splice.start, entry))
            });
        drop(g);
        if let Some((idx, entry)) = delta {
            emit_event(app, "entry_delta", json!({ "index": idx, "entry": entry }));
        }
        Ok(())
    }

    pub fn new_conversation(&self, app: &AppHandle) -> ChatStateDto {
        let (dto, old_conn) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let old = g.connection.take();
            g.generation = g.generation.wrapping_add(1);
            g.conversation_id = None;
            g.resume_session_id = None;
            g.agent_of_conversation = None;
            g.thread = Thread::new(SERVER_NAME);
            g.permissions.clear();
            g.queued.clear();
            g.system_prompt_sent = false;
            g.status = "off".into();
            g.error = None;
            g.pending_delta = None;
            g.flush_scheduled = false;
            (snapshot_dto(&g), old)
        };
        if let Some(old) = old_conn {
            old.close();
        }
        emit_event(app, "status", json!({ "status": "off" }));
        dto
    }

    pub fn history_list(&self, career: &str) -> Result<Vec<ConversationSummaryDto>, String> {
        if !self.catalog_path.exists() {
            return Ok(Vec::new());
        }
        let cat = Catalog::open_read_only(&self.catalog_path).map_err(|e| e.to_string())?;
        let list = cat.conversations(career).map_err(|e| e.to_string())?;
        Ok(list
            .into_iter()
            .map(|c| {
                let message_count = cat
                    .conversation(c.id)
                    .ok()
                    .flatten()
                    .and_then(|full| serde_json::from_str::<Vec<Value>>(&full.entries).ok())
                    .map_or(0, |arr| arr.len());
                ConversationSummaryDto {
                    id: c.id,
                    career: c.career,
                    agent: c.agent,
                    title: c.title,
                    updated_at: c.updated_at,
                    created_at: c.created_at,
                    message_count,
                }
            })
            .collect())
    }

    pub fn open_conversation(&self, id: i64) -> Result<ChatStateDto, String> {
        let cat = Catalog::open_read_only(&self.catalog_path).map_err(|e| e.to_string())?;
        let conv = cat
            .conversation(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Conversation {id} not found"))?;
        let entries: Vec<Entry> = serde_json::from_str(&conv.entries).unwrap_or_default();
        let (dto, old_conn) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let old = g.connection.take();
            g.generation = g.generation.wrapping_add(1);
            g.conversation_id = Some(conv.id);
            g.resume_session_id = conv.session_id;
            g.agent_of_conversation = Some(conv.agent.clone());
            g.career = Some(conv.career);
            g.source = conv.source;
            g.agent_id = conv.agent;
            g.thread = Thread::restore(SERVER_NAME, Some(conv.title), entries);
            g.config_options.clear();
            g.permissions.clear();
            g.queued.clear();
            g.status = "off".into();
            g.error = None;
            g.pending_delta = None;
            g.flush_scheduled = false;
            (snapshot_dto(&g), old)
        };
        if let Some(old) = old_conn {
            old.close();
        }
        Ok(dto)
    }

    pub fn delete_conversation(&self, id: i64) -> Result<(), String> {
        let cat = Catalog::open(&self.catalog_path).map_err(|e| e.to_string())?;
        cat.delete_conversation(id).map_err(|e| e.to_string())?;
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.conversation_id == Some(id) {
            g.conversation_id = None;
            g.resume_session_id = None;
            g.agent_of_conversation = None;
            g.queued.clear();
            g.thread = Thread::new(SERVER_NAME);
        }
        Ok(())
    }
}

fn handle_acp_event(
    app: &AppHandle,
    inner: &Arc<Mutex<Inner>>,
    catalog_path: &Path,
    generation: u64,
    login_hint: &str,
    ev: Event,
) {
    let mut persist = false;
    {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.generation != generation {
            return;
        }
        match ev {
            Event::Ready {
                session,
                system_prompt,
                resumed,
                ..
            } => {
                g.system_prompt_sent = system_prompt;
                g.resumed = resumed;
                g.login_hint = None;
                g.auth_methods.clear();
                g.resume_session_id = g
                    .connection
                    .as_ref()
                    .and_then(|c| c.session())
                    .map(|s| s.0.to_string())
                    .or_else(|| Some(session.session_id.0.to_string()));
                g.agent_of_conversation = Some(g.agent_id.clone());
                if let Some(opts) = session.config_options {
                    g.config_options = opts;
                    let dto_opts = map_config_options(&g.config_options);
                    // Restore persisted per-agent option choices (model, effort, speed) when valid.
                    if let Some(conn) = g.connection.as_ref() {
                        for opt in &dto_opts {
                            if let Some(wanted) = g.saved_choices.get(&opt.id)
                                && wanted != &opt.current_value
                                && opt.options.iter().any(|c| &c.id == wanted)
                            {
                                let _ = conn.set_config_option(&opt.id, wanted);
                            }
                        }
                    }
                    emit_event(app, "config_options", json!({ "options": dto_opts }));
                }
                if g.connection.is_some()
                    && let Some((q, ask_ctx)) = g.queued.pop_front()
                {
                    match dispatch_prompt_locked(&mut g, &q, &ask_ctx) {
                        Ok(()) => {
                            emit_event(
                                app,
                                "status",
                                json!({ "status": "answering", "resumed": resumed }),
                            );
                        }
                        Err(msg) => {
                            g.status = "ready".into();
                            g.error = Some(msg.clone());
                            g.queued.clear();
                            let _ = g.thread.error(msg.clone());
                            emit_event(app, "error", json!({ "message": msg }));
                        }
                    }
                } else {
                    g.status = "ready".into();
                    emit_event(
                        app,
                        "status",
                        json!({ "status": "ready", "resumed": resumed }),
                    );
                }
            }
            Event::AuthRequired { methods } => {
                g.status = "no_login".into();
                g.login_hint = Some(login_hint.to_owned());
                g.auth_methods = methods
                    .into_iter()
                    .map(|m| crate::dto::ChatAuthMethodDto {
                        id: m.id.0.to_string(),
                        name: m.name,
                        description: m.description,
                    })
                    .collect();
                emit_event(
                    app,
                    "status",
                    json!({
                        "status": "no_login",
                        "loginHint": login_hint,
                        "authMethods": g.auth_methods,
                    }),
                );
            }
            Event::Update(update) => {
                let chunk_info: Option<(&'static str, String)> = match update.as_ref() {
                    SessionUpdate::AgentMessageChunk(chunk) => {
                        extract_chunk_text(&chunk.content).map(|s| ("answer", s.to_owned()))
                    }
                    SessionUpdate::AgentThoughtChunk(chunk) => {
                        extract_chunk_text(&chunk.content).map(|s| ("thought", s.to_owned()))
                    }
                    _ => None,
                };

                if let SessionUpdate::ConfigOptionUpdate(change) = update.as_ref() {
                    g.config_options = change.config_options.clone();
                    let dto_opts = map_config_options(&g.config_options);
                    emit_event(app, "config_options", json!({ "options": dto_opts }));
                }
                if let SessionUpdate::AvailableCommandsUpdate(cmds) = update.as_ref() {
                    // ADR 0015: only pass through the fixed allowlist of context-only agent commands.
                    g.agent_commands =
                        chat_commands::allowed_agent_commands(&cmds.available_commands)
                            .into_iter()
                            .map(|c| crate::dto::ChatCommandDto {
                                name: c.name,
                                description: c.description,
                                source: "agent".into(),
                            })
                            .collect();
                    let all_cmds = combined_commands(&g.agent_commands);
                    emit_event(app, "commands", json!({ "commands": all_cmds }));
                }

                let prev_usage = g.thread.usage;
                if let Some(splice) = g.thread.apply(&update) {
                    if let Some((kind, chunk_text)) = chunk_info {
                        enqueue_coalesced_delta(
                            app,
                            inner,
                            &mut g,
                            generation,
                            splice.start,
                            kind,
                            &chunk_text,
                        );
                    } else {
                        flush_pending_delta(app, &mut g);
                        emit_splice(app, &g.thread, splice);
                    }
                }
                if g.thread.usage != prev_usage
                    && let Some((used, size)) = g.thread.usage
                {
                    emit_event(app, "usage", json!({ "used": used, "size": size }));
                }
            }
            Event::Permission {
                request,
                params,
                tool,
            } => {
                flush_pending_delta(app, &mut g);
                let req_key = request.to_string();
                g.permissions.insert(req_key.clone(), request.clone());
                let splice = g.thread.permission(request, &params, &tool);
                if let Some(entry) = g.thread.entries.get(splice.start) {
                    emit_event(
                        app,
                        "permission",
                        json!({ "requestId": req_key, "index": splice.start, "entry": entry }),
                    );
                }
            }
            Event::Blocked { tool_call } => {
                flush_pending_delta(app, &mut g);
                let splice = g.thread.blocked(&tool_call);
                emit_splice(app, &g.thread, splice);
            }
            Event::TurnEnded(resp) => {
                flush_pending_delta(app, &mut g);
                g.status = "ready".into();
                let reason = match resp.as_deref().map(|r| r.stop_reason) {
                    Some(StopReason::Cancelled) => "cancelled",
                    Some(StopReason::Refusal) => "refused",
                    Some(StopReason::MaxTokens) => "out_of_tokens",
                    _ => "done",
                };
                if let Some(splice) = g.thread.ended(resp.as_deref()) {
                    emit_splice(app, &g.thread, splice);
                }
                emit_event(
                    app,
                    "turn_ended",
                    json!({ "status": "ready", "reason": reason }),
                );
                persist = true;
                if reason == "cancelled" {
                    g.queued.clear();
                } else if let Some((q, ask_ctx)) = g.queued.pop_front() {
                    match dispatch_prompt_locked(&mut g, &q, &ask_ctx) {
                        Ok(()) => {
                            emit_event(app, "status", json!({ "status": "answering" }));
                        }
                        Err(msg) => {
                            g.status = "ready".into();
                            g.error = Some(msg.clone());
                            g.queued.clear();
                            let _ = g.thread.error(msg.clone());
                            emit_event(app, "error", json!({ "message": msg }));
                        }
                    }
                }
            }
            Event::Error(msg) => {
                flush_pending_delta(app, &mut g);
                g.error = Some(msg.clone());
                g.queued.clear();
                g.status = if g.connection.is_some() {
                    "ready"
                } else {
                    "failed"
                }
                .into();
                let _ = g.thread.error(msg.clone());
                emit_event(app, "error", json!({ "message": msg }));
            }
            Event::Exited(_) => {
                flush_pending_delta(app, &mut g);
                g.status = "off".into();
                g.connection = None;
                emit_event(app, "status", json!({ "status": "off" }));
            }
            Event::Log(_) => {}
        }
    }
    if persist {
        persist_conversation(inner, catalog_path);
    }
}

fn persist_conversation(inner: &Arc<Mutex<Inner>>, catalog_path: &Path) {
    let (conv_id, career, source, agent, title, entries_json, session_id, instr) = {
        let g = inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(career) = g.career.clone() else {
            return;
        };
        let kept = g.thread.kept_entries();
        if kept.is_empty() {
            return;
        }
        let title = g
            .thread
            .title
            .clone()
            .or_else(|| g.thread.first_question().map(truncate_title))
            .unwrap_or_else(|| "Conversation".into());
        let Ok(json_str) = serde_json::to_string(&kept) else {
            return;
        };
        let sid = g
            .connection
            .as_ref()
            .and_then(|c| c.session())
            .map(|s| s.0.to_string());
        (
            g.conversation_id,
            career,
            g.source.clone(),
            g.agent_id.clone(),
            title,
            json_str,
            sid,
            g.instructions.clone(),
        )
    };

    let Ok(cat) = Catalog::open(catalog_path) else {
        return;
    };
    let id = match conv_id {
        Some(id) => id,
        None => match cat.create_conversation(&career, source.as_deref(), &agent) {
            Ok(id) => {
                let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
                if g.conversation_id.is_none() {
                    g.conversation_id = Some(id);
                }
                id
            }
            Err(_) => return,
        },
    };
    let _ = cat.save_conversation(
        id,
        session_id.as_deref(),
        &title,
        &entries_json,
        Some(&instr),
    );
}

fn expand_scoutr_command(text: &str, language: Language) -> String {
    let Some(name) = text.strip_prefix('/') else {
        return text.to_owned();
    };
    let (name, rest) = name.split_once(char::is_whitespace).unwrap_or((name, ""));
    match chat_commands::SCOUTR_COMMANDS
        .iter()
        .find(|c| c.name == name)
    {
        Some(command) => {
            let prompt = match language {
                Language::English => command.prompt_en,
                Language::Portuguese => command.prompt_pt,
            };
            if rest.trim().is_empty() {
                prompt.to_owned()
            } else {
                format!("{prompt}\n{}", rest.trim())
            }
        }
        None => text.to_owned(),
    }
}

fn dispatch_prompt_locked(
    g: &mut Inner,
    question: &str,
    ask_ctx: &AskContext,
) -> Result<(), String> {
    let instr = (!g.system_prompt_sent).then_some(g.instructions.as_str());
    let blocks = fm_chat::prompt_blocks(instr, ask_ctx, question);
    let conn = g
        .connection
        .as_ref()
        .ok_or_else(|| String::from("Chat session is not connected."))?;
    conn.prompt(blocks)
        .map_err(|e| format!("Failed to send prompt: {e}"))?;
    g.system_prompt_sent = true;
    g.status = "answering".into();
    g.error = None;
    Ok(())
}

fn truncate_title(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut out: String = trimmed.chars().take(TITLE_CHARS).collect();
    if trimmed.chars().count() > TITLE_CHARS {
        out.push('…');
    }
    out
}

fn extract_chunk_text(content: &ContentBlock) -> Option<&str> {
    match content {
        ContentBlock::Text(text) => (!text.text.is_empty()).then_some(text.text.as_str()),
        _ => None,
    }
}

fn flush_pending_delta(app: &AppHandle, g: &mut Inner) {
    if let Some(pending) = g.pending_delta.take()
        && !pending.delta.is_empty()
    {
        emit_event(
            app,
            "entry_delta",
            json!({
                "index": pending.index,
                "kind": pending.kind,
                "delta": pending.delta,
            }),
        );
    }
}

fn enqueue_coalesced_delta(
    app: &AppHandle,
    inner: &Arc<Mutex<Inner>>,
    g: &mut Inner,
    generation: u64,
    index: usize,
    kind: &'static str,
    delta: &str,
) {
    if delta.is_empty() {
        return;
    }
    let same_target = g
        .pending_delta
        .as_ref()
        .is_some_and(|p| p.index == index && p.kind == kind);
    if !same_target {
        flush_pending_delta(app, g);
    }
    if let Some(pending) = g.pending_delta.as_mut() {
        pending.delta.push_str(delta);
    } else {
        g.pending_delta = Some(PendingDelta {
            index,
            kind,
            delta: delta.to_owned(),
        });
    }
    if !g.flush_scheduled {
        g.flush_scheduled = true;
        schedule_coalesced_flush(app.clone(), Arc::clone(inner), generation);
    }
}

/// Single reusable background coalescer thread so rapid ACP streaming deltas never spawn
/// 50 OS threads/sec (ADR 0016).
struct CoalesceTask {
    app: AppHandle,
    inner: Arc<Mutex<Inner>>,
    generation: u64,
}

fn schedule_coalesced_flush(app: AppHandle, inner: Arc<Mutex<Inner>>, generation: u64) {
    let task = CoalesceTask {
        app,
        inner,
        generation,
    };
    static QUEUE: OnceLock<Arc<(Mutex<Vec<CoalesceTask>>, Condvar)>> = OnceLock::new();
    let q = QUEUE.get_or_init(|| {
        let arc = Arc::new((Mutex::new(Vec::<CoalesceTask>::new()), Condvar::new()));
        let worker = Arc::clone(&arc);
        let _ = std::thread::Builder::new()
            .name("scoutr-chat-flusher".into())
            .spawn(move || {
                loop {
                    let batch = {
                        let mut pending = worker.0.lock().unwrap_or_else(|e| e.into_inner());
                        while pending.is_empty() {
                            pending = worker.1.wait(pending).unwrap_or_else(|e| e.into_inner());
                        }
                        std::mem::take(&mut *pending)
                    };
                    std::thread::sleep(Duration::from_millis(CHUNK_COALESCE_MS));
                    for t in batch {
                        let mut guard = t.inner.lock().unwrap_or_else(|e| e.into_inner());
                        guard.flush_scheduled = false;
                        if guard.generation == t.generation {
                            flush_pending_delta(&t.app, &mut guard);
                        } else {
                            guard.pending_delta = None;
                        }
                    }
                }
            });
        arc
    });
    let mut pending = q.0.lock().unwrap_or_else(|e| e.into_inner());
    pending.push(task);
    q.1.notify_one();
}

fn emit_splice(app: &AppHandle, thread: &Thread, splice: fm_chat::thread::Splice) {
    let kind = if splice.removed == 0 {
        "entry_append"
    } else {
        "entry_delta"
    };
    for idx in splice.start..(splice.start + splice.inserted).min(thread.entries.len()) {
        if let Some(entry) = thread.entries.get(idx) {
            emit_event(app, kind, json!({ "index": idx, "entry": entry }));
        }
    }
}

fn emit_event(app: &AppHandle, kind: &str, payload: Value) {
    let _ = app.emit(
        CHAT_EVENT_NAME,
        ChatEventEnvelope {
            kind: kind.to_owned(),
            payload,
        },
    );
}

fn resolve_preset(id: &str) -> Option<&'static Preset> {
    if id == CUSTOM.id {
        Some(&CUSTOM)
    } else {
        fm_chat::preset(id)
    }
}

fn map_config_options(options: &[SessionConfigOption]) -> Vec<ChatConfigOptionDto> {
    options
        .iter()
        .filter(|opt| acp::user_may_set(opt))
        .filter_map(|opt| {
            let SessionConfigKind::Select(select) = &opt.kind else {
                return None;
            };
            let is_model = opt.category == Some(SessionConfigOptionCategory::Model);
            let choices = match &select.options {
                SessionConfigSelectOptions::Ungrouped(items) => items
                    .iter()
                    .map(|c| {
                        let id = c.value.0.to_string();
                        if is_model {
                            let (group, label) = infer_model_provider(&id, &c.name);
                            ChatOptionChoiceDto { id, label, group }
                        } else {
                            ChatOptionChoiceDto {
                                id,
                                label: c.name.clone(),
                                group: None,
                            }
                        }
                    })
                    .collect(),
                SessionConfigSelectOptions::Grouped(groups) => groups
                    .iter()
                    .flat_map(|grp| {
                        grp.options.iter().map(|c| ChatOptionChoiceDto {
                            id: c.value.0.to_string(),
                            label: c.name.clone(),
                            group: Some(grp.name.clone()),
                        })
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let category = match opt.category {
                Some(SessionConfigOptionCategory::Model) => "model",
                Some(SessionConfigOptionCategory::ThoughtLevel) => "thought_level",
                Some(SessionConfigOptionCategory::Speed) => "speed",
                _ => "other",
            };
            Some(ChatConfigOptionDto {
                id: opt.id.0.to_string(),
                label: opt.name.clone(),
                category: category.to_owned(),
                current_value: select.current_value.0.to_string(),
                options: choices,
            })
        })
        .collect()
}

fn humanize_provider_slug(raw: &str) -> String {
    let trimmed = raw.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "cliproxyapi" => "CLIProxyAPI".into(),
        "nexus-fireworks" => "Nexus Fireworks".into(),
        "opencode" => "OpenCode".into(),
        "openai" => "OpenAI".into(),
        "anthropic" => "Anthropic".into(),
        "google" | "gemini" => "Google".into(),
        "openrouter" => "OpenRouter".into(),
        "deepseek" => "DeepSeek".into(),
        "xai" => "xAI".into(),
        "groq" => "Groq".into(),
        "ollama" => "Ollama".into(),
        "github-copilot" => "GitHub Copilot".into(),
        _ => {
            if trimmed.chars().any(char::is_uppercase) && !trimmed.contains(['-', '_']) {
                trimmed.to_owned()
            } else {
                trimmed
                    .split(['-', '_', ' '])
                    .filter(|s| !s.is_empty())
                    .map(|part| {
                        let lower = part.to_ascii_lowercase();
                        if matches!(lower.as_str(), "ai" | "api" | "cli" | "llm") {
                            lower.to_ascii_uppercase()
                        } else {
                            let mut chars = part.chars();
                            match chars.next() {
                                Some(first) => {
                                    first.to_uppercase().collect::<String>() + chars.as_str()
                                }
                                None => String::new(),
                            }
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        }
    }
}

fn infer_model_provider(id: &str, name: &str) -> (Option<String>, String) {
    let trimmed = name.trim();
    if let Some((prefix, rest)) = trimmed.split_once(" / ") {
        let p = prefix.trim();
        let r = rest.trim();
        if !p.is_empty() && !r.is_empty() {
            return (Some(humanize_provider_slug(p)), r.to_owned());
        }
    }
    if let Some((prefix, _)) = id.split_once('/') {
        let p = prefix.trim();
        if !p.is_empty() {
            let label = if trimmed.is_empty() {
                id.to_owned()
            } else {
                trimmed.to_owned()
            };
            return (Some(humanize_provider_slug(p)), label);
        }
    }
    (None, trimmed.to_owned())
}

fn snapshot_dto(g: &Inner) -> ChatStateDto {
    let entries = g
        .thread
        .entries
        .iter()
        .filter_map(|e| serde_json::to_value(e).ok())
        .collect();
    ChatStateDto {
        status: g.status.clone(),
        agent_id: g.agent_id.clone(),
        conversation_id: g.conversation_id,
        career: g.career.clone(),
        title: g.thread.title.clone(),
        entries,
        config_options: map_config_options(&g.config_options),
        usage: g
            .thread
            .usage
            .map(|(used, size)| ChatUsageDto { used, size }),
        login_hint: (g.status == "no_login")
            .then(|| g.login_hint.clone())
            .flatten(),
        error: g.error.clone(),
        resumed: g.resumed,
        auth_methods: g.auth_methods.clone(),
        available_commands: combined_commands(&g.agent_commands),
    }
}

fn combined_commands(agent_cmds: &[crate::dto::ChatCommandDto]) -> Vec<crate::dto::ChatCommandDto> {
    let mut out: Vec<crate::dto::ChatCommandDto> = chat_commands::SCOUTR_COMMANDS
        .iter()
        .map(|c| crate::dto::ChatCommandDto {
            name: c.name.to_owned(),
            description: c.label_en.to_owned(),
            source: "scoutr".into(),
        })
        .collect();
    for c in agent_cmds {
        if chat_commands::AGENT_COMMANDS.contains(&c.name.as_str())
            && !out.iter().any(|existing| existing.name == c.name)
        {
            out.push(c.clone());
        }
    }
    out
}

fn program_on_path(program: &str) -> bool {
    if program.is_empty() {
        return false;
    }
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    let candidates: Vec<String> = if cfg!(windows) {
        vec![
            program.to_owned(),
            format!("{program}.exe"),
            format!("{program}.cmd"),
            format!("{program}.bat"),
        ]
    } else {
        vec![program.to_owned()]
    };
    std::env::split_paths(&paths).any(|dir| candidates.iter().any(|c| dir.join(c).is_file()))
}

#[cfg(test)]
mod chat_bridge_tests {
    use super::*;

    #[test]
    fn combined_commands_filters_to_adr0015_allowlist_and_deduplicates() {
        let agent = vec![
            crate::dto::ChatCommandDto {
                name: "compact".to_owned(),
                description: "Compact session".to_owned(),
                source: "agent".to_owned(),
            },
            crate::dto::ChatCommandDto {
                name: "compact".to_owned(),
                description: "Duplicate compact".to_owned(),
                source: "agent".to_owned(),
            },
            crate::dto::ChatCommandDto {
                name: "init".to_owned(),
                description: "Should be blocked by ADR 0015".to_owned(),
                source: "agent".to_owned(),
            },
            crate::dto::ChatCommandDto {
                name: "permissions".to_owned(),
                description: "Should be blocked by ADR 0015".to_owned(),
                source: "agent".to_owned(),
            },
        ];
        let merged = combined_commands(&agent);
        assert!(merged.iter().any(|c| c.name == "compact"));
        assert!(!merged.iter().any(|c| c.name == "init"));
        assert!(!merged.iter().any(|c| c.name == "permissions"));
        let compact_count = merged.iter().filter(|c| c.name == "compact").count();
        assert_eq!(
            compact_count, 1,
            "duplicate slash command should be deduplicated"
        );
    }

    #[test]
    fn snapshot_dto_only_exposes_login_hint_when_no_login() {
        let mut inner = Inner {
            login_hint: Some("Run `opencode auth login`".into()),
            status: "ready".into(),
            ..Default::default()
        };
        assert!(snapshot_dto(&inner).login_hint.is_none());

        inner.status = "starting".into();
        assert!(snapshot_dto(&inner).login_hint.is_none());

        inner.status = "no_login".into();
        assert_eq!(
            snapshot_dto(&inner).login_hint.as_deref(),
            Some("Run `opencode auth login`")
        );
    }
}
