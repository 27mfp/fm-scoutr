//! The client side of the Agent Client Protocol (ACP) over a child's stdio.
//!
//! ACP is JSON-RPC 2.0, one compact object per line, in both directions: the window asks the
//! chat agent to start a session and run prompts, and the agent asks the window for permission
//! and streams `session/update` notifications back. The message types come from
//! `agent-client-protocol-schema`, which is serde types only; the transport, the request
//! bookkeeping and the threads are ours, so nothing here needs an async runtime.
//!
//! The client advertises no file system, terminal or terminal-auth capability, so the agent must
//! not call those, and any request it does make outside what this client serves gets a JSON-RPC
//! error rather than silence, which would leave it waiting.
//!
//! Nothing here knows about GPUI. Events go to a sink closure, which the window turns into
//! worker messages.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

pub use agent_client_protocol_schema::ProtocolVersion;
pub use agent_client_protocol_schema::v1::*;
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Value, json};

use super::guard::{self, Seen};

/// The ACP version this client speaks.
pub const PROTOCOL: ProtocolVersion = ProtocolVersion::V1;

/// Names a file that receives every ACP line in both directions, for diagnosing an agent.
pub const TRACE_ENV: &str = "FM_SCOUTR_ACP_TRACE";

/// A program that speaks ACP on its stdio, and how to start it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    /// Added to the environment the agent inherits.
    pub env: Vec<(String, String)>,
    /// Taken out of the environment the agent inherits.
    pub unset: Vec<String>,
}

/// What `session/new` asks for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionSetup {
    /// The agent's working directory. Chat agents are coding agents; see `super::work_dir`.
    pub cwd: PathBuf,
    pub servers: Vec<McpServerStdio>,
    /// Appended to the agent's own instructions when it advertises
    /// `sessionCapabilities.systemPrompt`. Agents that do not get it with the first prompt
    /// instead, so the caller must not rely on it arriving here.
    pub instructions: Option<String>,
    /// The `_meta` of `session/new`, for options an adapter reads there.
    pub meta: Option<Meta>,
    /// The session mode to switch to before the first prompt, through `session/set_mode` or the
    /// `mode` config option, whichever the agent offers it under.
    pub mode: Option<String>,
    /// The one MCP server whose tools the agent may call. Every permission request for another
    /// tool is refused without asking; see [`super::guard`].
    pub allowed_server: String,
    /// When to stop a call that is not Scoutr's and runs without having asked.
    pub stop_unasked: StopUnasked,
    /// An earlier session of this agent to resume through `session/load`. When the agent cannot
    /// load sessions, or the load fails, a new session starts instead and [`Event::Ready`] says
    /// so.
    pub resume: Option<SessionId>,
}

/// Whether the agent may change a config option from the window: the model, the reasoning
/// effort and the speed. Every other option, `mode` and Codex's `collaboration_mode` first,
/// could undo the fence the session started with.
pub fn user_may_set(option: &SessionConfigOption) -> bool {
    matches!(
        option.category,
        Some(
            SessionConfigOptionCategory::Model
                | SessionConfigOptionCategory::ThoughtLevel
                | SessionConfigOptionCategory::Speed
        )
    ) && option.id.0.as_ref() != "mode"
}

/// When the client stops a call that is not Scoutr's and runs without a permission request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopUnasked {
    /// As soon as it is reported `in_progress`.
    #[default]
    OnStart,
    /// Only once it is reported `completed`. For an agent that reports a call `in_progress`
    /// before its own fence decides on it (Antigravity runs its hooks after that), so the client
    /// does not cancel a turn the fence would have kept going.
    OnFinish,
    /// Never. The smoke uses it to see whether an agent's own fence holds alone.
    #[cfg_attr(not(test), allow(dead_code))]
    Never,
}

/// What the agent said or did, in the order it arrived.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The session exists; prompts can be sent. `system_prompt` says whether
    /// [`SessionSetup::instructions`] went with `session/new`.
    Ready {
        agent: Box<InitializeResponse>,
        session: Box<NewSessionResponse>,
        system_prompt: bool,
        /// The session is [`SessionSetup::resume`], loaded again; `false` when it is new.
        resumed: bool,
    },
    /// The agent wants a login first. The methods are the ones it advertised that the agent runs
    /// itself; terminal logins are left to the preset's login hint.
    AuthRequired { methods: Vec<AuthMethodAgent> },
    /// One `session/update` for this session.
    Update(Box<SessionUpdate>),
    /// The agent waits for [`Connection::answer_permission`] with this `request`. Only requests
    /// for the allowed server's tools get here; `tool` is the bare tool name.
    Permission {
        request: RequestId,
        params: Box<RequestPermissionRequest>,
        tool: String,
    },
    /// The client refused a call to a tool outside the allowed server without asking the user.
    Blocked { tool_call: Box<ToolCallUpdate> },
    /// The prompt turn is over. `None` when the request itself failed; an [`Event::Error`]
    /// precedes it.
    TurnEnded(Option<Box<PromptResponse>>),
    /// A request failed, or the agent sent something this client could not read.
    Error(String),
    /// Diagnostics: a line the agent wrote to stderr, or a message this client skipped (an update
    /// variant newer than the schema, for example).
    Log(String),
    /// The process ended; no more events follow.
    Exited(Option<i32>),
}

/// What a request in flight was for, so its response can be routed.
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    Initialize,
    NewSession {
        system_prompt: bool,
    },
    /// The mode switch after `session/new`; [`Event::Ready`] waits for it.
    SetMode {
        session: Box<NewSessionResponse>,
        system_prompt: bool,
    },
    Prompt,
    Authenticate,
    /// `session/load` of [`SessionSetup::resume`]; its replayed history is not shown again.
    LoadSession {
        system_prompt: bool,
    },
    /// A model, effort or speed change the user made.
    SetConfig,
    /// Putting the fenced mode back after the agent left it.
    Reimpose,
}

/// One line from the agent, before its `params` or `result` is given a type.
#[derive(Deserialize)]
struct Incoming {
    #[serde(default)]
    id: Option<RequestId>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    params: Value,
    #[serde(default)]
    result: Value,
    #[serde(default)]
    error: Option<Error>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

type Writer = Box<dyn Write + Send>;

struct Shared {
    /// The agent's stdin; `None` once it has exited or been closed.
    stdin: Mutex<Option<Writer>>,
    next_id: AtomicI64,
    pending: Mutex<HashMap<i64, Pending>>,
    permissions: Mutex<HashSet<RequestId>>,
    setup: SessionSetup,
    agent: Mutex<Option<InitializeResponse>>,
    session: Mutex<Option<SessionId>>,
    /// Every tool call of this session so far, for judging permission requests that name only
    /// the call's id.
    calls: Mutex<HashMap<ToolCallId, Seen>>,
    /// Calls already shown as blocked, so each is reported once.
    blocked: Mutex<HashSet<ToolCallId>>,
    /// Calls that already triggered a turn cancel, so each cancels once.
    cancelled: Mutex<HashSet<ToolCallId>>,
    /// The agent's config options as last reported, for refusing changes the user may not make.
    config: Mutex<Vec<SessionConfigOption>>,
    /// While `session/load` replays the old conversation, which the window already has.
    loading: AtomicBool,
    /// The session was loaded again rather than started.
    resumed: AtomicBool,
    /// [`Event::Ready`] went out; from then on a mode change is the agent's, not the setup's.
    ready: AtomicBool,
    /// How often the fenced mode was put back this turn.
    drift: Mutex<u8>,
    sink: Box<dyn Fn(Event) + Send + Sync>,
    /// Every line in both directions, when [`TRACE_ENV`] names a file.
    trace: Option<Mutex<std::fs::File>>,
}

impl Shared {
    fn new(
        setup: SessionSetup,
        stdin: Option<Writer>,
        sink: Box<dyn Fn(Event) + Send + Sync>,
    ) -> Self {
        Self {
            stdin: Mutex::new(stdin),
            next_id: AtomicI64::new(0),
            pending: Mutex::default(),
            permissions: Mutex::default(),
            setup,
            agent: Mutex::default(),
            session: Mutex::default(),
            calls: Mutex::default(),
            blocked: Mutex::default(),
            cancelled: Mutex::default(),
            config: Mutex::default(),
            loading: AtomicBool::new(false),
            resumed: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            drift: Mutex::new(0),
            sink,
            trace: None,
        }
    }

    fn write(&self, message: &Value) -> io::Result<()> {
        let mut stdin = lock(&self.stdin);
        let stdin = stdin
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "the agent has exited"))?;
        let mut line = message.to_string();
        self.trace('>', &line);
        line.push('\n');
        stdin.write_all(line.as_bytes())?;
        stdin.flush()
    }

    fn request(&self, kind: Pending, method: &str, params: impl Serialize) -> io::Result<()> {
        let params = serde_json::to_value(params)?;
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        lock(&self.pending).insert(id, kind);
        let sent =
            self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        if sent.is_err() {
            lock(&self.pending).remove(&id);
        }
        sent
    }

    fn notify(&self, method: &str, params: impl Serialize) -> io::Result<()> {
        let params = serde_json::to_value(params)?;
        self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    fn reply(&self, id: &RequestId, result: impl Serialize) -> io::Result<()> {
        let result = serde_json::to_value(result)?;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn reply_error(&self, id: &RequestId, error: Error) -> io::Result<()> {
        self.write(&json!({"jsonrpc": "2.0", "id": id, "error": error}))
    }

    /// Record one wire line: `>` to the agent, `<` from it.
    fn trace(&self, direction: char, line: &str) {
        if let Some(file) = &self.trace {
            let _ = writeln!(lock(file), "{direction} {line}");
        }
    }

    fn emit(&self, event: Event) {
        (self.sink)(event);
    }

    /// Load [`SessionSetup::resume`] when the agent can, else start a new session.
    fn open_session(&self) -> io::Result<()> {
        let can_load = lock(&self.agent)
            .as_ref()
            .is_some_and(|agent| agent.agent_capabilities.load_session);
        match &self.setup.resume {
            Some(id) if can_load => self.load_session(id.clone()),
            Some(_) => {
                self.emit(Event::Log(
                    "the agent cannot load sessions; starting a new one".into(),
                ));
                self.new_session()
            }
            None => self.new_session(),
        }
    }

    fn takes_instructions(&self) -> bool {
        lock(&self.agent).as_ref().is_some_and(|agent| {
            agent
                .agent_capabilities
                .session_capabilities
                .system_prompt
                .is_some()
        })
    }

    /// `session/load` sends what `session/new` sends: the servers, the `_meta` options and the
    /// instructions, so a resumed session is fenced like a new one. The session id is set now,
    /// because the agent replays the history before it answers.
    fn load_session(&self, id: SessionId) -> io::Result<()> {
        let mut request = LoadSessionRequest::new(id.clone(), &self.setup.cwd).mcp_servers(
            self.setup
                .servers
                .iter()
                .cloned()
                .map(McpServer::Stdio)
                .collect(),
        );
        if let Some(meta) = &self.setup.meta {
            request = request.meta(meta.clone());
        }
        let instructions = self
            .setup
            .instructions
            .as_ref()
            .filter(|_| self.takes_instructions());
        if let Some(text) = instructions {
            request = request.system_prompt(SystemPrompt::new(vec![text.clone().into()]));
        }
        *lock(&self.session) = Some(id);
        self.loading.store(true, Ordering::SeqCst);
        let sent = self.request(
            Pending::LoadSession {
                system_prompt: instructions.is_some(),
            },
            "session/load",
            request,
        );
        if sent.is_err() {
            self.loading.store(false, Ordering::SeqCst);
        }
        sent
    }

    fn new_session(&self) -> io::Result<()> {
        *lock(&self.session) = None;
        self.resumed.store(false, Ordering::SeqCst);
        let takes_instructions = lock(&self.agent).as_ref().is_some_and(|agent| {
            agent
                .agent_capabilities
                .session_capabilities
                .system_prompt
                .is_some()
        });
        let mut request = NewSessionRequest::new(&self.setup.cwd).mcp_servers(
            self.setup
                .servers
                .iter()
                .cloned()
                .map(McpServer::Stdio)
                .collect(),
        );
        if let Some(meta) = &self.setup.meta {
            request = request.meta(meta.clone());
        }
        let instructions = self
            .setup
            .instructions
            .as_ref()
            .filter(|_| takes_instructions);
        if let Some(text) = instructions {
            request = request.system_prompt(SystemPrompt::new(vec![text.clone().into()]));
        }
        self.request(
            Pending::NewSession {
                system_prompt: instructions.is_some(),
            },
            "session/new",
            request,
        )
    }

    /// The first request of every connection.
    fn initialize(&self) -> io::Result<()> {
        self.request(
            Pending::Initialize,
            "initialize",
            InitializeRequest::new(PROTOCOL)
                .client_capabilities(
                    ClientCapabilities::new()
                        .fs(FileSystemCapabilities::new()
                            .read_text_file(false)
                            .write_text_file(false))
                        .terminal(false),
                )
                .client_info(
                    Implementation::new("fm-scoutr", env!("CARGO_PKG_VERSION")).title("Scoutr"),
                ),
        )
    }

    /// Route one line from the agent's stdout.
    fn handle_line(&self, line: &str) {
        self.trace('<', line);
        let message: Incoming = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(error) => {
                self.emit(Event::Error(format!(
                    "unreadable message from the agent: {error}"
                )));
                return;
            }
        };
        match (message.method.as_deref(), message.id) {
            (Some(method), Some(id)) => self.handle_request(method, id, message.params),
            (Some(method), None) => self.handle_notification(method, message.params),
            (None, Some(id)) => self.handle_response(&id, message.result, message.error),
            (None, None) => self.emit(Event::Error("a message with no method and no id".into())),
        }
    }

    fn handle_request(&self, method: &str, id: RequestId, params: Value) {
        let answered = match method {
            "session/request_permission" => {
                match serde_json::from_value::<RequestPermissionRequest>(params) {
                    Ok(params) => self.ask_permission(id, params),
                    Err(error) => {
                        self.reply_error(&id, Error::invalid_params().data(error.to_string()))
                    }
                }
            }
            _ => self.reply_error(
                &id,
                Error::method_not_found().data(format!("{method} is not supported by Scoutr")),
            ),
        };
        if let Err(error) = answered {
            self.emit(Event::Error(format!("could not answer {method}: {error}")));
        }
    }

    /// Pass a permission request for the allowed server's tools to the user; refuse any other.
    fn ask_permission(&self, id: RequestId, params: RequestPermissionRequest) -> io::Result<()> {
        let seen = {
            let mut calls = lock(&self.calls);
            let entry = calls
                .entry(params.tool_call.tool_call_id.clone())
                .or_default();
            entry.merge(&params.tool_call);
            entry.clone()
        };
        if let Some(tool) = seen.registered_tool_on(&self.setup.allowed_server) {
            lock(&self.permissions).insert(id.clone());
            self.emit(Event::Permission {
                request: id,
                params: Box::new(params),
                tool,
            });
            return Ok(());
        }
        let outcome = match guard::refusal(&params.options) {
            Some(option) => {
                RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(option))
            }
            None => RequestPermissionOutcome::Cancelled,
        };
        let answered = self.reply(&id, RequestPermissionResponse::new(outcome));
        if lock(&self.blocked).insert(params.tool_call.tool_call_id.clone()) {
            self.emit(Event::Blocked {
                tool_call: Box::new(params.tool_call),
            });
        }
        answered
    }

    /// Stop a call that is not Scoutr's and runs without having asked. Some agents run what they
    /// judge harmless without a permission request (Codex in `read-only` runs `ls /`), so the
    /// refusal never sees it. The turn is cancelled and the call shown as blocked; what it already
    /// read cannot be taken back, which is why the presets remove those tools where they can.
    /// [`SessionSetup::stop_unasked`] says whether to stop it when it starts or once it finishes.
    fn stop_running_call(&self, id: ToolCallId, status: ToolCallStatus) -> io::Result<()> {
        let seen = lock(&self.calls).get(&id).cloned().unwrap_or_default();
        let wait = match self.setup.stop_unasked {
            StopUnasked::OnStart => false,
            StopUnasked::OnFinish => status != ToolCallStatus::Completed,
            StopUnasked::Never => true,
        };
        if wait
            || seen
                .registered_tool_on(&self.setup.allowed_server)
                .is_some()
            || !lock(&self.cancelled).insert(id.clone())
        {
            return Ok(());
        }
        if lock(&self.blocked).insert(id.clone()) {
            let fields = ToolCallUpdateFields::new()
                .title(seen.title)
                .kind(seen.kind)
                .status(status);
            self.emit(Event::Blocked {
                tool_call: Box::new(ToolCallUpdate::new(id, fields)),
            });
        }
        self.cancel_turn()
    }

    /// Cancel the turn and every permission request still waiting for the user.
    fn cancel_turn(&self) -> io::Result<()> {
        let Some(session) = lock(&self.session).clone() else {
            return Ok(());
        };
        self.notify("session/cancel", CancelNotification::new(session))?;
        let waiting: Vec<RequestId> = lock(&self.permissions).drain().collect();
        for id in waiting {
            self.reply(
                &id,
                RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled),
            )?;
        }
        Ok(())
    }

    /// Remember what each tool call is, before the update goes out.
    fn track(&self, update: &SessionUpdate) {
        match update {
            SessionUpdate::ToolCall(call) => {
                lock(&self.calls).insert(call.tool_call_id.clone(), Seen::from_call(call));
            }
            SessionUpdate::ToolCallUpdate(change) => {
                lock(&self.calls)
                    .entry(change.tool_call_id.clone())
                    .or_default()
                    .merge(change);
            }
            _ => {}
        }
    }

    fn handle_notification(&self, method: &str, params: Value) {
        if method != "session/update" {
            return;
        }
        // An update variant newer than the schema this client was built with must not break the
        // chat: it is skipped and logged, never shown as an error.
        match serde_json::from_value::<SessionNotification>(params) {
            Ok(notification) => {
                let current = lock(&self.session).clone();
                if current.is_none_or(|session| session == notification.session_id) {
                    self.track(&notification.update);
                    // The history `session/load` replays ran in an earlier turn: the window
                    // already shows it, and nothing in it can be stopped now.
                    if self.loading.load(Ordering::SeqCst) {
                        return;
                    }
                    self.note_update(&notification.update);
                    let running = running_call(&notification.update);
                    let held = self.hold_mode(&notification.update);
                    self.emit(Event::Update(Box::new(notification.update)));
                    if let Some((id, status)) = running
                        && let Err(error) = self.stop_running_call(id, status)
                    {
                        self.emit(Event::Error(format!("could not stop a tool call: {error}")));
                    }
                    if let Err(error) = held {
                        self.fence_lost(&format!("could not put the mode back: {error}"));
                    }
                }
            }
            Err(error) => self.emit(Event::Log(format!("skipped a session/update: {error}"))),
        }
    }

    fn handle_response(&self, id: &RequestId, result: Value, error: Option<Error>) {
        let RequestId::Number(number) = id else {
            return;
        };
        let Some(kind) = lock(&self.pending).remove(number) else {
            return;
        };
        if let (
            Some(error),
            Pending::SetMode {
                session,
                system_prompt,
            },
        ) = (&error, &kind)
        {
            self.emit(Event::Log(format!(
                "could not switch to mode {:?}: {}",
                self.setup.mode,
                describe(error)
            )));
            self.ready((**session).clone(), *system_prompt);
            return;
        }
        if let (Some(error), Pending::LoadSession { .. }) = (&error, &kind) {
            self.loading.store(false, Ordering::SeqCst);
            if error.code == ErrorCode::AuthRequired {
                self.emit(Event::AuthRequired {
                    methods: self.agent_auth_methods(),
                });
                return;
            }
            self.emit(Event::Log(format!(
                "could not resume the session: {}; starting a new one",
                describe(error)
            )));
            if let Err(error) = self.new_session() {
                self.emit(Event::Error(error.to_string()));
            }
            return;
        }
        if let (Some(error), Pending::Reimpose) = (&error, &kind) {
            self.fence_lost(&format!(
                "could not put the agent back in mode {:?}: {}",
                self.setup.mode,
                describe(error)
            ));
            return;
        }
        if let Some(error) = error {
            let auth = error.code == ErrorCode::AuthRequired;
            if auth && matches!(kind, Pending::NewSession { .. } | Pending::Prompt) {
                self.emit(Event::AuthRequired {
                    methods: self.agent_auth_methods(),
                });
            } else {
                self.emit(Event::Error(describe(&error)));
            }
            if matches!(kind, Pending::Prompt) {
                self.emit(Event::TurnEnded(None));
            }
            return;
        }
        let next = match kind {
            Pending::Initialize => match serde_json::from_value::<InitializeResponse>(result) {
                Ok(agent) => {
                    *lock(&self.agent) = Some(agent);
                    self.open_session()
                }
                Err(error) => {
                    self.emit(Event::Error(format!(
                        "unreadable initialize result: {error}"
                    )));
                    Ok(())
                }
            },
            Pending::Authenticate => self.open_session(),
            Pending::NewSession { system_prompt } => {
                match serde_json::from_value::<NewSessionResponse>(result) {
                    Ok(session) => {
                        *lock(&self.session) = Some(session.session_id.clone());
                        self.set_mode_then_ready(session, system_prompt)
                    }
                    Err(error) => {
                        self.emit(Event::Error(format!(
                            "unreadable session/new result: {error}"
                        )));
                        Ok(())
                    }
                }
            }
            Pending::SetMode {
                session,
                system_prompt,
            } => {
                self.ready(*session, system_prompt);
                Ok(())
            }
            Pending::LoadSession { system_prompt } => {
                self.loading.store(false, Ordering::SeqCst);
                match serde_json::from_value::<LoadSessionResponse>(result) {
                    Ok(loaded) => {
                        self.resumed.store(true, Ordering::SeqCst);
                        let id = lock(&self.session)
                            .clone()
                            .unwrap_or_else(|| SessionId::new(""));
                        let mut session = NewSessionResponse::new(id);
                        session.modes = loaded.modes;
                        session.config_options = loaded.config_options;
                        self.set_mode_then_ready(session, system_prompt)
                    }
                    Err(error) => {
                        self.emit(Event::Error(format!(
                            "unreadable session/load result: {error}"
                        )));
                        Ok(())
                    }
                }
            }
            Pending::SetConfig => {
                match serde_json::from_value::<SetSessionConfigOptionResponse>(result) {
                    Ok(response) => {
                        let update = SessionUpdate::ConfigOptionUpdate(ConfigOptionUpdate::new(
                            response.config_options,
                        ));
                        self.note_update(&update);
                        self.emit(Event::Update(Box::new(update)));
                    }
                    Err(error) => self.emit(Event::Log(format!(
                        "unreadable session/set_config_option result: {error}"
                    ))),
                }
                Ok(())
            }
            Pending::Reimpose => {
                self.emit(Event::Log(format!(
                    "put the agent back in mode {:?}",
                    self.setup.mode
                )));
                Ok(())
            }
            Pending::Prompt => {
                match serde_json::from_value::<PromptResponse>(result) {
                    Ok(response) => self.emit(Event::TurnEnded(Some(Box::new(response)))),
                    Err(error) => {
                        self.emit(Event::Error(format!("unreadable prompt result: {error}")));
                        self.emit(Event::TurnEnded(None));
                    }
                }
                Ok(())
            }
        };
        if let Err(error) = next {
            self.emit(Event::Error(error.to_string()));
        }
    }

    fn ready(&self, session: NewSessionResponse, system_prompt: bool) {
        let agent = lock(&self.agent)
            .clone()
            .unwrap_or_else(|| InitializeResponse::new(PROTOCOL));
        if let Some(options) = &session.config_options {
            lock(&self.config).clone_from(options);
        }
        self.ready.store(true, Ordering::SeqCst);
        self.emit(Event::Ready {
            agent: Box::new(agent),
            session: Box::new(session),
            system_prompt,
            resumed: self.resumed.load(Ordering::SeqCst),
        });
    }

    /// Keep the config options current.
    fn note_update(&self, update: &SessionUpdate) {
        if let SessionUpdate::ConfigOptionUpdate(change) = update {
            lock(&self.config).clone_from(&change.config_options);
        }
    }

    /// The mode the agent says it is in, when an update says so.
    fn reported_mode(update: &SessionUpdate) -> Option<String> {
        match update {
            SessionUpdate::CurrentModeUpdate(change) => Some(change.current_mode_id.0.to_string()),
            SessionUpdate::ConfigOptionUpdate(change) => {
                change.config_options.iter().find_map(|option| {
                    let SessionConfigKind::Select(select) = &option.kind else {
                        return None;
                    };
                    (option.id.0.as_ref() == "mode").then(|| select.current_value.0.to_string())
                })
            }
            _ => None,
        }
    }

    /// The agent left the mode the session was fenced in (a slash command, its own plan mode, a
    /// setting): put it back once. If it leaves again in the same turn, or cannot be put back,
    /// the turn ends.
    fn hold_mode(&self, update: &SessionUpdate) -> io::Result<()> {
        let (Some(wanted), true) = (
            self.setup.mode.as_deref(),
            self.ready.load(Ordering::SeqCst),
        ) else {
            return Ok(());
        };
        let Some(reported) = Self::reported_mode(update) else {
            return Ok(());
        };
        if reported == wanted {
            return Ok(());
        }
        let session = lock(&self.session).clone();
        let Some(session) = session else {
            return Ok(());
        };
        let tries = {
            let mut drift = lock(&self.drift);
            *drift = drift.saturating_add(1);
            *drift
        };
        if tries > 1 {
            self.fence_lost(&format!(
                "the agent left mode {wanted:?} for {reported:?} again"
            ));
            return Ok(());
        }
        let by_option = matches!(update, SessionUpdate::ConfigOptionUpdate(_));
        if by_option {
            self.request(
                Pending::Reimpose,
                "session/set_config_option",
                SetSessionConfigOptionRequest::new(
                    session,
                    "mode",
                    SessionConfigOptionValue::value_id(wanted.to_owned()),
                ),
            )
        } else {
            self.request(
                Pending::Reimpose,
                "session/set_mode",
                SetSessionModeRequest::new(session, wanted.to_owned()),
            )
        }
    }

    /// The fence cannot be kept: say why and end the turn.
    fn fence_lost(&self, why: &str) {
        self.emit(Event::Error(format!("{why}; the turn was stopped")));
        if let Err(error) = self.cancel_turn() {
            self.emit(Event::Error(format!("could not stop the turn: {error}")));
        }
    }

    /// Switch to [`SessionSetup::mode`] when the agent offers it and is not in it already, then
    /// report the session ready.
    fn set_mode_then_ready(
        &self,
        mut session: NewSessionResponse,
        system_prompt: bool,
    ) -> io::Result<()> {
        let Some(wanted) = self.setup.mode.as_deref() else {
            self.ready(session, system_prompt);
            return Ok(());
        };
        let id = session.session_id.clone();
        let (method, params) = match mode_switch(&mut session, wanted) {
            ModeSwitch::Already => {
                self.ready(session, system_prompt);
                return Ok(());
            }
            ModeSwitch::NotOffered => {
                self.emit(Event::Log(format!("the agent offers no mode {wanted:?}")));
                self.ready(session, system_prompt);
                return Ok(());
            }
            ModeSwitch::Mode => (
                "session/set_mode",
                serde_json::to_value(SetSessionModeRequest::new(id, wanted.to_owned()))?,
            ),
            ModeSwitch::Config => (
                "session/set_config_option",
                serde_json::to_value(SetSessionConfigOptionRequest::new(
                    id,
                    "mode",
                    SessionConfigOptionValue::value_id(wanted.to_owned()),
                ))?,
            ),
        };
        self.request(
            Pending::SetMode {
                session: Box::new(session),
                system_prompt,
            },
            method,
            params,
        )
    }

    fn agent_auth_methods(&self) -> Vec<AuthMethodAgent> {
        lock(&self.agent)
            .as_ref()
            .map(|agent| agent_auth_methods(&agent.auth_methods))
            .unwrap_or_default()
    }
}

enum ModeSwitch {
    Already,
    NotOffered,
    Mode,
    Config,
}

/// How to reach mode `wanted`. The returned session already shows it as current, so the window
/// does not have to wait for the agent's own update to show the right mode.
fn mode_switch(session: &mut NewSessionResponse, wanted: &str) -> ModeSwitch {
    if let Some(modes) = &mut session.modes
        && modes
            .available_modes
            .iter()
            .any(|mode| mode.id.0.as_ref() == wanted)
    {
        if modes.current_mode_id.0.as_ref() == wanted {
            return ModeSwitch::Already;
        }
        modes.current_mode_id = SessionModeId::new(wanted.to_owned());
        return ModeSwitch::Mode;
    }
    for option in session.config_options.iter_mut().flatten() {
        if option.id.0.as_ref() != "mode" {
            continue;
        }
        let SessionConfigKind::Select(select) = &mut option.kind else {
            continue;
        };
        let offered = match &select.options {
            SessionConfigSelectOptions::Ungrouped(options) => options
                .iter()
                .any(|choice| choice.value.0.as_ref() == wanted),
            SessionConfigSelectOptions::Grouped(groups) => groups
                .iter()
                .flat_map(|group| &group.options)
                .any(|choice| choice.value.0.as_ref() == wanted),
            _ => false,
        };
        if !offered {
            continue;
        }
        if select.current_value.0.as_ref() == wanted {
            return ModeSwitch::Already;
        }
        select.current_value = SessionConfigValueId::new(wanted.to_owned());
        return ModeSwitch::Config;
    }
    ModeSwitch::NotOffered
}

/// The login methods the agent runs itself. Terminal methods need a terminal this client does
/// not offer.
fn agent_auth_methods(methods: &[AuthMethod]) -> Vec<AuthMethodAgent> {
    methods
        .iter()
        .filter_map(|method| match method {
            AuthMethod::Agent(agent) => Some(agent.clone()),
            _ => None,
        })
        .collect()
}

impl Launch {
    /// The program with its arguments and environment: what it inherits from Scoutr, without
    /// the variables in `unset`, then with `env`.
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        for key in &self.unset {
            command.env_remove(key);
        }
        command
            .args(&self.args)
            .envs(self.env.iter().map(|(key, value)| (key, value)));
        command
    }
}

/// A running chat agent and its one session.
pub struct Connection {
    /// Pi's internal adapter closes its owned RPC child on stdin EOF.
    drain_on_close: bool,
    shared: Arc<Shared>,
    /// `None` once [`Connection::close`] has reaped it, so the group is signalled only once.
    child: Mutex<Option<Child>>,
}

impl Connection {
    /// Start the agent, then initialize it and open a session as `setup` describes. Everything
    /// after the spawn arrives through `sink`, beginning with [`Event::Ready`] or
    /// [`Event::AuthRequired`].
    pub fn start(
        launch: &Launch,
        setup: SessionSetup,
        sink: impl Fn(Event) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let mut command = launch.command();
        command
            .current_dir(&setup.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Its own process group, so closing the Chat also ends what `npx` started under it.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        // No console window for the agent; `close` ends its process tree with `taskkill`.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        let mut child = command.spawn()?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let mut shared = Shared::new(
            setup,
            child.stdin.take().map(|stdin| Box::new(stdin) as Writer),
            Box::new(sink),
        );
        // The local Pi adapter has no trace, even with global ACP debugging.
        let pi = launch.args.first().is_some_and(|s| s == super::pi::COMMAND);
        if !pi {
            shared.trace = std::env::var_os(TRACE_ENV).and_then(|path| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .ok()
                    .map(Mutex::new)
            });
        }
        let shared = Arc::new(shared);
        spawn_stderr(stderr, Arc::clone(&shared));
        spawn_reader(stdout, Arc::clone(&shared));
        shared.initialize()?;
        Ok(Self {
            drain_on_close: pi,
            shared,
            child: Mutex::new(Some(child)),
        })
    }

    /// A connection over any pair of streams, for the tests' in-process fake agent.
    #[cfg(test)]
    pub(super) fn over(
        writer: impl Write + Send + 'static,
        reader: impl Read + Send + 'static,
        setup: SessionSetup,
        sink: impl Fn(Event) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared::new(setup, Some(Box::new(writer)), Box::new(sink)));
        spawn_reader(reader, Arc::clone(&shared));
        shared.initialize()?;
        Ok(Self {
            drain_on_close: false,
            shared,
            child: Mutex::new(None),
        })
    }

    pub fn session(&self) -> Option<SessionId> {
        lock(&self.shared.session).clone()
    }

    /// Run one of the agent's own login methods, then open the session again.
    pub fn authenticate(&self, method: AuthMethodId) -> io::Result<()> {
        self.shared.request(
            Pending::Authenticate,
            "authenticate",
            AuthenticateRequest::new(method),
        )
    }

    /// Send one user turn.
    pub fn prompt(&self, blocks: Vec<ContentBlock>) -> io::Result<()> {
        let session = self.session().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotConnected, "the session has not started")
        })?;
        *lock(&self.shared.drift) = 0;
        self.shared.request(
            Pending::Prompt,
            "session/prompt",
            PromptRequest::new(session, blocks),
        )
    }

    /// Change the model, the effort or the speed. Any other option is refused here, whatever the
    /// window shows; see [`user_may_set`]. The agent's answer arrives as a config update.
    pub fn set_config_option(&self, id: &str, value: &str) -> io::Result<()> {
        let session = self.session().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotConnected, "the session has not started")
        })?;
        let allowed = lock(&self.shared.config)
            .iter()
            .any(|option| option.id.0.as_ref() == id && user_may_set(option));
        if !allowed {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("the Chat does not change the agent's {id:?} option"),
            ));
        }
        self.shared.request(
            Pending::SetConfig,
            "session/set_config_option",
            SetSessionConfigOptionRequest::new(
                session,
                id.to_owned(),
                SessionConfigOptionValue::value_id(value.to_owned()),
            ),
        )
    }

    /// Stop the current turn. Every permission request still waiting is answered `cancelled`, as
    /// the protocol requires.
    pub fn cancel(&self) -> io::Result<()> {
        self.shared.cancel_turn()
    }

    /// Answer an [`Event::Permission`] with one of its option ids, or `None` to cancel it.
    pub fn answer_permission(
        &self,
        request: &RequestId,
        option: Option<PermissionOptionId>,
    ) -> io::Result<()> {
        if !lock(&self.shared.permissions).remove(request) {
            return Ok(());
        }
        let outcome = match option {
            Some(option) => {
                RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(option))
            }
            None => RequestPermissionOutcome::Cancelled,
        };
        self.shared
            .reply(request, RequestPermissionResponse::new(outcome))
    }

    /// End the agent and everything it started.
    pub fn close(&self) {
        drop(lock(&self.shared.stdin).take());
        let Some(mut child) = lock(&self.child).take() else {
            return;
        };
        if self.drain_on_close {
            // Let Pi close its MCP server and private profile without blocking the window.
            std::thread::spawn(move || {
                for _ in 0..100 {
                    match child.try_wait() {
                        Ok(Some(_)) => return,
                        Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
                        Err(_) => break,
                    }
                }
                finish_child(&mut child);
            });
        } else {
            finish_child(&mut child);
        }
    }
}

fn finish_child(child: &mut Child) {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(child.id()) {
        // SAFETY: `kill` has no memory effects; a negative pid names the group `start` made.
        unsafe {
            libc::kill(-pid, libc::SIGTERM);
        }
    }
    #[cfg(windows)]
    {
        let mut taskkill = Command::new("taskkill");
        taskkill
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        std::os::windows::process::CommandExt::creation_flags(&mut taskkill, CREATE_NO_WINDOW);
        let _ = taskkill.status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

impl Drop for Connection {
    fn drop(&mut self) {
        self.close();
    }
}

fn spawn_reader(stdout: impl Read + Send + 'static, shared: Arc<Shared>) {
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let line = line.trim();
            if !line.is_empty() {
                shared.handle_line(line);
            }
        }
        lock(&shared.stdin).take();
        shared.emit(Event::Exited(None));
    });
}

fn spawn_stderr(stderr: impl Read + Send + 'static, shared: Arc<Shared>) {
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            shared.emit(Event::Log(line));
        }
    });
}

/// An agent's error as the user should read it: the message, then what the agent put in
/// `data` (codex-acp puts the real cause in `data.details` under a bare "Internal error").
fn describe(error: &Error) -> String {
    let detail = match &error.data {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Object(data)) => data
            .get("details")
            .or_else(|| data.get("message"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    };
    match detail {
        Some(detail) if !detail.trim().is_empty() => {
            format!("{}: {}", error.message, detail.trim())
        }
        _ => error.message.clone(),
    }
}

/// The call an update shows running or finished, if any. A pending call has not run yet and
/// reaches the client, if at all, as a permission request; a failed one ran and failed.
fn running_call(update: &SessionUpdate) -> Option<(ToolCallId, ToolCallStatus)> {
    let (id, status) = match update {
        SessionUpdate::ToolCall(call) => (&call.tool_call_id, Some(call.status)),
        SessionUpdate::ToolCallUpdate(change) => (&change.tool_call_id, change.fields.status),
        _ => return None,
    };
    match status {
        Some(status @ (ToolCallStatus::InProgress | ToolCallStatus::Completed)) => {
            Some((id.clone(), status))
        }
        _ => None,
    }
}

#[cfg(test)]
mod describe_tests {
    use super::*;

    #[test]
    fn an_error_shows_the_agents_details() {
        let error: Error = serde_json::from_value(json!({
            "code": -32603, "message": "Internal error",
            "data": {"details": "failed to load configuration: invalid transport\n"},
        }))
        .unwrap();
        assert_eq!(
            describe(&error),
            "Internal error: failed to load configuration: invalid transport"
        );
        let bare: Error = serde_json::from_value(json!({"code": 1, "message": "boom"})).unwrap();
        assert_eq!(describe(&bare), "boom");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_removes_the_variables_it_unsets_from_what_the_agent_inherits() {
        let launch = Launch {
            program: "agent".into(),
            args: vec!["--acp".into()],
            env: vec![("SCOUTR_SET".into(), "1".into())],
            unset: vec!["ANTHROPIC_API_KEY".into()],
        };
        let command = launch.command();
        let envs: Vec<(String, Option<String>)> = command
            .get_envs()
            .map(|(k, v)| {
                let text = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
                (text(k), v.map(text))
            })
            .collect();
        assert!(
            envs.contains(&("ANTHROPIC_API_KEY".into(), None)),
            "{envs:?}"
        );
        assert!(
            envs.contains(&("SCOUTR_SET".into(), Some("1".into()))),
            "{envs:?}"
        );
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["--acp"]);
    }

    /// Everything the client writes to the agent.
    #[derive(Clone, Default)]
    struct Sent(Arc<Mutex<Vec<u8>>>);

    impl Write for Sent {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Sent {
        fn lines(&self) -> Vec<Value> {
            String::from_utf8(self.0.lock().unwrap().clone())
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        }
    }

    fn wired(setup: SessionSetup) -> (Shared, Arc<Mutex<Vec<Event>>>, Sent) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let sent = Sent::default();
        (
            Shared::new(
                setup,
                Some(Box::new(sent.clone())),
                Box::new(move |event| seen.lock().unwrap().push(event)),
            ),
            events,
            sent,
        )
    }

    fn collect() -> (Shared, Arc<Mutex<Vec<Event>>>) {
        let (shared, events, _) = wired(SessionSetup {
            cwd: PathBuf::from("/tmp"),
            allowed_server: "scoutr-chat".into(),
            ..SessionSetup::default()
        });
        (shared, events)
    }

    fn update(line: &str) -> SessionUpdate {
        let (shared, events) = collect();
        shared.handle_line(line);
        match events.lock().unwrap().pop() {
            Some(Event::Update(update)) => *update,
            other => panic!("expected an update, got {other:?}"),
        }
    }

    fn text(chunk: &ContentChunk) -> &str {
        match &chunk.content {
            ContentBlock::Text(text) => &text.text,
            other => panic!("expected text, got {other:?}"),
        }
    }

    #[test]
    fn message_and_thought_chunks_arrive_typed() {
        let SessionUpdate::AgentMessageChunk(chunk) = update(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Olá"}}}}"#,
        ) else {
            panic!("expected a message chunk");
        };
        assert_eq!(text(&chunk), "Olá");
        let SessionUpdate::AgentThoughtChunk(chunk) = update(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"hmm"}}}}"#,
        ) else {
            panic!("expected a thought chunk");
        };
        assert_eq!(text(&chunk), "hmm");
    }

    #[test]
    fn tool_calls_and_bare_updates_keep_the_id() {
        let SessionUpdate::ToolCall(call) = update(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"save_squad_list","kind":"read","status":"pending","rawInput":{"save":"x"}}}}"#,
        ) else {
            panic!("expected a tool call");
        };
        assert_eq!(call.tool_call_id.0.as_ref(), "t1");
        assert_eq!(call.kind, ToolKind::Read);
        assert_eq!(call.raw_input, Some(json!({"save": "x"})));
        // The Claude adapter sends updates with neither a title nor a status.
        let SessionUpdate::ToolCallUpdate(change) = update(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"t1"}}}"#,
        ) else {
            panic!("expected a tool call update");
        };
        assert_eq!(change.tool_call_id.0.as_ref(), "t1");
        assert_eq!(change.fields.title, None);
        assert_eq!(change.fields.status, None);
    }

    #[test]
    fn an_unknown_update_is_logged_not_an_error() {
        let (shared, events) = collect();
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"from_the_future","x":1}}}"#);
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], Event::Log(line) if line.contains("skipped")));
    }

    #[test]
    fn updates_for_another_session_are_ignored() {
        let (shared, events) = collect();
        *shared.session.lock().unwrap() = Some(SessionId::new("mine"));
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"other","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"x"}}}}"#);
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn a_permission_request_is_remembered_until_answered() {
        let (shared, events) = collect();
        shared.handle_line(r#"{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"t1","title":"scoutr-chat: game_tactics_set"},"options":[{"optionId":"ok","name":"Allow","kind":"allow_once"},{"optionId":"no","name":"Reject","kind":"reject_once"}]}}"#);
        let Event::Permission {
            request,
            params,
            tool,
        } = events.lock().unwrap()[0].clone()
        else {
            panic!("expected a permission event");
        };
        assert_eq!(request, RequestId::Number(7));
        assert_eq!(tool, "game_tactics_set");
        assert_eq!(params.options[1].kind, PermissionOptionKind::RejectOnce);
        assert!(
            shared
                .permissions
                .lock()
                .unwrap()
                .contains(&RequestId::Number(7))
        );
    }

    #[test]
    fn session_new_auth_error_asks_for_a_login() {
        let (shared, events) = collect();
        *shared.agent.lock().unwrap() = Some(
            serde_json::from_value(json!({
                "protocolVersion": 1,
                "authMethods": [{"id": "chatgpt", "name": "Sign in with ChatGPT"}],
            }))
            .unwrap(),
        );
        shared.pending.lock().unwrap().insert(
            1,
            Pending::NewSession {
                system_prompt: false,
            },
        );
        shared.handle_line(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Authentication required"}}"#);
        assert!(matches!(
            &events.lock().unwrap()[0],
            Event::AuthRequired { methods } if methods[0].id.0.as_ref() == "chatgpt"
        ));
    }

    #[test]
    fn a_prompt_response_ends_the_turn_and_a_session_response_starts_it() {
        let (shared, events) = collect();
        shared.pending.lock().unwrap().insert(
            1,
            Pending::NewSession {
                system_prompt: true,
            },
        );
        shared.pending.lock().unwrap().insert(2, Pending::Prompt);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"sess_1"}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}"#);
        let events = events.lock().unwrap();
        assert!(matches!(
            &events[0],
            Event::Ready { session, system_prompt: true, .. } if session.session_id.0.as_ref() == "sess_1"
        ));
        assert!(matches!(
            &events[1],
            Event::TurnEnded(Some(response)) if response.stop_reason == StopReason::EndTurn
        ));
        assert_eq!(
            shared
                .session
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| s.0.as_ref()),
            Some("sess_1")
        );
    }

    #[test]
    fn a_failed_prompt_still_ends_the_turn() {
        let (shared, events) = collect();
        shared.pending.lock().unwrap().insert(3, Pending::Prompt);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32603,"message":"boom"}}"#);
        assert_eq!(
            *events.lock().unwrap(),
            [Event::Error("boom".into()), Event::TurnEnded(None)]
        );
    }

    #[test]
    fn terminal_auth_methods_are_not_offered() {
        let agent: InitializeResponse = serde_json::from_value(json!({
            "protocolVersion": 1,
            "authMethods": [
                {"id": "agent-login", "name": "Log in"},
                {"id": "tty", "name": "Terminal", "type": "terminal", "args": ["--login"]},
            ],
        }))
        .unwrap();
        let methods = agent_auth_methods(&agent.auth_methods);
        assert_eq!(methods.len(), 1);
        assert_eq!(methods[0].id.0.as_ref(), "agent-login");
    }

    fn initialized(advertises_system_prompt: bool) -> Value {
        let capabilities = if advertises_system_prompt {
            json!({"sessionCapabilities": {"systemPrompt": {}}})
        } else {
            json!({})
        };
        json!({"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": capabilities}})
    }

    #[test]
    fn the_session_request_carries_the_servers_and_instructions_only_when_advertised() {
        for advertised in [true, false] {
            let (shared, _, sent) = wired(SessionSetup {
                cwd: PathBuf::from("/tmp/chat"),
                servers: vec![
                    McpServerStdio::new("scoutr-chat", "/opt/fm-scoutr")
                        .args(vec!["mcp".into(), "--read-only".into()])
                        .env(vec![EnvVariable::new("FM_BRIDGE_ADDR", "127.0.0.1:1")]),
                ],
                instructions: Some("Be brief.".into()),
                meta: Some(
                    json!({"disableBuiltInTools": true})
                        .as_object()
                        .unwrap()
                        .clone(),
                ),
                ..SessionSetup::default()
            });
            shared
                .pending
                .lock()
                .unwrap()
                .insert(0, Pending::Initialize);
            shared.handle_line(&initialized(advertised).to_string());
            let lines = sent.lines();
            assert_eq!(lines.len(), 1);
            let request = &lines[0];
            assert_eq!(request["method"], "session/new");
            assert_eq!(request["params"]["cwd"], "/tmp/chat");
            let server = &request["params"]["mcpServers"][0];
            assert_eq!(server["name"], "scoutr-chat");
            assert_eq!(server["command"], "/opt/fm-scoutr");
            assert_eq!(server["args"], json!(["mcp", "--read-only"]));
            assert_eq!(
                server["env"],
                json!([{"name": "FM_BRIDGE_ADDR", "value": "127.0.0.1:1"}])
            );
            assert_eq!(
                request["params"]["systemPrompt"]["content"][0]["text"].as_str(),
                advertised.then_some("Be brief.")
            );
            assert_eq!(request["params"]["_meta"]["disableBuiltInTools"], true);
        }
    }

    #[test]
    fn cancel_answers_every_waiting_permission() {
        let (shared, _, sent) = wired(SessionSetup::default());
        *shared.session.lock().unwrap() = Some(SessionId::new("s"));
        shared
            .permissions
            .lock()
            .unwrap()
            .insert(RequestId::Number(9));
        let connection = Connection {
            drain_on_close: false,
            shared: Arc::new(shared),
            child: Mutex::new(None),
        };
        connection.cancel().unwrap();
        let lines = sent.lines();
        assert_eq!(lines[0]["method"], "session/cancel");
        assert_eq!(lines[1]["id"], 9);
        assert_eq!(lines[1]["result"]["outcome"]["outcome"], "cancelled");
        // Answered once only: a late click on the card sends nothing more.
        connection
            .answer_permission(&RequestId::Number(9), Some(PermissionOptionId::new("ok")))
            .unwrap();
        assert_eq!(sent.lines().len(), 2);
    }

    #[test]
    fn on_finish_lets_a_fence_decide_before_stopping() {
        let (shared, events, sent) = wired(SessionSetup {
            allowed_server: "scoutr-chat".into(),
            stop_unasked: StopUnasked::OnFinish,
            ..SessionSetup::default()
        });
        *shared.session.lock().unwrap() = Some(SessionId::new("s"));
        let update = |line: &str| {
            shared.handle_line(&format!(
                r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{line}}}}}"#
            ))
        };
        // Antigravity: in_progress, then its hook denies, and the call fails. Nothing to stop.
        update(
            r#"{"sessionUpdate":"tool_call","toolCallId":"r1","name":"read_file","title":"File /etc/hostname","kind":"read","status":"in_progress"}"#,
        );
        update(r#"{"sessionUpdate":"tool_call_update","toolCallId":"r1","status":"failed"}"#);
        assert!(sent.lines().is_empty());
        // A call the hook let through and that finished is still stopped.
        update(
            r#"{"sessionUpdate":"tool_call","toolCallId":"r2","name":"run_command","title":"ls /","kind":"execute","status":"in_progress"}"#,
        );
        assert!(sent.lines().is_empty());
        update(r#"{"sessionUpdate":"tool_call_update","toolCallId":"r2","status":"completed"}"#);
        let lines = sent.lines();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0]["method"], "session/cancel");
        assert!(events.lock().unwrap().iter().any(|event| matches!(
            event,
            Event::Blocked { tool_call } if tool_call.tool_call_id.0.as_ref() == "r2"
        )));
    }

    #[test]
    fn another_tool_that_runs_without_asking_stops_the_turn() {
        let (shared, events, sent) = wired(SessionSetup {
            allowed_server: "scoutr-chat".into(),
            ..SessionSetup::default()
        });
        *shared.session.lock().unwrap() = Some(SessionId::new("s"));
        let update = |line: &str| {
            shared.handle_line(&format!(
                r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{line}}}}}"#
            ))
        };
        // Scoutr's own call runs without a word.
        update(
            r#"{"sessionUpdate":"tool_call","toolCallId":"m1","title":"scoutr-chat: server_status","kind":"execute","status":"in_progress","rawInput":{"server":"scoutr-chat","tool":"server_status","arguments":{}}}"#,
        );
        update(r#"{"sessionUpdate":"tool_call_update","toolCallId":"m1","status":"completed"}"#);
        assert!(sent.lines().is_empty());
        // Codex in read-only: `ls /` announced pending, then completed, with no request.
        update(
            r#"{"sessionUpdate":"tool_call","toolCallId":"exec-1","title":"List files","kind":"read","status":"pending"}"#,
        );
        assert!(sent.lines().is_empty());
        update(
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"exec-1","status":"completed"}"#,
        );
        update(
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"exec-1","status":"completed"}"#,
        );
        let lines = sent.lines();
        assert_eq!(lines.len(), 1, "cancelled once: {lines:?}");
        assert_eq!(lines[0]["method"], "session/cancel");
        let events = events.lock().unwrap();
        let blocked: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Event::Blocked { tool_call } => Some(tool_call),
                _ => None,
            })
            .collect();
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].tool_call_id.0.as_ref(), "exec-1");
        assert_eq!(blocked[0].fields.title.as_deref(), Some("List files"));
    }

    #[test]
    fn a_permission_for_another_tool_is_refused_without_asking() {
        let (shared, events, sent) = wired(SessionSetup {
            allowed_server: "scoutr-chat".into(),
            ..SessionSetup::default()
        });
        // Claude names its shell `Bash` in the tool call the request then points at.
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"b1","title":"ls /","kind":"execute","_meta":{"claudeCode":{"toolName":"Bash"}}}}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"b1"},"options":[{"optionId":"allow","name":"Allow","kind":"allow_once"},{"optionId":"reject","name":"Reject","kind":"reject_once"}]}}"#);
        let reply = &sent.lines()[0];
        assert_eq!(reply["id"], "p1");
        assert_eq!(
            reply["result"]["outcome"],
            json!({"outcome": "selected", "optionId": "reject"})
        );
        let events = events.lock().unwrap();
        assert!(
            matches!(&events[1], Event::Blocked { tool_call } if tool_call.tool_call_id.0.as_ref() == "b1")
        );
        assert!(shared.permissions.lock().unwrap().is_empty());
    }

    #[test]
    fn a_permission_that_names_only_an_earlier_scoutr_call_is_asked() {
        let (shared, events, sent) = wired(SessionSetup {
            allowed_server: "scoutr-chat".into(),
            ..SessionSetup::default()
        });
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"m1","title":"scoutr-chat: game_individual_training_set","kind":"execute","rawInput":{"server":"scoutr-chat","tool":"game_individual_training_set","arguments":{}}}}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":5,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"m1"},"options":[{"optionId":"ok","name":"Allow","kind":"allow_once"}]}}"#);
        assert!(sent.lines().is_empty());
        assert!(
            matches!(&events.lock().unwrap()[1], Event::Permission { tool, .. } if tool == "game_individual_training_set")
        );
    }

    #[test]
    fn a_refused_foreign_call_that_runs_anyway_cancels_the_turn_once() {
        let (shared, events, sent) = wired(SessionSetup {
            allowed_server: "scoutr-chat".into(),
            ..SessionSetup::default()
        });
        *shared.session.lock().unwrap() = Some(SessionId::new("s"));
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"b1","title":"ls /","kind":"execute","status":"pending","_meta":{"claudeCode":{"toolName":"Bash"}}}}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"b1"},"options":[{"optionId":"allow","name":"Allow","kind":"allow_once"},{"optionId":"reject","name":"Reject","kind":"reject_once"}]}}"#);
        // The agent ignores the refusal and runs the tool anyway.
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"b1","status":"in_progress"}}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"b1","status":"completed"}}}"#);
        let lines = sent.lines();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0]["id"], "p1");
        assert_eq!(lines[1]["method"], "session/cancel");
        let blocked = events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, Event::Blocked { .. }))
            .count();
        assert_eq!(blocked, 1);
    }

    #[test]
    fn a_permission_that_identifies_a_scoutr_call_is_remembered_for_later_updates() {
        let (shared, events, sent) = wired(SessionSetup {
            allowed_server: "scoutr-chat".into(),
            ..SessionSetup::default()
        });
        *shared.session.lock().unwrap() = Some(SessionId::new("s"));
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"m1","title":"Tool","kind":"execute","status":"pending"}}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":8,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"m1","_meta":{"claudeCode":{"toolName":"mcp__scoutr-chat__game_tactics_set"}}},"options":[{"optionId":"ok","name":"Allow","kind":"allow_once"}]}}"#);
        assert!(
            matches!(&events.lock().unwrap()[1], Event::Permission { tool, .. } if tool == "game_tactics_set")
        );
        // Later updates omit `_meta`; the call is still Scoutr's and must not be cancelled.
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"m1","status":"in_progress"}}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"m1","status":"completed"}}}"#);
        assert!(sent.lines().is_empty(), "{:?}", sent.lines());
        assert!(
            !events
                .lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, Event::Blocked { .. }))
        );
    }

    fn new_session(modes: Value, config: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s1", "modes": modes, "configOptions": config}})
    }

    #[test]
    fn the_mode_is_set_before_the_session_is_ready() {
        let modes = json!({"currentModeId": "agent", "availableModes": [{"id": "agent", "name": "Agent"}, {"id": "read-only", "name": "Read only"}]});
        let (shared, events, sent) = wired(SessionSetup {
            mode: Some("read-only".into()),
            ..SessionSetup::default()
        });
        shared.pending.lock().unwrap().insert(
            1,
            Pending::NewSession {
                system_prompt: false,
            },
        );
        shared.handle_line(&new_session(modes, Value::Null).to_string());
        assert!(
            events.lock().unwrap().is_empty(),
            "not ready before the switch"
        );
        let switch = &sent.lines()[0];
        assert_eq!(switch["method"], "session/set_mode");
        assert_eq!(
            switch["params"],
            json!({"sessionId": "s1", "modeId": "read-only"})
        );
        shared
            .handle_line(&json!({"jsonrpc": "2.0", "id": switch["id"], "result": {}}).to_string());
        assert!(matches!(
            &events.lock().unwrap()[0],
            Event::Ready { session, .. } if session.modes.as_ref().unwrap().current_mode_id.0.as_ref() == "read-only"
        ));
    }

    #[test]
    fn the_mode_can_be_a_config_option_and_a_failed_switch_still_starts() {
        let config = json!([{"id": "mode", "name": "Mode", "type": "select", "currentValue": "agent", "options": [{"value": "agent", "name": "Agent"}, {"value": "read-only", "name": "Read only"}]}]);
        let (shared, events, sent) = wired(SessionSetup {
            mode: Some("read-only".into()),
            ..SessionSetup::default()
        });
        shared.pending.lock().unwrap().insert(
            1,
            Pending::NewSession {
                system_prompt: false,
            },
        );
        shared.handle_line(&new_session(Value::Null, config).to_string());
        let switch = &sent.lines()[0];
        assert_eq!(switch["method"], "session/set_config_option");
        assert_eq!(switch["params"]["configId"], "mode");
        assert_eq!(switch["params"]["value"], "read-only");
        shared.handle_line(&json!({"jsonrpc": "2.0", "id": switch["id"], "error": {"code": -32603, "message": "no"}}).to_string());
        let events = events.lock().unwrap();
        assert!(matches!(&events[0], Event::Log(line) if line.contains("could not switch")));
        assert!(matches!(&events[1], Event::Ready { .. }));
    }

    #[test]
    fn a_mode_the_agent_lacks_is_logged_and_skipped() {
        let (shared, events, sent) = wired(SessionSetup {
            mode: Some("read-only".into()),
            ..SessionSetup::default()
        });
        shared.pending.lock().unwrap().insert(
            1,
            Pending::NewSession {
                system_prompt: false,
            },
        );
        shared.handle_line(&new_session(Value::Null, Value::Null).to_string());
        assert!(sent.lines().is_empty());
        let events = events.lock().unwrap();
        assert!(matches!(&events[1], Event::Ready { .. }));
    }

    #[test]
    fn a_selected_permission_names_the_option() {
        let (shared, _, sent) = wired(SessionSetup::default());
        shared
            .permissions
            .lock()
            .unwrap()
            .insert(RequestId::Str("p".into()));
        let connection = Connection {
            drain_on_close: false,
            shared: Arc::new(shared),
            child: Mutex::new(None),
        };
        connection
            .answer_permission(
                &RequestId::Str("p".into()),
                Some(PermissionOptionId::new("ok")),
            )
            .unwrap();
        let reply = &sent.lines()[0];
        assert_eq!(reply["id"], "p");
        assert_eq!(
            reply["result"]["outcome"],
            json!({"outcome": "selected", "optionId": "ok"})
        );
    }

    #[test]
    fn an_unsupported_request_gets_method_not_found() {
        let (shared, _, sent) = wired(SessionSetup::default());
        shared.handle_line(r#"{"jsonrpc":"2.0","id":4,"method":"fs/read_text_file","params":{}}"#);
        let reply = &sent.lines()[0];
        assert_eq!(reply["id"], 4);
        assert_eq!(reply["error"]["code"], -32601);
    }

    fn ready_session(mode: &str, config: Value) -> (Shared, Arc<Mutex<Vec<Event>>>, Sent) {
        let modes = json!({"currentModeId": mode, "availableModes": [{"id": "default", "name": "Ask"}, {"id": "auto", "name": "Auto"}]});
        let (shared, events, sent) = wired(SessionSetup {
            mode: Some("default".into()),
            ..SessionSetup::default()
        });
        shared.pending.lock().unwrap().insert(
            1,
            Pending::NewSession {
                system_prompt: false,
            },
        );
        shared.handle_line(&new_session(modes, config).to_string());
        assert!(matches!(&events.lock().unwrap()[0], Event::Ready { .. }));
        events.lock().unwrap().clear();
        sent.0.lock().unwrap().clear();
        (shared, events, sent)
    }

    fn mode_update(mode: &str) -> String {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": {"sessionUpdate": "current_mode_update", "currentModeId": mode}}}).to_string()
    }

    #[test]
    fn a_mode_change_is_put_back_once_then_ends_the_turn() {
        let (shared, events, sent) = ready_session("default", Value::Null);
        // Its own mode reported back is not a change.
        shared.handle_line(&mode_update("default"));
        assert!(sent.lines().is_empty());
        shared.handle_line(&mode_update("auto"));
        let lines = sent.lines();
        assert_eq!(lines[0]["method"], "session/set_mode");
        assert_eq!(lines[0]["params"]["modeId"], "default");
        assert!(
            !events
                .lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, Event::Error(_)))
        );
        shared.handle_line(&mode_update("auto"));
        let lines = sent.lines();
        assert_eq!(lines.last().unwrap()["method"], "session/cancel");
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, Event::Error(text) if text.contains("again")))
        );
    }

    #[test]
    fn a_failed_put_back_ends_the_turn() {
        let (shared, events, sent) = ready_session("default", Value::Null);
        shared.handle_line(&mode_update("auto"));
        let id = sent.lines()[0]["id"].clone();
        shared.handle_line(
            &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "no"}})
                .to_string(),
        );
        assert_eq!(sent.lines().last().unwrap()["method"], "session/cancel");
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .any(|e| matches!(e, Event::Error(text) if text.contains("could not put")))
        );
    }

    #[test]
    fn only_model_effort_and_speed_can_be_set() {
        let config = json!([
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "a", "options": [{"value": "a", "name": "A"}, {"value": "b", "name": "B"}]},
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "default", "options": [{"value": "default", "name": "Ask"}]},
            {"id": "collaboration_mode", "name": "Collab", "category": "collaboration_mode", "type": "select", "currentValue": "default", "options": [{"value": "default", "name": "Default"}]},
            {"id": "ultracode", "name": "Ultracode", "category": "model_config", "type": "select", "currentValue": "off", "options": [{"value": "off", "name": "Off"}]},
        ]);
        let (shared, events, sent) = ready_session("default", config);
        let connection = Connection {
            drain_on_close: false,
            shared: Arc::new(shared),
            child: Mutex::new(None),
        };
        for refused in ["mode", "collaboration_mode", "ultracode", "unknown"] {
            let error = connection.set_config_option(refused, "x").unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{refused}");
        }
        assert!(sent.lines().is_empty());
        connection.set_config_option("model", "b").unwrap();
        let request = sent.lines()[0].clone();
        assert_eq!(request["method"], "session/set_config_option");
        assert_eq!(request["params"]["configId"], "model");
        assert_eq!(request["params"]["value"], "b");
        connection.shared.handle_line(
            &json!({"jsonrpc": "2.0", "id": request["id"], "result": {"configOptions": []}})
                .to_string(),
        );
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(Event::Update(update)) if matches!(**update, SessionUpdate::ConfigOptionUpdate(_))
        ));
    }

    fn load_setup() -> SessionSetup {
        SessionSetup {
            cwd: PathBuf::from("/tmp/chat"),
            servers: vec![McpServerStdio::new("scoutr-chat", "/opt/fm-scoutr")],
            meta: Some(
                json!({"claudeCode": {"options": {"tools": []}}})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
            mode: Some("default".into()),
            resume: Some(SessionId::new("old")),
            allowed_server: "scoutr-chat".into(),
            ..SessionSetup::default()
        }
    }

    #[test]
    fn a_resumed_session_is_fenced_again_and_its_replay_is_not_shown() {
        let (shared, events, sent) = wired(load_setup());
        shared
            .pending
            .lock()
            .unwrap()
            .insert(0, Pending::Initialize);
        shared.handle_line(&json!({"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}}).to_string());
        let load = sent.lines()[0].clone();
        assert_eq!(load["method"], "session/load");
        assert_eq!(load["params"]["sessionId"], "old");
        assert_eq!(load["params"]["cwd"], "/tmp/chat");
        assert_eq!(load["params"]["mcpServers"][0]["name"], "scoutr-chat");
        assert_eq!(
            load["params"]["_meta"]["claudeCode"]["options"]["tools"],
            json!([])
        );
        // The replay: an old foreign call that ran is neither shown nor stopped.
        shared.handle_line(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "old", "update": {"sessionUpdate": "tool_call", "toolCallId": "x", "title": "ls /", "kind": "execute", "status": "completed"}}}).to_string());
        shared.handle_line(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "old", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "old"}}}}).to_string());
        assert!(events.lock().unwrap().is_empty());
        assert_eq!(sent.lines().len(), 1, "no cancel for the replay");
        let modes = json!({"currentModeId": "auto", "availableModes": [{"id": "default", "name": "Ask"}, {"id": "auto", "name": "Auto"}]});
        shared.handle_line(
            &json!({"jsonrpc": "2.0", "id": load["id"], "result": {"modes": modes}}).to_string(),
        );
        let switch = sent.lines()[1].clone();
        assert_eq!(switch["method"], "session/set_mode");
        assert_eq!(
            switch["params"],
            json!({"sessionId": "old", "modeId": "default"})
        );
        shared
            .handle_line(&json!({"jsonrpc": "2.0", "id": switch["id"], "result": {}}).to_string());
        assert!(matches!(
            &events.lock().unwrap()[0],
            Event::Ready { resumed: true, session, .. } if session.session_id.0.as_ref() == "old"
        ));
        // Live updates after the load are shown again.
        shared.handle_line(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "old", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "new"}}}}).to_string());
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(Event::Update(_))
        ));
    }

    #[test]
    fn a_failed_or_unsupported_load_starts_a_new_session() {
        let (shared, events, sent) = wired(load_setup());
        shared
            .pending
            .lock()
            .unwrap()
            .insert(0, Pending::Initialize);
        shared.handle_line(&json!({"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {}}}).to_string());
        assert_eq!(sent.lines()[0]["method"], "session/new");
        assert!(
            matches!(&events.lock().unwrap()[0], Event::Log(text) if text.contains("cannot load"))
        );

        let (shared, events, sent) = wired(load_setup());
        shared
            .pending
            .lock()
            .unwrap()
            .insert(0, Pending::Initialize);
        shared.handle_line(&json!({"jsonrpc": "2.0", "id": 0, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}}).to_string());
        let load = sent.lines()[0].clone();
        shared.handle_line(&json!({"jsonrpc": "2.0", "id": load["id"], "error": {"code": -32002, "message": "Resource not found"}}).to_string());
        assert_eq!(sent.lines()[1]["method"], "session/new");
        assert!(shared.session.lock().unwrap().is_none());
        assert!(!shared.loading.load(Ordering::SeqCst));
        assert!(
            matches!(&events.lock().unwrap()[0], Event::Log(text) if text.contains("could not resume"))
        );
        shared.handle_line(
            &new_session(Value::Null, Value::Null)
                .to_string()
                .replace("\"id\":1", &format!("\"id\":{}", sent.lines()[1]["id"])),
        );
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(Event::Ready { resumed: false, .. })
        ));
    }
}
