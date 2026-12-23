//! GPUI-free chat session runtime (`ChatRuntime` / `ChatHandle`) over `std::thread` + callback
//! sink `Arc<dyn Fn(RuntimeEvent) + Send + Sync>`.
//!
//! Designed for Tauri (`fm-desktop`) or any other host UI:
//! - Lazy agent spawning with off-thread user-MCP discovery and clean process-group shutdown.
//! - ~20 ms frame-coalescing of rapid `AgentMessageChunk` / `AgentThoughtChunk` deltas, flushing
//!   immediately before any non-chunk event so ordering is exact and UIs never thrash.
//! - Per-career conversation persistence in `fm-store::Catalog` with `session/load` resume.
//! - PATH probe (`available_agents_status`) for `opencode`, `npx`, `agy`, and `pi`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use fm_mcp::Policy;
use fm_mcp::fog::FogOfWar;
use fm_store::{Catalog, ConversationSummary};
use serde::{Deserialize, Serialize};

use crate::acp::{
    self, AuthMethodAgent, AvailableCommand, Connection, ContentBlock, Event, SessionConfigKind,
    SessionConfigOption, SessionConfigOptionCategory, SessionConfigSelectOptions, SessionId,
    SessionUpdate,
};
use crate::commands;
use crate::pi::local;
use crate::thread::{Ending, Entry, Permission, Splice, Thread};
use crate::{
    CLAUDE_API_KEY_ENV, CUSTOM, ChatPreferences, ClaudeLogin, Context, Fence, HostEnv, Language,
    OwnServer, PRESETS, Preset, Rules, SERVER_NAME, custom_launch, preset, program_name,
    prompt_blocks, scoutr_server, work_dir,
};

/// Coalescing window for rapid answer/thought text deltas.
pub const COALESCE_WINDOW: Duration = Duration::from_millis(20);

/// Maximum character length for a conversation title derived from the first question.
const TITLE_CHARS: usize = 60;

/// Availability status of one preset agent binary on `PATH`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStatus {
    pub id: String,
    pub label: String,
    pub program: String,
    pub available: bool,
    pub resolved_path: Option<String>,
    pub unfenced: bool,
    pub login_hint: String,
}

/// Probe `PATH` for every built-in preset (`opencode`, `npx` for Claude/Codex, `agy`, `pi`).
pub fn available_agents_status() -> Vec<AgentStatus> {
    let path_var = std::env::var_os("PATH");
    available_agents_status_in(path_var.as_deref())
}

fn available_agents_status_in(path_var: Option<&OsStr>) -> Vec<AgentStatus> {
    PRESETS
        .iter()
        .map(|p| {
            let bin = program_name(p.program);
            let resolved = find_on_path(&bin, path_var);
            AgentStatus {
                id: p.id.to_owned(),
                label: p.label.to_owned(),
                program: bin,
                available: resolved.is_some(),
                resolved_path: resolved.map(|path| path.display().to_string()),
                unfenced: p.fence == Fence::None,
                login_hint: p.login_hint.to_owned(),
            }
        })
        .collect()
}

fn find_on_path(program: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    if program.is_empty() {
        return None;
    }
    let candidate = Path::new(program);
    if candidate.components().count() > 1 {
        return is_executable_file(candidate).then(|| candidate.to_path_buf());
    }
    let path_var = path_var?;
    for dir in std::env::split_paths(path_var) {
        let full = dir.join(program);
        if is_executable_file(&full) {
            return Some(full);
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = dir.join(format!("{program}.{ext}"));
                if is_executable_file(&with_ext) {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Lifecycle state of the chat agent session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SessionStatus {
    #[default]
    Off,
    Starting,
    Ready,
    Answering,
    NoLogin {
        hint: String,
        methods: Vec<AuthMethodAgent>,
    },
    Failed {
        message: String,
    },
}

/// One selectable value of a [`ConfigChoice`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigOptionValue {
    pub value: String,
    pub name: String,
}

/// Serializable model / effort / speed selector exposed to the UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigChoice {
    pub id: String,
    pub name: String,
    pub category: String,
    pub current_value: String,
    pub options: Vec<ConfigOptionValue>,
}

/// Serializable summary of a stored conversation (mirrors `fm_store::ConversationSummary`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationSummaryDto {
    pub id: i64,
    pub career: String,
    pub source: Option<String>,
    pub agent: String,
    pub session_id: Option<String>,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

impl From<ConversationSummary> for ConversationSummaryDto {
    fn from(s: ConversationSummary) -> Self {
        Self {
            id: s.id,
            career: s.career,
            source: s.source,
            agent: s.agent,
            session_id: s.session_id,
            title: s.title,
            created_at: s.created_at,
            updated_at: s.updated_at,
        }
    }
}

/// The active career/save scope for conversation history.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveScope {
    pub career: String,
    pub source: Option<String>,
}

/// Host configuration for [`ChatRuntime`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuntimeConfig {
    pub chat: ChatPreferences,
    pub fog_of_war: bool,
    pub language: Language,
    pub bridge_addr: String,
    pub catalog: PathBuf,
    /// Parent directory for the Chat's empty working directory (`<data_dir>/chat`).
    pub data_dir: PathBuf,
    /// Host executable started as `fm-scoutr mcp ...` / `acp-gate` / `pi-chat`.
    pub exe: PathBuf,
}

impl RuntimeConfig {
    pub fn preset(&self) -> Option<&'static Preset> {
        if self.chat.agent == CUSTOM.id {
            Some(&CUSTOM)
        } else {
            preset(&self.chat.agent)
        }
    }

    fn policy(&self) -> Policy {
        Policy {
            read_only: true,
            proposals: self.chat.proposals,
            fog_of_war: Some(if self.fog_of_war {
                FogOfWar::On
            } else {
                FogOfWar::Off
            }),
        }
    }

    fn rules(&self) -> Rules {
        Rules {
            fog_of_war: self.policy().fog_of_war,
            read_only: true,
            proposals: self.chat.proposals,
            language: Some(self.language.instruction_name().to_owned()),
        }
    }

    fn check_launch(&self, preset: &Preset) -> Result<(), String> {
        if preset.id == CUSTOM.id {
            return custom_launch(&self.chat.custom_command).map(|_| ());
        }
        if preset.id == "claude"
            && self.chat.claude_login == ClaudeLogin::ApiKey
            && std::env::var_os(CLAUDE_API_KEY_ENV).is_none_or(|key| key.is_empty())
        {
            return Err(match self.language {
                Language::English => format!(
                    "{CLAUDE_API_KEY_ENV} is not set. Set it in the environment Scoutr starts from; \
                     Scoutr never stores the key."
                ),
                Language::Portuguese => format!(
                    "{CLAUDE_API_KEY_ENV} não está definida. Define-a no ambiente a partir do qual \
                     o Scoutr arranca; o Scoutr nunca guarda a chave."
                ),
            });
        }
        Ok(())
    }

    fn launch_with(&self, preset: &Preset, own: &[OwnServer]) -> Result<acp::Launch, String> {
        if preset.id == CUSTOM.id {
            return custom_launch(&self.chat.custom_command);
        }
        let mut launch = preset.launch(own);
        if preset.fence == Fence::Pi {
            launch.program = self.exe.to_string_lossy().into_owned();
            launch.args = vec![crate::pi::COMMAND.to_owned()];
            launch.unset.push(local::APPROVAL.to_owned());
        }
        if preset.id == "claude" && self.chat.claude_login == ClaudeLogin::Subscription {
            launch.unset.push(CLAUDE_API_KEY_ENV.to_owned());
        }
        Ok(launch)
    }
}

/// Complete serializable snapshot of runtime state for UI hydration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuntimeSnapshot {
    pub status: SessionStatus,
    pub agent_id: String,
    pub agent_label: String,
    pub unfenced: bool,
    pub conversation_id: Option<i64>,
    pub session_id: Option<String>,
    pub title: Option<String>,
    pub entries: Vec<Entry>,
    pub usage: Option<(u64, u64)>,
    pub commands: Vec<AvailableCommand>,
    pub choices: Vec<ConfigChoice>,
    pub notice: Option<String>,
    pub unresumed: bool,
}

/// Events emitted by [`ChatRuntime`] to the downstream UI sink.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum RuntimeEvent {
    StatusChanged {
        status: SessionStatus,
    },
    /// Structural update to `Thread::entries` covering `splice.start..splice.start + splice.inserted`.
    ThreadSpliced {
        splice: Splice,
        entries: Vec<Entry>,
    },
    /// Full thread replacement (new conversation, loaded conversation, or unresumed reset).
    ThreadReplaced {
        conversation_id: Option<i64>,
        title: Option<String>,
        entries: Vec<Entry>,
        usage: Option<(u64, u64)>,
    },
    /// Frame-coalesced text delta appended to an existing `Entry::Answer` or `Entry::Thought`.
    ChunkDelta {
        entry_index: usize,
        thought: bool,
        delta: String,
    },
    UsageUpdated {
        used: u64,
        size: u64,
    },
    TitleUpdated {
        title: String,
    },
    CommandsUpdated {
        commands: Vec<AvailableCommand>,
    },
    ConfigUpdated {
        choices: Vec<ConfigChoice>,
    },
    ChoiceRemembered {
        agent: String,
        option: String,
        value: String,
    },
    PermissionRequested {
        permission: Permission,
    },
    Notice {
        message: Option<String>,
    },
    TurnEnded {
        reason: Option<Ending>,
    },
    HistoryUpdated {
        conversations: Vec<ConversationSummaryDto>,
    },
    Log {
        line: String,
    },
}

/// Cloneable handle to control a running [`ChatRuntime`] from any thread or Tauri command.
#[derive(Clone)]
pub struct ChatHandle {
    tx: Sender<Msg>,
}

/// Owns the GPUI-free background chat runtime thread and shuts down the child agent process group
/// cleanly on drop.
pub struct ChatRuntime {
    tx: Sender<Msg>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl ChatRuntime {
    /// Start a new GPUI-free chat runtime forwarding [`RuntimeEvent`]s to `sink`.
    pub fn new(config: RuntimeConfig, sink: Arc<dyn Fn(RuntimeEvent) + Send + Sync>) -> Self {
        Self::with_coalesce_window(config, sink, COALESCE_WINDOW)
    }

    /// Start a new runtime with a custom chunk-coalescing window (useful for tests).
    pub fn with_coalesce_window(
        config: RuntimeConfig,
        sink: Arc<dyn Fn(RuntimeEvent) + Send + Sync>,
        coalesce_window: Duration,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<Msg>();
        let worker_tx = tx.clone();
        let worker = thread::Builder::new()
            .name("fm-chat-runtime".into())
            .spawn(move || run_loop(config, sink, coalesce_window, worker_tx, rx))
            .expect("spawn fm-chat-runtime thread");
        Self {
            tx,
            worker: Mutex::new(Some(worker)),
        }
    }

    /// Obtain a cloneable handle suitable for Tauri managed state.
    pub fn handle(&self) -> ChatHandle {
        ChatHandle {
            tx: self.tx.clone(),
        }
    }

    /// Check `PATH` availability for all built-in agents (`opencode`, `npx`, `agy`, `pi`).
    pub fn available_agents_status() -> Vec<AgentStatus> {
        available_agents_status()
    }

    pub fn start_session(&self) -> Result<(), String> {
        self.handle().start_session()
    }

    pub fn send_prompt(&self, text: String, context: Context) -> Result<(), String> {
        self.handle().send_prompt(text, context)
    }

    pub fn cancel_turn(&self) -> Result<(), String> {
        self.handle().cancel_turn()
    }

    pub fn set_config_option(&self, option_id: String, value: String) -> Result<(), String> {
        self.handle().set_config_option(option_id, value)
    }

    pub fn answer_permission(
        &self,
        request: acp::RequestId,
        option_id: Option<String>,
    ) -> Result<(), String> {
        self.handle().answer_permission(request, option_id)
    }

    pub fn authenticate(&self, method: acp::AuthMethodId) -> Result<(), String> {
        self.handle().authenticate(method)
    }

    pub fn load_conversation(&self, id: i64) -> Result<RuntimeSnapshot, String> {
        self.handle().load_conversation(id)
    }

    pub fn new_conversation(&self) -> Result<(), String> {
        self.handle().new_conversation()
    }

    pub fn list_conversations(
        &self,
        career: Option<String>,
    ) -> Result<Vec<ConversationSummaryDto>, String> {
        self.handle().list_conversations(career)
    }

    pub fn delete_conversation(&self, id: i64) -> Result<(), String> {
        self.handle().delete_conversation(id)
    }

    pub fn set_config(&self, config: RuntimeConfig) -> Result<(), String> {
        self.handle().set_config(config)
    }

    pub fn set_save(&self, save: Option<SaveScope>) -> Result<(), String> {
        self.handle().set_save(save)
    }

    pub fn snapshot(&self) -> Result<RuntimeSnapshot, String> {
        self.handle().snapshot()
    }

    /// Cleanly terminate the active agent process group and stop the runtime worker thread.
    pub fn shutdown(&self) {
        let _ = self.tx.send(Msg::Shutdown);
        if let Some(handle) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
    }

    #[cfg(test)]
    fn attach_connection(&self, connection: Connection) -> Result<(), String> {
        self.handle()
            .call(|reply| Cmd::AttachTestConnection { connection, reply })
    }

    #[cfg(test)]
    fn feed_event(&self, event: Event) -> Result<(), String> {
        self.tx
            .send(Msg::TestFeed(event))
            .map_err(|_| "chat runtime is shut down".to_owned())
    }
}

impl Drop for ChatRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl ChatHandle {
    fn call<T>(&self, build: impl FnOnce(Sender<Result<T, String>>) -> Cmd) -> Result<T, String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(Msg::Command(build(reply_tx)))
            .map_err(|_| "chat runtime is shut down".to_owned())?;
        reply_rx
            .recv()
            .map_err(|_| "chat runtime terminated before replying".to_owned())?
    }

    /// Lazily start the configured agent session if not already running.
    pub fn start_session(&self) -> Result<(), String> {
        self.call(|reply| Cmd::StartSession { reply })
    }

    /// Send a user prompt (expanding Scoutr `/` commands), lazily starting the agent if needed.
    pub fn send_prompt(&self, text: String, context: Context) -> Result<(), String> {
        self.call(|reply| Cmd::SendPrompt {
            text,
            context,
            reply,
        })
    }

    /// Cancel the active turn and any pending permission requests.
    pub fn cancel_turn(&self) -> Result<(), String> {
        self.call(|reply| Cmd::CancelTurn { reply })
    }

    /// Change an allowed session config option (model, effort, or speed).
    pub fn set_config_option(&self, option_id: String, value: String) -> Result<(), String> {
        self.call(|reply| Cmd::SetConfigOption {
            option_id,
            value,
            reply,
        })
    }

    /// Answer an active ACP permission request (`None` cancels/refuses it).
    pub fn answer_permission(
        &self,
        request: acp::RequestId,
        option_id: Option<String>,
    ) -> Result<(), String> {
        self.call(|reply| Cmd::AnswerPermission {
            request,
            option_id,
            reply,
        })
    }

    /// Invoke an agent-run login method advertised in [`SessionStatus::NoLogin`].
    pub fn authenticate(&self, method: acp::AuthMethodId) -> Result<(), String> {
        self.call(|reply| Cmd::Authenticate { method, reply })
    }

    /// Load a persisted conversation from `fm-store` and start/resume its agent session.
    pub fn load_conversation(&self, id: i64) -> Result<RuntimeSnapshot, String> {
        self.call(|reply| Cmd::LoadConversation { id, reply })
    }

    /// Stop the current agent and reset to a fresh empty conversation.
    pub fn new_conversation(&self) -> Result<(), String> {
        self.call(|reply| Cmd::NewConversation { reply })
    }

    /// List persisted conversations for `career` (or the current [`SaveScope`] career).
    pub fn list_conversations(
        &self,
        career: Option<String>,
    ) -> Result<Vec<ConversationSummaryDto>, String> {
        self.call(|reply| Cmd::ListConversations { career, reply })
    }

    /// Delete a persisted conversation from `fm-store` (clearing the open thread if it matches).
    pub fn delete_conversation(&self, id: i64) -> Result<(), String> {
        self.call(|reply| Cmd::DeleteConversation { id, reply })
    }

    /// Update runtime configuration; restarts the agent cleanly if any agent-facing field changed.
    pub fn set_config(&self, config: RuntimeConfig) -> Result<(), String> {
        self.call(|reply| Cmd::SetConfig { config, reply })
    }

    /// Update the active career/save scope. Switching careers starts a clean thread.
    pub fn set_save(&self, save: Option<SaveScope>) -> Result<(), String> {
        self.call(|reply| Cmd::SetSave { save, reply })
    }

    /// Return a complete snapshot of the current runtime state.
    pub fn snapshot(&self) -> Result<RuntimeSnapshot, String> {
        self.call(|reply| Cmd::Snapshot { reply })
    }

    /// Check `PATH` availability for all built-in agents (`opencode`, `npx`, `agy`, `pi`).
    pub fn available_agents_status(&self) -> Vec<AgentStatus> {
        available_agents_status()
    }
}

enum Msg {
    Command(Cmd),
    Acp {
        generation: u64,
        event: Event,
    },
    OwnServersListed {
        generation: u64,
        preset: &'static Preset,
        result: std::io::Result<Vec<OwnServer>>,
    },
    #[cfg(test)]
    TestFeed(Event),
    Shutdown,
}

enum Cmd {
    StartSession {
        reply: Sender<Result<(), String>>,
    },
    SendPrompt {
        text: String,
        context: Context,
        reply: Sender<Result<(), String>>,
    },
    CancelTurn {
        reply: Sender<Result<(), String>>,
    },
    SetConfigOption {
        option_id: String,
        value: String,
        reply: Sender<Result<(), String>>,
    },
    AnswerPermission {
        request: acp::RequestId,
        option_id: Option<String>,
        reply: Sender<Result<(), String>>,
    },
    Authenticate {
        method: acp::AuthMethodId,
        reply: Sender<Result<(), String>>,
    },
    LoadConversation {
        id: i64,
        reply: Sender<Result<RuntimeSnapshot, String>>,
    },
    NewConversation {
        reply: Sender<Result<(), String>>,
    },
    ListConversations {
        career: Option<String>,
        reply: Sender<Result<Vec<ConversationSummaryDto>, String>>,
    },
    DeleteConversation {
        id: i64,
        reply: Sender<Result<(), String>>,
    },
    SetConfig {
        config: RuntimeConfig,
        reply: Sender<Result<(), String>>,
    },
    SetSave {
        save: Option<SaveScope>,
        reply: Sender<Result<(), String>>,
    },
    Snapshot {
        reply: Sender<Result<RuntimeSnapshot, String>>,
    },
    #[cfg(test)]
    AttachTestConnection {
        connection: Connection,
        reply: Sender<Result<(), String>>,
    },
}

struct PendingChunk {
    entry_index: usize,
    thought: bool,
    delta: String,
    created: bool,
    deadline: Instant,
}

struct State {
    config: RuntimeConfig,
    sink: Arc<dyn Fn(RuntimeEvent) + Send + Sync>,
    tx: Sender<Msg>,
    coalesce_window: Duration,

    generation: u64,
    status: SessionStatus,
    connection: Option<Connection>,
    thread: Thread,
    save: Option<SaveScope>,
    conversation_id: Option<i64>,
    session_id: Option<String>,
    agent_of_conversation: Option<String>,
    commands: Vec<AvailableCommand>,
    config_options: Vec<SessionConfigOption>,
    instructions: Option<String>,
    sent_instructions: Option<String>,
    queued: Vec<(String, Context)>,
    notice: Option<String>,
    unresumed: bool,
    log: Vec<String>,
    pending_chunk: Option<PendingChunk>,
}

fn run_loop(
    config: RuntimeConfig,
    sink: Arc<dyn Fn(RuntimeEvent) + Send + Sync>,
    coalesce_window: Duration,
    tx: Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
) {
    let mut state = State {
        config,
        sink,
        tx,
        coalesce_window,
        generation: 0,
        status: SessionStatus::Off,
        connection: None,
        thread: Thread::new(SERVER_NAME),
        save: None,
        conversation_id: None,
        session_id: None,
        agent_of_conversation: None,
        commands: Vec::new(),
        config_options: Vec::new(),
        instructions: None,
        sent_instructions: None,
        queued: Vec::new(),
        notice: None,
        unresumed: false,
        log: Vec::new(),
        pending_chunk: None,
    };

    loop {
        let msg = if let Some(pending) = &state.pending_chunk {
            let wait = pending.deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => {
                    state.flush_chunk();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(msg) => msg,
                Err(_) => break,
            }
        };

        match msg {
            Msg::Shutdown => {
                state.flush_chunk();
                state.stop();
                break;
            }
            Msg::Acp { generation, event } => {
                if generation == state.generation {
                    state.handle_acp(event);
                }
            }
            Msg::OwnServersListed {
                generation,
                preset,
                result,
            } => {
                if generation == state.generation {
                    state.finish_start_with_servers(preset, result);
                }
            }
            #[cfg(test)]
            Msg::TestFeed(event) => {
                state.handle_acp(event);
            }
            Msg::Command(cmd) => {
                state.flush_chunk();
                state.handle_command(cmd);
            }
        }
    }
}

impl State {
    fn emit(&self, event: RuntimeEvent) {
        (self.sink)(event);
    }

    fn set_status(&mut self, next: SessionStatus) {
        if self.status != next {
            self.status = next.clone();
            self.emit(RuntimeEvent::StatusChanged { status: next });
        }
    }

    fn set_notice(&mut self, notice: Option<String>) {
        if self.notice != notice {
            self.notice = notice.clone();
            self.emit(RuntimeEvent::Notice { message: notice });
        }
    }

    fn emit_splice(&self, splice: Splice) {
        let end = (splice.start + splice.inserted).min(self.thread.entries.len());
        let entries = if splice.start <= end {
            self.thread.entries[splice.start..end].to_vec()
        } else {
            Vec::new()
        };
        self.emit(RuntimeEvent::ThreadSpliced { splice, entries });
    }

    fn emit_thread_replaced(&self) {
        self.emit(RuntimeEvent::ThreadReplaced {
            conversation_id: self.conversation_id,
            title: self.thread.title.clone(),
            entries: self.thread.entries.clone(),
            usage: self.thread.usage,
        });
    }

    fn flush_chunk(&mut self) {
        let Some(pending) = self.pending_chunk.take() else {
            return;
        };
        if pending.created {
            let entry = self.thread.entries.get(pending.entry_index).cloned();
            if let Some(entry) = entry {
                self.emit(RuntimeEvent::ThreadSpliced {
                    splice: Splice {
                        start: pending.entry_index,
                        removed: 0,
                        inserted: 1,
                    },
                    entries: vec![entry],
                });
            }
        } else if !pending.delta.is_empty() {
            self.emit(RuntimeEvent::ChunkDelta {
                entry_index: pending.entry_index,
                thought: pending.thought,
                delta: pending.delta,
            });
        }
    }

    fn snapshot(&self) -> RuntimeSnapshot {
        let preset_ref = self.config.preset();
        RuntimeSnapshot {
            status: self.status.clone(),
            agent_id: self.config.chat.agent.clone(),
            agent_label: preset_ref.map_or("?", |p| p.label).to_owned(),
            unfenced: preset_ref.is_some_and(|p| p.fence == Fence::None),
            conversation_id: self.conversation_id,
            session_id: self.session_id.clone(),
            title: self.thread.title.clone(),
            entries: self.thread.entries.clone(),
            usage: self.thread.usage,
            commands: self.commands.clone(),
            choices: config_choices(&self.config_options),
            notice: self.notice.clone(),
            unresumed: self.unresumed,
        }
    }

    fn handle_command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::StartSession { reply } => {
                if matches!(
                    self.status,
                    SessionStatus::Off
                        | SessionStatus::Failed { .. }
                        | SessionStatus::NoLogin { .. }
                ) {
                    self.stop_keeping_queue();
                    self.start();
                }
                let _ = reply.send(Ok(()));
            }
            Cmd::SendPrompt {
                text,
                context,
                reply,
            } => {
                let res = self.send_prompt(&text, context);
                let _ = reply.send(res);
            }
            Cmd::CancelTurn { reply } => {
                let res = match &self.connection {
                    Some(conn) => conn.cancel().map_err(|e| e.to_string()),
                    None => Ok(()),
                };
                let _ = reply.send(res);
            }
            Cmd::SetConfigOption {
                option_id,
                value,
                reply,
            } => {
                let res = self.set_config_option(&option_id, &value);
                let _ = reply.send(res);
            }
            Cmd::AnswerPermission {
                request,
                option_id,
                reply,
            } => {
                let res = self.answer_permission(&request, option_id.as_deref());
                let _ = reply.send(res);
            }
            Cmd::Authenticate { method, reply } => {
                let res = match &self.connection {
                    Some(conn) => match conn.authenticate(method) {
                        Ok(()) => {
                            self.set_status(SessionStatus::Starting);
                            Ok(())
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            self.set_status(SessionStatus::Failed {
                                message: msg.clone(),
                            });
                            Err(msg)
                        }
                    },
                    None => {
                        self.stop_keeping_queue();
                        self.start();
                        Ok(())
                    }
                };
                let _ = reply.send(res);
            }
            Cmd::LoadConversation { id, reply } => {
                let res = self.load_conversation(id);
                let _ = reply.send(res);
            }
            Cmd::NewConversation { reply } => {
                self.new_conversation();
                let _ = reply.send(Ok(()));
            }
            Cmd::ListConversations { career, reply } => {
                let res = self.list_conversations(career.as_deref());
                let _ = reply.send(res);
            }
            Cmd::DeleteConversation { id, reply } => {
                let res = self.delete_conversation(id);
                let _ = reply.send(res);
            }
            Cmd::SetConfig { config, reply } => {
                self.set_config(config);
                let _ = reply.send(Ok(()));
            }
            Cmd::SetSave { save, reply } => {
                self.set_save(save);
                let _ = reply.send(Ok(()));
            }
            Cmd::Snapshot { reply } => {
                let _ = reply.send(Ok(self.snapshot()));
            }
            #[cfg(test)]
            Cmd::AttachTestConnection { connection, reply } => {
                self.stop();
                self.generation += 1;
                self.connection = Some(connection);
                self.set_status(SessionStatus::Starting);
                let _ = reply.send(Ok(()));
            }
        }
    }

    fn set_config(&mut self, config: RuntimeConfig) {
        if config == self.config {
            return;
        }
        let restart = config.chat.agent != self.config.chat.agent
            || config.chat.pi_local != self.config.chat.pi_local
            || config.chat.choices.get(local::CHOICES)
                != self.config.chat.choices.get(local::CHOICES)
            || config.chat.custom_command != self.config.chat.custom_command
            || config.chat.proposals != self.config.chat.proposals
            || config.chat.claude_login != self.config.chat.claude_login
            || config.fog_of_war != self.config.fog_of_war
            || config.language != self.config.language
            || config.bridge_addr != self.config.bridge_addr
            || config.catalog != self.config.catalog;
        self.config = config;
        if restart {
            self.stop();
        }
    }

    fn set_save(&mut self, save: Option<SaveScope>) {
        let old_career = self.save.as_ref().map(|s| s.career.as_str());
        let new_career = save.as_ref().map(|s| s.career.as_str());
        let switched = old_career != new_career;
        self.save = save;
        if switched && (!self.thread.entries.is_empty() || self.session_id.is_some()) {
            self.new_conversation();
        }
    }

    fn new_conversation(&mut self) {
        self.stop();
        self.thread = Thread::new(SERVER_NAME);
        self.conversation_id = None;
        self.session_id = None;
        self.agent_of_conversation = None;
        self.sent_instructions = None;
        self.unresumed = false;
        self.set_notice(None);
        self.emit_thread_replaced();
    }

    fn load_conversation(&mut self, id: i64) -> Result<RuntimeSnapshot, String> {
        let catalog = Catalog::open(&self.config.catalog).map_err(|e| e.to_string())?;
        let Some(conversation) = catalog.conversation(id).map_err(|e| e.to_string())? else {
            return Err(format!("Conversation {id} not found."));
        };
        self.stop();
        let entries: Vec<Entry> = serde_json::from_str(&conversation.entries).unwrap_or_default();
        self.thread = Thread::restore(SERVER_NAME, Some(conversation.title), entries);
        self.conversation_id = Some(conversation.id);
        self.session_id = conversation.session_id;
        self.agent_of_conversation = Some(conversation.agent);
        self.sent_instructions = conversation.instructions;
        self.unresumed = false;
        self.set_notice(None);
        self.emit_thread_replaced();
        self.start();
        Ok(self.snapshot())
    }

    fn list_conversations(
        &self,
        career: Option<&str>,
    ) -> Result<Vec<ConversationSummaryDto>, String> {
        let target = career.or_else(|| self.save.as_ref().map(|s| s.career.as_str()));
        let Some(career) = target else {
            self.emit(RuntimeEvent::HistoryUpdated {
                conversations: Vec::new(),
            });
            return Ok(Vec::new());
        };
        let catalog = Catalog::open(&self.config.catalog).map_err(|e| e.to_string())?;
        let list: Vec<ConversationSummaryDto> = catalog
            .conversations(career)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(ConversationSummaryDto::from)
            .collect();
        self.emit(RuntimeEvent::HistoryUpdated {
            conversations: list.clone(),
        });
        Ok(list)
    }

    fn delete_conversation(&mut self, id: i64) -> Result<(), String> {
        let catalog = Catalog::open(&self.config.catalog).map_err(|e| e.to_string())?;
        catalog.delete_conversation(id).map_err(|e| e.to_string())?;
        if self.conversation_id == Some(id) {
            self.new_conversation();
        }
        Ok(())
    }

    fn send_prompt(&mut self, raw: &str, context: Context) -> Result<(), String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Prompt cannot be empty.".into());
        }
        if matches!(self.status, SessionStatus::Answering) {
            return Err("A turn is already running.".into());
        }
        let question = self.expand_command(trimmed);
        if self.unresumed {
            self.unresumed = false;
            self.thread = Thread::new(SERVER_NAME);
            self.conversation_id = None;
            self.session_id = self
                .connection
                .as_ref()
                .and_then(|c| c.session())
                .map(|s| s.0.to_string());
            self.agent_of_conversation = Some(self.config.chat.agent.clone());
            self.sent_instructions = (self.connection.is_some() && self.instructions.is_none())
                .then(|| self.config.rules().instructions());
            self.emit_thread_replaced();
        }
        let splice = self.thread.ask(&question);
        self.emit_splice(splice);
        self.set_notice(None);
        let waiting_resume = matches!(self.status, SessionStatus::Starting)
            && (self.session_id.is_some() || self.agent_of_conversation.is_some());
        match self.status {
            SessionStatus::Ready => self.dispatch_prompt(question, context),
            SessionStatus::Starting => self.queued.push((question, context)),
            SessionStatus::Off
            | SessionStatus::Failed { .. }
            | SessionStatus::NoLogin { .. }
            | SessionStatus::Answering => {
                self.queued.push((question, context));
                self.stop_keeping_queue();
                self.start();
            }
        }
        if !waiting_resume {
            self.persist();
        }
        Ok(())
    }

    fn expand_command(&self, text: &str) -> String {
        let Some(name) = text.strip_prefix('/') else {
            return text.to_owned();
        };
        let (name, rest) = name.split_once(char::is_whitespace).unwrap_or((name, ""));
        match commands::SCOUTR_COMMANDS.iter().find(|c| c.name == name) {
            Some(command) => {
                let prompt = match self.config.language {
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

    fn set_config_option(&mut self, option_id: &str, value: &str) -> Result<(), String> {
        let Some(conn) = &self.connection else {
            return Err("No active agent session.".into());
        };
        conn.set_config_option(option_id, value)
            .map_err(|e| e.to_string())?;
        set_current(&mut self.config_options, option_id, value);
        self.emit(RuntimeEvent::ConfigUpdated {
            choices: config_choices(&self.config_options),
        });
        self.emit(RuntimeEvent::ChoiceRemembered {
            agent: self.config.chat.agent.clone(),
            option: option_id.to_owned(),
            value: value.to_owned(),
        });
        Ok(())
    }

    fn answer_permission(
        &mut self,
        request: &acp::RequestId,
        option: Option<&str>,
    ) -> Result<(), String> {
        if let Some(conn) = &self.connection {
            conn.answer_permission(
                request,
                option.map(|o| acp::PermissionOptionId::new(o.to_owned())),
            )
            .map_err(|e| e.to_string())?;
        }
        if let Some(splice) = self.thread.answer(request, option) {
            self.emit_splice(splice);
        }
        Ok(())
    }

    fn start(&mut self) {
        let Some(preset) = self.config.preset() else {
            self.set_status(SessionStatus::Failed {
                message: match self.config.language {
                    Language::English => format!("Unknown agent {:?}.", self.config.chat.agent),
                    Language::Portuguese => {
                        format!("Agente desconhecido {:?}.", self.config.chat.agent)
                    }
                },
            });
            return;
        };
        if let Err(message) = self.config.check_launch(preset) {
            if preset.id == "claude" {
                self.set_status(SessionStatus::NoLogin {
                    hint: message,
                    methods: Vec::new(),
                });
            } else {
                self.set_status(SessionStatus::Failed { message });
            }
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        self.log.clear();

        if preset.needs_own_servers() {
            self.set_status(SessionStatus::Starting);
            let tx = self.tx.clone();
            thread::spawn(move || {
                let result = preset.list_own_servers();
                let _ = tx.send(Msg::OwnServersListed {
                    generation,
                    preset,
                    result,
                });
            });
            return;
        }
        self.connect(generation, preset, &[]);
    }

    fn finish_start_with_servers(
        &mut self,
        preset: &'static Preset,
        result: std::io::Result<Vec<OwnServer>>,
    ) {
        let own = match result {
            Ok(own) => own,
            Err(e) => {
                self.set_status(SessionStatus::Failed {
                    message: own_servers_error(preset, &e, self.config.language),
                });
                return;
            }
        };
        self.connect(self.generation, preset, &own);
    }

    fn connect(&mut self, generation: u64, preset: &'static Preset, own: &[OwnServer]) {
        let launch = match self.config.launch_with(preset, own) {
            Ok(launch) => launch,
            Err(message) => {
                self.set_status(SessionStatus::Failed { message });
                return;
            }
        };
        let cwd = match work_dir(&self.config.data_dir) {
            Ok(cwd) => cwd,
            Err(e) => {
                self.set_status(SessionStatus::Failed {
                    message: match self.config.language {
                        Language::English => format!("Couldn't make the Chat's folder: {e}"),
                        Language::Portuguese => {
                            format!("Não foi possível criar a pasta do Chat: {e}")
                        }
                    },
                });
                return;
            }
        };
        if let Err(e) = preset.prepare_work_dir_with_servers(&cwd, &self.config.exe, own) {
            self.set_status(SessionStatus::Failed {
                message: match self.config.language {
                    Language::English => format!("Couldn't prepare the Chat's folder: {e}"),
                    Language::Portuguese => {
                        format!("Não foi possível preparar a pasta do Chat: {e}")
                    }
                },
            });
            return;
        }
        let env = HostEnv {
            saves: std::env::var("FM_SCOUTR_SAVES").ok(),
            catalog: Some(self.config.catalog.clone()),
            bridge_addr: Some(self.config.bridge_addr.clone()).filter(|a| !a.is_empty()),
        };
        let server = scoutr_server(&self.config.exe, self.config.policy(), &env);
        let rules = self.config.rules().instructions();
        let mut setup = preset.session(cwd, server, Some(rules));
        let same_agent = self.agent_of_conversation.as_deref() == Some(preset.id);
        setup.resume = self
            .session_id
            .clone()
            .filter(|_| same_agent)
            .map(SessionId::new);

        let tx = self.tx.clone();
        match Connection::start(&launch, setup, move |event| {
            let _ = tx.send(Msg::Acp { generation, event });
        }) {
            Ok(connection) => {
                self.connection = Some(connection);
                self.set_status(SessionStatus::Starting);
            }
            Err(e) => {
                self.set_status(SessionStatus::Failed {
                    message: start_error(&launch.program, &e, preset, self.config.language),
                });
            }
        }
    }

    fn stop(&mut self) {
        self.queued.clear();
        self.stop_keeping_queue();
    }

    fn stop_keeping_queue(&mut self) {
        self.flush_chunk();
        self.generation += 1;
        if let Some(connection) = self.connection.take() {
            connection.close();
        }
        self.set_status(SessionStatus::Off);
        if !self.commands.is_empty() {
            self.commands.clear();
            self.emit(RuntimeEvent::CommandsUpdated {
                commands: Vec::new(),
            });
        }
        if !self.config_options.is_empty() {
            self.config_options.clear();
            self.emit(RuntimeEvent::ConfigUpdated {
                choices: Vec::new(),
            });
        }
        self.instructions = None;
    }

    fn dispatch_prompt(&mut self, question: String, context: Context) {
        let Some(conn) = &self.connection else {
            return;
        };
        let instructions = self.instructions.take();
        let blocks = prompt_blocks(instructions.as_deref(), &context, &question);
        match conn.prompt(blocks) {
            Ok(()) => {
                if let Some(instructions) = instructions {
                    self.sent_instructions = Some(instructions);
                }
                self.set_status(SessionStatus::Answering);
            }
            Err(e) => {
                if instructions.is_some() {
                    self.instructions = instructions;
                }
                let splice = self
                    .thread
                    .error(format!("Couldn't send the question: {e}"));
                self.emit_splice(splice);
            }
        }
    }

    fn handle_acp(&mut self, event: Event) {
        // Handle streaming chunks with 20ms frame coalescing; flush before any non-chunk event.
        if let Event::Update(ref update) = event {
            match update.as_ref() {
                SessionUpdate::AgentMessageChunk(chunk) => {
                    if let ContentBlock::Text(text) = &chunk.content {
                        self.handle_text_chunk(&text.text, false, update);
                    }
                    return;
                }
                SessionUpdate::AgentThoughtChunk(chunk) => {
                    if let ContentBlock::Text(text) = &chunk.content {
                        self.handle_text_chunk(&text.text, true, update);
                    }
                    return;
                }
                _ => {}
            }
        }

        self.flush_chunk();

        match event {
            Event::Ready {
                session,
                system_prompt,
                resumed,
                ..
            } => self.on_ready(*session, system_prompt, resumed),
            Event::AuthRequired { methods } => {
                let hint = self.config.preset().map_or("", |p| p.login_hint).to_owned();
                self.set_status(SessionStatus::NoLogin { hint, methods });
            }
            Event::Update(update) => {
                let prev_title = self.thread.title.clone();
                let prev_usage = self.thread.usage;
                match update.as_ref() {
                    SessionUpdate::AvailableCommandsUpdate(change) => {
                        self.commands =
                            commands::allowed_agent_commands(&change.available_commands);
                        self.emit(RuntimeEvent::CommandsUpdated {
                            commands: self.commands.clone(),
                        });
                    }
                    SessionUpdate::ConfigOptionUpdate(change) => {
                        self.config_options = change.config_options.clone();
                        self.emit(RuntimeEvent::ConfigUpdated {
                            choices: config_choices(&self.config_options),
                        });
                    }
                    _ => {}
                }
                if let Some(splice) = self.thread.apply(&update) {
                    self.emit_splice(splice);
                }
                if self.thread.title != prev_title
                    && let Some(title) = self.thread.title.clone()
                {
                    self.emit(RuntimeEvent::TitleUpdated { title });
                }
                if self.thread.usage != prev_usage
                    && let Some((used, size)) = self.thread.usage
                {
                    self.emit(RuntimeEvent::UsageUpdated { used, size });
                }
            }
            Event::Permission {
                request,
                params,
                tool,
            } => {
                let splice = self.thread.permission(request, &params, &tool);
                self.emit_splice(splice);
                if let Some(Entry::Permission(permission)) = self.thread.entries.last() {
                    self.emit(RuntimeEvent::PermissionRequested {
                        permission: permission.clone(),
                    });
                }
            }
            Event::Blocked { tool_call } => {
                let splice = self.thread.blocked(&tool_call);
                self.emit_splice(splice);
            }
            Event::TurnEnded(response) => {
                if let Some(splice) = self.thread.ended(response.as_deref()) {
                    self.emit_splice(splice);
                }
                let reason = match self.thread.entries.last() {
                    Some(Entry::Ended { reason }) => Some(*reason),
                    _ => None,
                };
                if matches!(self.status, SessionStatus::Answering) {
                    self.set_status(SessionStatus::Ready);
                }
                self.emit(RuntimeEvent::TurnEnded { reason });
                self.persist();
                self.next_queued();
            }
            Event::Error(message) => {
                if matches!(self.status, SessionStatus::Starting) {
                    self.set_status(SessionStatus::Failed { message });
                } else {
                    let splice = self.thread.error(message);
                    self.emit_splice(splice);
                }
            }
            Event::Log(line) => {
                self.log.push(line.clone());
                if self.log.len() > 20 {
                    self.log.remove(0);
                }
                self.emit(RuntimeEvent::Log { line });
            }
            Event::Exited(code) => {
                self.connection = None;
                if !matches!(
                    self.status,
                    SessionStatus::Off | SessionStatus::NoLogin { .. }
                ) {
                    let last = self.log.last().cloned().unwrap_or_default();
                    let message = match (self.config.language, code) {
                        (Language::English, Some(code)) => {
                            format!("The agent stopped (exit code {code}). {last}")
                        }
                        (Language::English, None) => format!("The agent stopped. {last}"),
                        (Language::Portuguese, Some(code)) => {
                            format!("O agente parou (código de saída {code}). {last}")
                        }
                        (Language::Portuguese, None) => format!("O agente parou. {last}"),
                    };
                    self.set_status(SessionStatus::Failed { message });
                }
                self.persist();
            }
        }
    }

    fn handle_text_chunk(&mut self, text: &str, thought: bool, update: &SessionUpdate) {
        let Some(splice) = self.thread.apply(update) else {
            return;
        };
        let entry_index = splice.start;
        let created = splice.removed == 0 && splice.inserted == 1;

        if let Some(pending) = self.pending_chunk.as_mut() {
            if !created && pending.entry_index == entry_index && pending.thought == thought {
                pending.delta.push_str(text);
                return;
            }
            self.flush_chunk();
        }

        self.pending_chunk = Some(PendingChunk {
            entry_index,
            thought,
            delta: text.to_owned(),
            created,
            deadline: Instant::now() + self.coalesce_window,
        });
    }

    fn on_ready(&mut self, session: acp::NewSessionResponse, system_prompt: bool, resumed: bool) {
        self.set_status(SessionStatus::Ready);
        self.config_options = session.config_options.unwrap_or_default();
        self.emit(RuntimeEvent::ConfigUpdated {
            choices: config_choices(&self.config_options),
        });
        let current_rules = self.config.rules().instructions();
        let wanted_resume = !self.thread.entries.is_empty()
            && (self.session_id.is_some() || self.agent_of_conversation.is_some());
        if wanted_resume && !resumed {
            if self.queued.is_empty() {
                self.unresumed = true;
                self.set_notice(Some(
                    "This agent couldn't resume this conversation. It stays readable here; your \
                     next question will start a new one."
                        .to_owned(),
                ));
                self.instructions = (!system_prompt).then_some(current_rules);
                self.apply_remembered_choices();
                return;
            }
            self.unresumed = false;
            self.set_notice(Some(
                "This agent couldn't resume the conversation, so a new one started.".to_owned(),
            ));
            let questions: Vec<String> = self.queued.iter().map(|(q, _)| q.clone()).collect();
            self.thread = Thread::new(SERVER_NAME);
            self.conversation_id = None;
            self.sent_instructions = None;
            for question in questions {
                let _ = self.thread.ask(&question);
            }
            self.emit_thread_replaced();
        } else {
            self.unresumed = false;
        }
        self.session_id = self
            .connection
            .as_ref()
            .and_then(|c| c.session())
            .map(|s| s.0.to_string())
            .or_else(|| Some(session.session_id.0.to_string()));
        self.agent_of_conversation = Some(self.config.chat.agent.clone());
        if system_prompt {
            self.instructions = None;
            self.sent_instructions = Some(current_rules);
        } else if !resumed || self.sent_instructions.as_deref() != Some(current_rules.as_str()) {
            self.instructions = Some(current_rules);
        } else {
            self.instructions = None;
        }
        self.apply_remembered_choices();
        self.persist();
        self.next_queued();
    }

    fn apply_remembered_choices(&mut self) {
        let Some(conn) = &self.connection else {
            return;
        };
        let Some(remembered) = self.config.chat.choices.get(&self.config.chat.agent) else {
            return;
        };
        let mut changed = false;
        for (option, value) in remembered {
            let Some(current) = self
                .config_options
                .iter()
                .find(|o| o.id.0.as_ref() == option)
            else {
                continue;
            };
            if current_value(current).as_deref() == Some(value.as_str()) || !offers(current, value)
            {
                continue;
            }
            if conn.set_config_option(option, value).is_ok() {
                set_current(&mut self.config_options, option, value);
                changed = true;
            }
        }
        if changed {
            self.emit(RuntimeEvent::ConfigUpdated {
                choices: config_choices(&self.config_options),
            });
        }
    }

    fn next_queued(&mut self) {
        if !matches!(self.status, SessionStatus::Ready) || self.queued.is_empty() {
            return;
        }
        let (question, context) = self.queued.remove(0);
        self.dispatch_prompt(question, context);
    }

    fn persist(&mut self) {
        let Some(save) = self.save.clone() else {
            return;
        };
        if self.unresumed || self.thread.entries.is_empty() {
            return;
        }
        let Ok(entries) = serde_json::to_string(&self.thread.kept_entries()) else {
            return;
        };
        let title = self
            .thread
            .title
            .clone()
            .or_else(|| {
                self.thread
                    .first_question()
                    .map(|q| shorten(q, TITLE_CHARS))
            })
            .unwrap_or_default();
        let agent = self
            .agent_of_conversation
            .clone()
            .unwrap_or_else(|| self.config.chat.agent.clone());
        let Ok(catalog) = Catalog::open(&self.config.catalog) else {
            return;
        };
        let updated = if let Some(id) = self.conversation_id {
            catalog
                .save_conversation(
                    id,
                    self.session_id.as_deref(),
                    &title,
                    &entries,
                    self.sent_instructions.as_deref(),
                )
                .unwrap_or(false)
        } else {
            false
        };
        if !updated
            && let Ok(id) =
                catalog.create_conversation(&save.career, save.source.as_deref(), &agent)
        {
            self.conversation_id = Some(id);
            let _ = catalog.save_conversation(
                id,
                self.session_id.as_deref(),
                &title,
                &entries,
                self.sent_instructions.as_deref(),
            );
        }
    }
}

/// Filter and project ACP config options into serializable UI selectors (model, effort, speed).
pub fn config_choices(options: &[SessionConfigOption]) -> Vec<ConfigChoice> {
    options
        .iter()
        .filter(|option| acp::user_may_set(option))
        .filter_map(|option| {
            let SessionConfigKind::Select(select) = &option.kind else {
                return None;
            };
            let category = match option.category {
                Some(SessionConfigOptionCategory::Model) => "model",
                Some(SessionConfigOptionCategory::ThoughtLevel) => "thought_level",
                Some(SessionConfigOptionCategory::Speed) => "speed",
                _ => return None,
            };
            let values = values(option)
                .into_iter()
                .map(|(value, name)| ConfigOptionValue { value, name })
                .collect();
            Some(ConfigChoice {
                id: option.id.0.to_string(),
                name: option.name.clone(),
                category: category.to_owned(),
                current_value: select.current_value.0.to_string(),
                options: values,
            })
        })
        .collect()
}

pub fn current_value(option: &SessionConfigOption) -> Option<String> {
    match &option.kind {
        SessionConfigKind::Select(select) => Some(select.current_value.0.to_string()),
        _ => None,
    }
}

pub fn values(option: &SessionConfigOption) -> Vec<(String, String)> {
    let SessionConfigKind::Select(select) = &option.kind else {
        return Vec::new();
    };
    match &select.options {
        SessionConfigSelectOptions::Ungrouped(options) => options
            .iter()
            .map(|o| (o.value.0.to_string(), o.name.clone()))
            .collect(),
        SessionConfigSelectOptions::Grouped(groups) => groups
            .iter()
            .flat_map(|g| &g.options)
            .map(|o| (o.value.0.to_string(), o.name.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

fn offers(option: &SessionConfigOption, value: &str) -> bool {
    values(option).iter().any(|(v, _)| v == value)
}

fn set_current(config: &mut [SessionConfigOption], id: &str, value: &str) {
    for option in config.iter_mut().filter(|o| o.id.0.as_ref() == id) {
        if let SessionConfigKind::Select(select) = &mut option.kind {
            select.current_value = acp::SessionConfigValueId::new(value.to_owned());
        }
    }
}

fn shorten(text: &str, chars: usize) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    if line.chars().count() <= chars {
        return line.to_owned();
    }
    let mut cut: String = line.chars().take(chars - 1).collect();
    cut.push('…');
    cut
}

fn own_servers_error(preset: &Preset, error: &std::io::Error, lang: Language) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        return start_error(&program_name(preset.program), error, preset, lang);
    }
    match (lang, preset.fence) {
        (Language::English, Fence::OpenCode) => format!(
            "Couldn't inspect OpenCode's MCP configuration, so the Chat didn't start: {error}. \
             Check that `opencode --standalone debug config` works in a terminal."
        ),
        (Language::Portuguese, Fence::OpenCode) => format!(
            "Não foi possível ler a configuração MCP do OpenCode, por isso o Chat não arrancou: \
             {error}. Verifica se `opencode --standalone debug config` funciona num terminal."
        ),
        (Language::English, _) => format!(
            "Couldn't list {}'s MCP servers, so the Chat didn't start: {error}. Check that \
             `{} {} cli mcp list --json` works in a terminal.",
            preset.label,
            preset.program,
            preset.args.join(" "),
        ),
        (Language::Portuguese, _) => format!(
            "Não foi possível listar os servidores MCP de {}, por isso o Chat não arrancou: \
             {error}. Verifica se `{} {} cli mcp list --json` funciona num terminal.",
            preset.label,
            preset.program,
            preset.args.join(" "),
        ),
    }
}

fn start_error(program: &str, error: &std::io::Error, preset: &Preset, lang: Language) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        match (lang, preset.id) {
            (Language::English, "opencode") => {
                "Couldn't find opencode. Install OpenCode and run `opencode auth login` once."
                    .to_owned()
            }
            (Language::Portuguese, "opencode") => {
                "Não foi encontrado opencode. Instala o OpenCode e corre `opencode auth login` uma vez."
                    .to_owned()
            }
            (Language::English, "claude" | "codex") => format!(
                "Couldn't find {program}. Install Node.js, which brings npx, and try again."
            ),
            (Language::Portuguese, "claude" | "codex") => format!(
                "Não foi encontrado {program}. Instala o Node.js, que inclui o npx, e tenta de novo."
            ),
            (Language::English, "gemini") => {
                "Couldn't find agy. Install Antigravity and run `agy` once.".to_owned()
            }
            (Language::Portuguese, "gemini") => {
                "Não foi encontrado agy. Instala o Antigravity e corre `agy` uma vez.".to_owned()
            }
            (Language::English, _) => format!("Couldn't find {program}."),
            (Language::Portuguese, _) => format!("Não foi encontrado {program}."),
        }
    } else {
        match lang {
            Language::English => format!("Couldn't start {program}: {error}"),
            Language::Portuguese => format!("Não foi possível iniciar {program}: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir(name: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "scoutr-chat-mgr-{name}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn test_config(dir: &Path) -> RuntimeConfig {
        RuntimeConfig {
            chat: ChatPreferences {
                agent: "custom".into(),
                custom_command: String::new(),
                ..ChatPreferences::default()
            },
            fog_of_war: true,
            language: Language::English,
            bridge_addr: String::new(),
            catalog: dir.join("catalog.sqlite"),
            data_dir: dir.to_path_buf(),
            exe: PathBuf::from("/bin/true"),
        }
    }

    #[test]
    fn rapid_chunks_are_coalesced_and_flushed_before_non_chunk_events() {
        let dir = temp_dir("coalesce");
        let events: Arc<Mutex<Vec<RuntimeEvent>>> = Arc::default();
        let seen = Arc::clone(&events);
        let runtime = ChatRuntime::with_coalesce_window(
            test_config(&dir),
            Arc::new(move |ev| seen.lock().unwrap().push(ev)),
            Duration::from_millis(35),
        );

        let chunk = |kind: &str, text: &str| {
            let upd: SessionUpdate = serde_json::from_value(json!({
                "sessionUpdate": kind,
                "content": {"type": "text", "text": text},
            }))
            .unwrap();
            Event::Update(Box::new(upd))
        };

        // Stream 10 rapid message chunks within the coalescing window.
        for i in 0..10 {
            runtime
                .feed_event(chunk("agent_message_chunk", &format!("w{i} ")))
                .unwrap();
        }
        // Wait past the coalescing window so the first coalesced splice flushes.
        thread::sleep(Duration::from_millis(65));

        // Stream 5 more chunks to the same entry, then immediately send TurnEnded without sleeping.
        for i in 10..15 {
            runtime
                .feed_event(chunk("agent_message_chunk", &format!("w{i} ")))
                .unwrap();
        }
        runtime.feed_event(Event::TurnEnded(None)).unwrap();

        let snap = runtime.snapshot().unwrap();
        assert_eq!(snap.entries.len(), 1);
        let Entry::Answer { text } = &snap.entries[0] else {
            panic!("expected Answer, got {:?}", snap.entries[0]);
        };
        assert_eq!(text, "w0 w1 w2 w3 w4 w5 w6 w7 w8 w9 w10 w11 w12 w13 w14 ");

        let captured = events.lock().unwrap().clone();
        // Expect: 1 ThreadSpliced (w0..w9), 1 ChunkDelta (w10..w14), 1 TurnEnded — NOT 15 events!
        let splices: Vec<_> = captured
            .iter()
            .filter(|e| matches!(e, RuntimeEvent::ThreadSpliced { .. }))
            .collect();
        let deltas: Vec<_> = captured
            .iter()
            .filter(|e| matches!(e, RuntimeEvent::ChunkDelta { .. }))
            .collect();
        assert_eq!(splices.len(), 1, "{captured:?}");
        assert_eq!(deltas.len(), 1, "{captured:?}");
        assert!(matches!(
            deltas[0],
            RuntimeEvent::ChunkDelta { entry_index: 0, thought: false, delta }
            if delta == "w10 w11 w12 w13 w14 "
        ));
        assert!(matches!(
            captured.last(),
            Some(RuntimeEvent::TurnEnded { reason: None })
        ));

        runtime.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conversation_persistence_list_load_and_delete_round_trip() {
        let dir = temp_dir("store");
        let events: Arc<Mutex<Vec<RuntimeEvent>>> = Arc::default();
        let seen = Arc::clone(&events);
        let runtime = ChatRuntime::new(
            test_config(&dir),
            Arc::new(move |ev| seen.lock().unwrap().push(ev)),
        );

        runtime
            .set_save(Some(SaveScope {
                career: "Sporting CP".into(),
                source: Some("/saves/sporting.fm".into()),
            }))
            .unwrap();

        // Seed a conversation in the catalog and verify list + load + delete.
        let catalog = Catalog::open(dir.join("catalog.sqlite")).unwrap();
        let id = catalog
            .create_conversation("Sporting CP", Some("/saves/sporting.fm"), "opencode")
            .unwrap();
        let stored_entries = vec![
            Entry::Question {
                text: "Who should I sign?".into(),
            },
            Entry::Answer {
                text: "A left-footed centre-back.".into(),
            },
        ];
        catalog
            .save_conversation(
                id,
                Some("ses_abc"),
                "Transfer targets",
                &serde_json::to_string(&stored_entries).unwrap(),
                None,
            )
            .unwrap();

        let listed = runtime.list_conversations(None).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, id);
        assert_eq!(listed[0].title, "Transfer targets");
        assert_eq!(listed[0].agent, "opencode");

        let loaded = runtime.load_conversation(id).unwrap();
        assert_eq!(loaded.conversation_id, Some(id));
        assert_eq!(loaded.title.as_deref(), Some("Transfer targets"));
        assert_eq!(loaded.entries, stored_entries);

        runtime.delete_conversation(id).unwrap();
        assert!(runtime.list_conversations(None).unwrap().is_empty());
        assert!(runtime.snapshot().unwrap().entries.is_empty());

        runtime.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn available_agents_status_detects_executables_on_path() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("path");
        for bin in ["opencode", "npx"] {
            let p = dir.join(bin);
            std::fs::write(&p, b"#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Non-executable file named `agy` must NOT be reported available.
        let non_exec = dir.join("agy");
        std::fs::write(&non_exec, b"not executable").unwrap();
        std::fs::set_permissions(&non_exec, std::fs::Permissions::from_mode(0o644)).unwrap();

        let status = available_agents_status_in(Some(dir.as_os_str()));
        let by_id = |id: &str| status.iter().find(|s| s.id == id).unwrap();
        assert!(by_id("opencode").available);
        assert!(by_id("claude").available);
        assert!(by_id("codex").available);
        assert!(!by_id("gemini").available);
        assert!(!by_id("pi").available);
        assert_eq!(status[0].id, "opencode");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn runtime_handles_live_fake_agent_turn_and_config_options() {
        let dir = temp_dir("live");
        let events: Arc<Mutex<Vec<RuntimeEvent>>> = Arc::default();
        let seen = Arc::clone(&events);
        let runtime = ChatRuntime::with_coalesce_window(
            test_config(&dir),
            Arc::new(move |ev| seen.lock().unwrap().push(ev)),
            Duration::from_millis(10),
        );

        // Wire an in-process ACP connection backed by a scripted thread.
        let (c2a_tx, c2a_rx) = mpsc::channel::<Vec<u8>>();
        let (a2c_tx, a2c_rx) = mpsc::channel::<Vec<u8>>();

        struct ChanWriter(Sender<Vec<u8>>);
        impl std::io::Write for ChanWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0
                    .send(buf.to_vec())
                    .map_err(|_| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "closed"))?;
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        struct ChanReader {
            rx: mpsc::Receiver<Vec<u8>>,
            buf: Vec<u8>,
            pos: usize,
        }
        impl std::io::Read for ChanReader {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                if self.pos >= self.buf.len() {
                    match self.rx.recv() {
                        Ok(chunk) => {
                            self.buf = chunk;
                            self.pos = 0;
                        }
                        Err(_) => return Ok(0),
                    }
                }
                let n = out.len().min(self.buf.len() - self.pos);
                out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
                self.pos += n;
                Ok(n)
            }
        }

        let agent_thread = thread::spawn(move || {
            use std::io::{BufRead, BufReader, Write};
            let mut reader = BufReader::new(ChanReader {
                rx: c2a_rx,
                buf: Vec::new(),
                pos: 0,
            });
            let mut writer = ChanWriter(a2c_tx);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let req: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
                line.clear();
                let id = req.get("id").cloned();
                match req["method"].as_str().unwrap_or("") {
                    "initialize" => {
                        writeln!(
                            writer,
                            "{}",
                            json!({"jsonrpc":"2.0","id":id,"result":{"protocolVersion":1,"agentCapabilities":{}}})
                        )
                        .unwrap();
                    }
                    "session/new" => {
                        writeln!(
                            writer,
                            "{}",
                            json!({
                                "jsonrpc":"2.0","id":id,
                                "result":{
                                    "sessionId":"ses_live",
                                    "configOptions":[
                                        {"id":"model","name":"Model","category":"model","type":"select","currentValue":"m1","options":[{"value":"m1","name":"M1"},{"value":"m2","name":"M2"}]},
                                        {"id":"mode","name":"Mode","category":"mode","type":"select","currentValue":"build","options":[{"value":"build","name":"Build"}]}
                                    ]
                                }
                            })
                        )
                        .unwrap();
                    }
                    "session/set_config_option" => {
                        writeln!(
                            writer,
                            "{}",
                            json!({
                                "jsonrpc":"2.0","id":id,
                                "result":{
                                    "configOptions":[
                                        {"id":"model","name":"Model","category":"model","type":"select","currentValue":"m2","options":[{"value":"m1","name":"M1"},{"value":"m2","name":"M2"}]}
                                    ]
                                }
                            })
                        )
                        .unwrap();
                    }
                    "session/prompt" => {
                        writeln!(
                            writer,
                            "{}",
                            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ses_live","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Squad looks balanced."}}}})
                        )
                        .unwrap();
                        writeln!(
                            writer,
                            "{}",
                            json!({"jsonrpc":"2.0","id":id,"result":{"stopReason":"end_turn"}})
                        )
                        .unwrap();
                    }
                    _ => {}
                }
            }
        });

        let handle = runtime.handle();
        let tx = handle.tx.clone();
        let conn = Connection::over(
            ChanWriter(c2a_tx),
            ChanReader {
                rx: a2c_rx,
                buf: Vec::new(),
                pos: 0,
            },
            acp::SessionSetup {
                cwd: dir.clone(),
                allowed_server: SERVER_NAME.into(),
                ..acp::SessionSetup::default()
            },
            move |event| {
                let _ = tx.send(Msg::TestFeed(event));
            },
        )
        .unwrap();
        runtime.attach_connection(conn).unwrap();

        // Wait until session reaches Ready.
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if runtime.snapshot().unwrap().status == SessionStatus::Ready {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let snap = runtime.snapshot().unwrap();
        assert_eq!(snap.status, SessionStatus::Ready);
        // Only `model` is exposed; `mode` is filtered out.
        assert_eq!(snap.choices.len(), 1);
        assert_eq!(snap.choices[0].id, "model");

        // Changing `mode` is refused; changing `model` succeeds.
        assert!(
            runtime
                .set_config_option("mode".into(), "jail".into())
                .is_err()
        );
        runtime
            .set_config_option("model".into(), "m2".into())
            .unwrap();

        // Send a prompt and wait for TurnEnded.
        runtime
            .send_prompt("How is my squad?".into(), Context::default())
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            let snap = runtime.snapshot().unwrap();
            if snap.status == SessionStatus::Ready && snap.entries.len() >= 2 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let snap = runtime.snapshot().unwrap();
        assert_eq!(snap.status, SessionStatus::Ready);
        assert!(matches!(
            snap.entries.last(),
            Some(Entry::Answer { text }) if text == "Squad looks balanced."
        ));

        runtime.shutdown();
        let _ = agent_thread.join();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
