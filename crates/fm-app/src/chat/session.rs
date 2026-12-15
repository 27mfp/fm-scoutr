//! The Chat's live side: one agent process, the conversation it holds, and what the panel shows
//! about it.
//!
//! [`ChatSession`] owns the [`Connection`] and the [`Thread`]. The connection's events arrive on
//! another thread; they go through a channel to a task on the window's executor, which folds every
//! event already waiting into the thread and notifies once, so a burst of answer chunks costs one
//! frame rather than one per chunk.
//!
//! Conversations are kept in the catalog, per Career, through `fm-store`. A kept conversation is
//! resumed with `session/load` when the same agent can load it; otherwise it stays readable and
//! the next question starts a new one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use fm_mcp::Policy;
use fm_mcp::fog::FogOfWar;
use fm_store::{Catalog, ConversationSummary};
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{AppContext, Context, EventEmitter, ListAlignment, ListState, Task, px};

use super::acp::{
    self, AuthMethodAgent, AvailableCommand, Connection, Event, SessionConfigKind,
    SessionConfigOption, SessionConfigSelectOptions, SessionId, SessionUpdate,
};
use super::commands::{self, Match};
use super::pi::local;
use super::thread::{Entry, Splice, Thread};
use super::{Context as AskContext, Preset, Rules};
use crate::i18n::Language;
use crate::preferences::{ChatPreferences, ClaudeLogin};

/// The environment variable the Claude agent reads its API key from. The Chat only checks that it
/// is set; the key itself never passes through Scoutr.
pub const CLAUDE_API_KEY_ENV: &str = "ANTHROPIC_API_KEY";

/// How long a conversation title is when it comes from the first question.
const TITLE_CHARS: usize = 60;
const PI_REVIEW: &str =
    "Local Pi: review the provider, helper and destination in Settings → Chat before sending.";

/// Where the agent is.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not started: nothing asked yet, or the settings changed.
    Off,
    Starting,
    Ready,
    /// A turn is running.
    Answering,
    /// The agent wants a login the user does in a terminal.
    NoLogin {
        hint: String,
        methods: Vec<AuthMethodAgent>,
    },
    Failed(String),
}

/// What the window must keep when the session changes it.
#[derive(Clone, Debug, PartialEq)]
pub enum ChatEvent {
    /// The user chose a model, an effort or a speed; the window remembers it for this agent.
    Chose {
        agent: String,
        option: String,
        value: String,
    },
}

/// Everything the session is started from. A change to any of it starts a new agent.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub chat: ChatPreferences,
    pub fog_of_war: bool,
    pub language: Language,
    pub bridge_addr: String,
    pub catalog: PathBuf,
    /// Where the agent's empty working folder goes.
    pub data_dir: PathBuf,
    /// This executable, which the agent starts as Scoutr's MCP server.
    pub exe: PathBuf,
}

impl Settings {
    /// The preset the settings name, or `None` for an unknown id.
    pub fn preset(&self) -> Option<&'static Preset> {
        if self.chat.agent == super::CUSTOM.id {
            Some(&super::CUSTOM)
        } else {
            super::preset(&self.chat.agent)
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
            language: Some(
                match self.language {
                    Language::English => "English",
                    Language::Portuguese => "Portuguese (Portugal)",
                }
                .to_owned(),
            ),
        }
    }

    /// Check the synchronous preconditions for starting `preset`.
    fn check_launch(&self, preset: &Preset, allow_test_preset: bool) -> Result<(), String> {
        if preset.id == super::CUSTOM.id {
            return super::custom_launch(&self.chat.custom_command).map(|_| ());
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
        // A test never starts, or asks about, the user's own agents.
        if cfg!(test) && !allow_test_preset {
            return Err(format!(
                "tests start only a custom agent, not {}",
                preset.label
            ));
        }
        Ok(())
    }

    /// Build the launch configuration once any required server list is ready.
    fn launch_with(
        &self,
        preset: &Preset,
        own: &[super::OwnServer],
    ) -> Result<acp::Launch, String> {
        if preset.id == super::CUSTOM.id {
            return super::custom_launch(&self.chat.custom_command);
        }
        let mut launch = preset.launch(own);
        if preset.fence == super::Fence::Pi {
            launch.program = self.exe.to_string_lossy().into_owned();
            launch.args = vec![super::pi::COMMAND.to_owned()];
            launch.unset.push(local::APPROVAL.to_owned());
        }
        Ok(self.with_claude_login(preset, launch))
    }

    /// How to start the agent without listing external servers, for unit tests.
    #[cfg(test)]
    fn launch(&self, preset: &Preset) -> Result<acp::Launch, String> {
        self.check_launch(preset, false)?;
        self.launch_with(preset, &[])
    }

    /// With the subscription, a key exported in the shell stays away from Claude, which would
    /// otherwise bill it instead of the user's Claude login.
    fn with_claude_login(&self, preset: &Preset, mut launch: acp::Launch) -> acp::Launch {
        if preset.id == "claude" && self.chat.claude_login == ClaudeLogin::Subscription {
            launch.unset.push(CLAUDE_API_KEY_ENV.to_owned());
        }
        launch
    }
}

/// The save a question is about. Conversations are kept per `career`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Save {
    pub career: String,
    /// The save's canonical path.
    pub source: Option<String>,
}

/// The catalog row an open conversation currently writes to, with the save source it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct StoredRow {
    id: i64,
    source: Option<String>,
}

/// The catalog row and highest snapshot sequence already written for one open conversation.
#[derive(Default)]
struct PersistState {
    row: Option<StoredRow>,
    last_written_seq: u64,
}

/// One immutable conversation snapshot queued for the catalog.
struct PersistSnapshot {
    catalog: PathBuf,
    career: String,
    source: Option<String>,
    agent: String,
    session_id: Option<String>,
    title: String,
    entries: String,
    sent_instructions: Option<String>,
}

/// The Chat's agent and conversation.
pub struct ChatSession {
    // In-memory only. Selecting a model is not permission to run its helper.
    pub(crate) pi_profile: Option<local::Profile>,
    pi_approval: Option<String>,
    pub(crate) pi_failed: bool,

    settings: Settings,
    status: Status,
    connection: Option<Connection>,
    /// Takes the connection's events; dropping it stops reading them.
    reader: Option<Task<()>>,
    pub thread: Thread,
    /// The panel's list, kept in step with [`Thread::entries`].
    pub list: ListState,
    save: Option<Save>,
    /// The catalog row and write watermark of this conversation. Shared with the writes in flight,
    /// which run under the lock and skip any snapshot older than `last_written_seq`.
    stored: Arc<Mutex<PersistState>>,
    /// Monotonic sequence assigned to each [`ChatSession::persist`] snapshot so out-of-order
    /// background tasks can never overwrite a newer write with an older one.
    persist_seq: u64,
    /// The agent's session id, kept with the conversation for `session/load`.
    session_id: Option<String>,
    /// The agent the conversation was held with, for resuming it.
    agent_of_conversation: Option<String>,
    /// The agent commands the Chat passes on.
    pub commands: Vec<AvailableCommand>,
    /// The agent's config options as last reported.
    config: Vec<SessionConfigOption>,
    /// The rules, still to go with the next prompt when the agent took no system prompt or the
    /// rules changed since the session last received them.
    instructions: Option<String>,
    /// The rules text the agent session last received, persisted with the conversation so a
    /// resumed session gets updated instructions only when the rules changed.
    sent_instructions: Option<String>,
    /// Questions asked before the agent was ready.
    queued: Vec<(String, AskContext)>,
    /// A notice above the conversation, such as a conversation that could not be resumed.
    pub notice: Option<String>,
    /// The thread on screen came from the catalog and this agent could not resume it; it stays
    /// readable until the next question starts a fresh conversation.
    unresumed: bool,
    /// The conversations of this Career, newest first, once listed.
    pub history: Option<Vec<ConversationSummary>>,
    /// The agent's last stderr lines, shown when it fails.
    log: Vec<String>,
    /// Test hook replacing `Preset::list_own_servers` so tests never spawn `npx`.
    #[cfg(test)]
    own_servers: Option<Arc<dyn Fn() -> std::io::Result<Vec<super::OwnServer>> + Send + Sync>>,
    /// The last launch handed to [`ChatSession::connect`], for tests.
    #[cfg(test)]
    last_launch: Option<acp::Launch>,
}

impl EventEmitter<ChatEvent> for ChatSession {}

impl ChatSession {
    pub fn new(settings: Settings) -> Self {
        let local = settings.chat.agent == "pi" && settings.chat.pi_local;
        Self {
            pi_profile: if local {
                local::Profile::current().ok()
            } else {
                None
            },
            pi_approval: None,
            pi_failed: false,
            settings,
            status: Status::Off,
            connection: None,
            reader: None,
            thread: Thread::new(super::SERVER_NAME),
            list: new_list(0),
            save: None,
            stored: Arc::default(),
            persist_seq: 0,
            session_id: None,
            agent_of_conversation: None,
            commands: Vec::new(),
            config: Vec::new(),
            instructions: None,
            sent_instructions: None,
            queued: Vec::new(),
            notice: None,
            unresumed: false,
            history: None,
            log: Vec::new(),
            #[cfg(test)]
            own_servers: None,
            #[cfg(test)]
            last_launch: None,
        }
    }

    fn pi_local(&self) -> bool {
        self.settings.chat.agent == "pi" && self.settings.chat.pi_local
    }

    pub(crate) fn pi_selected(&self) -> Option<local::Selection> {
        self.pi_profile.as_ref()?.selected(&self.settings.chat)
    }

    pub(crate) fn pi_approved(&self) -> bool {
        self.pi_approval.is_some()
    }

    pub(crate) fn reload_pi(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.pi_failed = false;
        self.pi_profile = if self.pi_local() {
            local::Profile::current().ok()
        } else {
            None
        };
        cx.notify();
    }

    pub(crate) fn approve_pi(&mut self, reviewed: &local::Selection, cx: &mut Context<Self>) {
        // A stale frame must not authorize the newly loaded selection.
        if self.pi_local() && self.pi_selected().as_ref() == Some(reviewed) {
            self.pi_approval = reviewed.approval().ok();
            self.pi_failed = self.pi_approval.is_none();
            if !self.pi_failed {
                self.notice = None;
            }
            cx.notify();
        }
    }

    fn pi_permitted(&self) -> bool {
        self.pi_approval.as_ref().is_some_and(|approval| {
            self.pi_selected().and_then(|s| s.approval().ok()).as_ref() == Some(approval)
        })
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// The custom agent starts with no fence of its own; the panel says so.
    pub fn unfenced(&self) -> bool {
        self.settings
            .preset()
            .is_some_and(|p| p.fence == super::Fence::None)
    }

    /// The agent's label, for the panel's header.
    pub fn agent_label(&self) -> &'static str {
        self.settings.preset().map_or("?", |p| p.label)
    }

    /// The id of the agent the settings name (`claude`, `codex`, `gemini` or `custom`).
    pub fn agent_id(&self) -> &str {
        &self.settings.chat.agent
    }

    /// The options the user may change: the model, the effort and the speed, as selects.
    pub fn choices(&self) -> Vec<&SessionConfigOption> {
        self.config
            .iter()
            .filter(|option| acp::user_may_set(option))
            .filter(|option| matches!(option.kind, SessionConfigKind::Select(_)))
            .collect()
    }

    /// A conversation is open in the panel.
    pub fn has_conversation(&self) -> bool {
        !self.thread.entries.is_empty()
    }

    /// Change what the session starts from. Anything that reaches the agent ends the running one;
    /// the conversation stays and the next question resumes it when it can.
    pub fn set_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        if settings == self.settings {
            return;
        }
        let restart = settings.chat.agent != self.settings.chat.agent
            || settings.chat.pi_local != self.settings.chat.pi_local
            || settings.chat.choices.get(local::CHOICES)
                != self.settings.chat.choices.get(local::CHOICES)
            || settings.chat.custom_command != self.settings.chat.custom_command
            || settings.chat.proposals != self.settings.chat.proposals
            || settings.chat.claude_login != self.settings.chat.claude_login
            || settings.fog_of_war != self.settings.fog_of_war
            || settings.language != self.settings.language
            || settings.bridge_addr != self.settings.bridge_addr
            || settings.catalog != self.settings.catalog;
        self.settings = settings;
        if restart {
            self.reload_pi(cx);
        }
    }

    /// The save the window shows. Another Career gets its own conversations.
    pub fn set_save(&mut self, save: Option<Save>, cx: &mut Context<Self>) {
        let career = |s: &Option<Save>| s.as_ref().map(|s| s.career.clone());
        if career(&save) != career(&self.save) {
            self.save = save;
            self.pi_approval = None;
            self.history = None;
            if self.has_conversation() || self.session_id.is_some() {
                self.new_conversation(cx);
            }
        } else {
            self.save = save;
        }
    }

    /// A save file was moved to Trash and its catalog conversations were deleted. Detach the
    /// stored row when it belonged to that save so the next persist creates a fresh row, and drop
    /// any cached history list.
    pub fn save_removed(&mut self, removed_path: &Path, was_selected: bool) {
        self.history = None;
        let removed_source = was_selected
            .then(|| self.save.as_ref().and_then(|s| s.source.clone()))
            .flatten();
        let mut stored = lock(&self.stored);
        let matches = stored
            .row
            .as_ref()
            .and_then(|row| row.source.as_deref())
            .is_some_and(|src| {
                removed_source.as_deref() == Some(src) || Path::new(src) == removed_path
            })
            || (stored.row.is_none()
                && removed_source
                    .as_deref()
                    .is_some_and(|src| Path::new(src) == removed_path));
        if matches {
            self.persist_seq += 1;
            stored.row = None;
            stored.last_written_seq = self.persist_seq;
        }
    }

    /// Start the agent now, for the panel opening: the selectors and a missing login show before
    /// the first question.
    pub fn warm_up(&mut self, cx: &mut Context<Self>) {
        if matches!(self.status, Status::Off) {
            self.start(cx);
        }
    }

    /// Run one of the agent's own sign-in methods; the agent opens the session once it is done.
    /// The login is the agent's own: Scoutr never sees a credential.
    pub fn sign_in(&mut self, method: acp::AuthMethodId, cx: &mut Context<Self>) {
        let Some(connection) = &self.connection else {
            return self.retry(cx);
        };
        self.status = match connection.authenticate(method) {
            Ok(()) => Status::Starting,
            Err(e) => Status::Failed(e.to_string()),
        };
        cx.notify();
    }

    /// Try again after a failure or a login.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.start(cx);
    }

    /// Clear the panel for a new conversation. The agent is stopped; the next question starts
    /// a new session.
    pub fn new_conversation(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.thread = Thread::new(super::SERVER_NAME);
        self.list = new_list(0);
        self.stored = Arc::default();
        self.session_id = None;
        self.agent_of_conversation = None;
        self.sent_instructions = None;
        self.notice = None;
        self.unresumed = false;
        cx.notify();
    }

    /// Open a kept conversation. The agent starts and resumes it when it can.
    pub fn open_conversation(&mut self, id: i64, cx: &mut Context<Self>) {
        let catalog = self.settings.catalog.clone();
        let task = cx.background_spawn(async move {
            Catalog::open(&catalog)
                .and_then(|c| c.conversation(id))
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(Some(conversation)) => {
                        this.stop();
                        let entries: Vec<Entry> =
                            serde_json::from_str(&conversation.entries).unwrap_or_default();
                        this.thread =
                            Thread::restore(super::SERVER_NAME, Some(conversation.title), entries);
                        this.list = new_list(this.thread.entries.len());
                        {
                            let mut prev = lock(&this.stored);
                            if prev.row.as_ref().map(|row| row.id) == Some(conversation.id) {
                                prev.last_written_seq = u64::MAX;
                            }
                        }
                        this.stored = Arc::new(Mutex::new(PersistState {
                            row: Some(StoredRow {
                                id: conversation.id,
                                source: conversation.source,
                            }),
                            last_written_seq: 0,
                        }));
                        this.session_id = conversation.session_id;
                        this.agent_of_conversation = Some(conversation.agent);
                        this.sent_instructions = conversation.instructions;
                        this.notice = None;
                        this.unresumed = false;
                        this.start(cx);
                    }
                    Ok(None) => this.notice = Some("That conversation is gone.".to_owned()),
                    Err(e) => this.notice = Some(format!("Couldn't open the conversation: {e}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// List this Career's conversations into [`ChatSession::history`].
    pub fn load_history(&mut self, cx: &mut Context<Self>) {
        let Some(save) = self.save.clone() else {
            self.history = Some(Vec::new());
            return;
        };
        let catalog = self.settings.catalog.clone();
        let task = cx.background_spawn(async move {
            Catalog::open(&catalog)
                .and_then(|c| c.conversations(&save.career))
                .unwrap_or_default()
        });
        cx.spawn(async move |this, cx| {
            let list = task.await;
            let _ = this.update(cx, |this, cx| {
                this.history = Some(list);
                cx.notify();
            });
        })
        .detach();
    }

    /// Delete a kept conversation; the open one is cleared.
    pub fn delete_conversation(&mut self, id: i64, cx: &mut Context<Self>) {
        let deleting_open = {
            let mut stored = lock(&self.stored);
            if stored.row.as_ref().map(|row| row.id) == Some(id) {
                stored.last_written_seq = u64::MAX;
                true
            } else {
                false
            }
        };
        if deleting_open {
            self.new_conversation(cx);
        }
        if let Some(history) = &mut self.history {
            history.retain(|c| c.id != id);
        }
        let catalog = self.settings.catalog.clone();
        cx.background_spawn(async move {
            let _ = Catalog::open(&catalog).and_then(|c| c.delete_conversation(id));
        })
        .detach();
        cx.notify();
    }

    /// Ask `text` with what the window shows. A `/` command expands first: Scoutr's into its
    /// question, the agent's own passed on as typed. Asking before the agent is ready queues
    /// the question. Returns `false` when the input is empty or a turn is already running.
    pub fn send(&mut self, text: &str, context: AskContext, cx: &mut Context<Self>) -> bool {
        let text = text.trim();
        if text.is_empty() || matches!(self.status, Status::Answering) {
            return false;
        }
        if self.pi_local() && !self.pi_permitted() {
            self.reload_pi(cx);
            self.notice = Some(PI_REVIEW.into());
            return false;
        }
        let question = self.expand(text);
        if self.unresumed {
            self.unresumed = false;
            self.thread = Thread::new(super::SERVER_NAME);
            self.list = new_list(0);
            self.stored = Arc::default();
            self.session_id = self
                .connection
                .as_ref()
                .and_then(|c| c.session())
                .map(|s| s.0.to_string());
            self.agent_of_conversation = Some(self.settings.chat.agent.clone());
            self.sent_instructions = (self.connection.is_some() && self.instructions.is_none())
                .then(|| self.settings.rules().instructions());
        }
        let splice = self.thread.ask(&question);
        self.splice(splice);
        self.notice = None;
        let waiting_resume = matches!(self.status, Status::Starting)
            && (self.session_id.is_some() || self.agent_of_conversation.is_some());
        match self.status {
            Status::Ready => self.prompt(question, context),
            Status::Starting => self.queued.push((question, context)),
            Status::Off | Status::Failed(_) | Status::NoLogin { .. } | Status::Answering => {
                self.queued.push((question, context));
                self.stop_keeping_queue();
                self.start(cx);
                if self.pi_local() && matches!(self.status, Status::Failed(_)) {
                    self.queued.clear();
                    self.pi_approval = None;
                }
            }
        }
        if !waiting_resume {
            self.persist(cx);
        }
        cx.notify();
        true
    }

    /// Stop the running turn.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(connection) = &self.connection {
            let _ = connection.cancel();
        }
        cx.notify();
    }

    /// Answer a permission card with one of its option ids, or `None` to refuse it.
    pub fn answer(
        &mut self,
        request: &acp::RequestId,
        option: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if let Some(connection) = &self.connection {
            let _ = connection.answer_permission(
                request,
                option.map(|o| acp::PermissionOptionId::new(o.to_owned())),
            );
        }
        if let Some(splice) = self.thread.answer(request, option) {
            self.splice(splice);
        }
        cx.notify();
    }

    /// Change the model, the effort or the speed, and remember it for this agent.
    pub fn choose(&mut self, option: &str, value: &str, cx: &mut Context<Self>) {
        let Some(connection) = &self.connection else {
            return;
        };
        match connection.set_config_option(option, value) {
            Ok(()) => {
                set_current(&mut self.config, option, value);
                cx.emit(ChatEvent::Chose {
                    agent: self.settings.chat.agent.clone(),
                    option: option.to_owned(),
                    value: value.to_owned(),
                });
            }
            Err(e) => self.notice = Some(e.to_string()),
        }
        cx.notify();
    }

    /// The `/` menu for what the user has typed so far.
    pub fn command_matches(&self, typed: &str) -> Vec<Match<'_>> {
        commands::matching(typed, &self.commands)
    }

    fn expand(&self, text: &str) -> String {
        let Some(name) = text.strip_prefix('/') else {
            return text.to_owned();
        };
        let (name, rest) = name.split_once(char::is_whitespace).unwrap_or((name, ""));
        match commands::SCOUTR_COMMANDS.iter().find(|c| c.name == name) {
            Some(command) => {
                let prompt = match self.settings.language {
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

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.pi_local() && (self.queued.is_empty() || !self.pi_permitted()) {
            // Opening the panel or retrying never starts Pi or an API-key command.
            self.queued.clear();
            self.status = Status::Off;
            self.notice = (!self.pi_permitted()).then(|| PI_REVIEW.into());
            cx.notify();
            return;
        }
        let Some(preset) = self.settings.preset() else {
            self.status = Status::Failed(match self.settings.language {
                Language::English => format!("Unknown agent {:?}.", self.settings.chat.agent),
                Language::Portuguese => {
                    format!("Agente desconhecido {:?}.", self.settings.chat.agent)
                }
            });
            return;
        };
        #[cfg(test)]
        let allow_test_preset = self.own_servers.is_some();
        #[cfg(not(test))]
        let allow_test_preset = false;
        if let Err(e) = self.settings.check_launch(preset, allow_test_preset) {
            self.status = if preset.id == "claude" {
                Status::NoLogin {
                    hint: e,
                    methods: Vec::new(),
                }
            } else {
                Status::Failed(e)
            };
            return;
        }
        if preset.needs_own_servers() {
            self.status = Status::Starting;
            self.log.clear();
            #[cfg(test)]
            let lister = self.own_servers.clone();
            let listed = cx.background_spawn(async move {
                #[cfg(test)]
                if let Some(lister) = lister {
                    return lister();
                }
                preset.list_own_servers()
            });
            self.reader = Some(cx.spawn(async move |this, cx| {
                let own = listed.await;
                let receiver = this
                    .update(cx, |this, cx| {
                        let own = match own {
                            Ok(own) => own,
                            Err(e) => {
                                this.status = Status::Failed(own_servers_error(
                                    preset,
                                    &e,
                                    this.settings.language,
                                ));
                                cx.notify();
                                return None;
                            }
                        };
                        let receiver = match this.settings.launch_with(preset, &own) {
                            Ok(launch) => this.connect(preset, launch),
                            Err(e) => {
                                this.status = Status::Failed(e);
                                None
                            }
                        };
                        cx.notify();
                        receiver
                    })
                    .ok()
                    .flatten();
                if let Some(receiver) = receiver {
                    read_events(this, receiver, cx).await;
                }
            }));
            return;
        }
        let mut launch = match self.settings.launch_with(preset, &[]) {
            Ok(launch) => launch,
            Err(e) => {
                self.status = Status::Failed(e);
                return;
            }
        };
        if self.pi_local() {
            let Some(token) = self.pi_approval.clone() else {
                return;
            };
            launch.args.push(local::FLAG.to_owned());
            launch.env.push((local::APPROVAL.to_owned(), token));
        }
        if let Some(receiver) = self.connect(preset, launch) {
            self.reader = Some(cx.spawn(async move |this, cx| {
                read_events(this, receiver, cx).await;
            }));
        }
    }

    fn connect(
        &mut self,
        preset: &'static Preset,
        launch: acp::Launch,
    ) -> Option<mpsc::UnboundedReceiver<Event>> {
        #[cfg(test)]
        {
            self.last_launch = Some(launch.clone());
            // A test never starts a real preset binary (`npx`, `agy`).
            if preset.id != super::CUSTOM.id {
                self.status = Status::Failed(format!(
                    "tests start only a custom agent, not {}",
                    preset.label
                ));
                return None;
            }
        }
        let cwd = match super::work_dir(&self.settings.data_dir) {
            Ok(cwd) => cwd,
            Err(e) => {
                self.status = Status::Failed(match self.settings.language {
                    Language::English => format!("Couldn't make the Chat's folder: {e}"),
                    Language::Portuguese => format!("Não foi possível criar a pasta do Chat: {e}"),
                });
                return None;
            }
        };
        if let Err(e) = preset.prepare_work_dir(&cwd, &self.settings.exe) {
            self.status = Status::Failed(match self.settings.language {
                Language::English => format!("Couldn't prepare the Chat's folder: {e}"),
                Language::Portuguese => format!("Não foi possível preparar a pasta do Chat: {e}"),
            });
            return None;
        }
        let env = super::HostEnv {
            saves: std::env::var("FM_SCOUTR_SAVES").ok(),
            catalog: Some(self.settings.catalog.clone()),
            bridge_addr: Some(self.settings.bridge_addr.clone()).filter(|a| !a.is_empty()),
        };
        let server = super::scoutr_server(&self.settings.exe, self.settings.policy(), &env);
        let rules = self.settings.rules().instructions();
        let mut setup = preset.session(cwd, server, Some(rules));
        let same_agent = self.agent_of_conversation.as_deref() == Some(preset.id);
        setup.resume = self
            .session_id
            .clone()
            .filter(|_| same_agent)
            .map(SessionId::new);
        let (sender, receiver) = mpsc::unbounded();
        let connection = match Connection::start(&launch, setup, move |event| {
            let _ = sender.unbounded_send(event);
        }) {
            Ok(connection) => connection,
            Err(e) => {
                self.status = Status::Failed(start_error(
                    &launch.program,
                    &e,
                    preset,
                    self.settings.language,
                ));
                return None;
            }
        };
        self.connection = Some(connection);
        self.status = Status::Starting;
        self.log.clear();
        Some(receiver)
    }

    fn stop(&mut self) {
        self.pi_approval = None;
        self.queued.clear();
        self.stop_keeping_queue();
    }

    fn stop_keeping_queue(&mut self) {
        self.reader = None;
        if let Some(connection) = self.connection.take() {
            connection.close();
        }
        self.status = Status::Off;
        self.commands.clear();
        self.config.clear();
        self.instructions = None;
    }

    fn prompt(&mut self, question: String, context: AskContext) {
        if self.pi_local() && !self.pi_permitted() {
            self.stop();
            self.notice = Some(PI_REVIEW.into());
            return;
        }
        let Some(connection) = &self.connection else {
            return;
        };
        let instructions = self.instructions.take();
        let blocks = super::prompt_blocks(instructions.as_deref(), &context, &question);
        match connection.prompt(blocks) {
            Ok(()) => {
                if let Some(instructions) = instructions {
                    self.sent_instructions = Some(instructions);
                }
                self.status = Status::Answering;
            }
            Err(e) => {
                if instructions.is_some() {
                    self.instructions = instructions;
                }
                let splice = self
                    .thread
                    .error(format!("Couldn't send the question: {e}"));
                self.splice(splice);
            }
        }
    }

    /// What the agent would have sent, for a test of the panel.
    #[cfg(test)]
    pub fn feed(&mut self, event: Event, cx: &mut Context<Self>) {
        self.handle(event, cx);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_status(&mut self, status: Status) {
        self.status = status;
    }

    fn handle(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Ready {
                session,
                system_prompt,
                resumed,
                ..
            } => {
                self.ready(*session, system_prompt, resumed, cx);
            }
            Event::AuthRequired { methods } => {
                let hint = self
                    .settings
                    .preset()
                    .map_or("", |p| p.login_hint)
                    .to_owned();
                self.status = Status::NoLogin { hint, methods };
            }
            Event::Update(update) => {
                match update.as_ref() {
                    SessionUpdate::AvailableCommandsUpdate(update) => {
                        self.commands =
                            commands::allowed_agent_commands(&update.available_commands);
                    }
                    SessionUpdate::ConfigOptionUpdate(update) => {
                        self.config = update.config_options.clone();
                    }
                    _ => {}
                }
                if let Some(splice) = self.thread.apply(&update) {
                    self.splice(splice);
                }
            }
            Event::Permission {
                request,
                params,
                tool,
            } => {
                let splice = self.thread.permission(request, &params, &tool);
                self.splice(splice);
            }
            Event::Blocked { tool_call } => {
                let splice = self.thread.blocked(&tool_call);
                self.splice(splice);
            }
            Event::TurnEnded(response) => {
                if let Some(splice) = self.thread.ended(response.as_deref()) {
                    self.splice(splice);
                }
                if matches!(self.status, Status::Answering) {
                    self.status = Status::Ready;
                }
                self.persist(cx);
                self.next_queued();
            }
            Event::Error(message) => {
                if matches!(self.status, Status::Starting) {
                    if self.pi_local() {
                        self.pi_approval = None;
                        self.queued.clear();
                    }
                    self.status = Status::Failed(message);
                } else {
                    let splice = self.thread.error(message);
                    self.splice(splice);
                }
            }
            Event::Log(line) => {
                self.log.push(line);
                if self.log.len() > 20 {
                    self.log.remove(0);
                }
            }
            Event::Exited(code) => {
                if self.pi_local() {
                    self.pi_approval = None;
                    self.queued.clear();
                }
                self.connection = None;
                if !matches!(self.status, Status::Off | Status::NoLogin { .. }) {
                    let last = self.log.last().cloned().unwrap_or_default();
                    self.status = Status::Failed(match (self.settings.language, code) {
                        (Language::English, Some(code)) => {
                            format!("The agent stopped (exit code {code}). {last}")
                        }
                        (Language::English, None) => format!("The agent stopped. {last}"),
                        (Language::Portuguese, Some(code)) => {
                            format!("O agente parou (código de saída {code}). {last}")
                        }
                        (Language::Portuguese, None) => format!("O agente parou. {last}"),
                    });
                }
                self.persist(cx);
            }
        }
    }

    fn ready(
        &mut self,
        session: acp::NewSessionResponse,
        system_prompt: bool,
        resumed: bool,
        cx: &mut Context<Self>,
    ) {
        self.status = Status::Ready;
        self.config = session.config_options.unwrap_or_default();
        let current_rules = self.settings.rules().instructions();
        let wanted_resume = self.has_conversation()
            && (self.session_id.is_some() || self.agent_of_conversation.is_some());
        if wanted_resume && !resumed {
            if self.queued.is_empty() {
                // Keep the opened conversation on screen and readable; start a fresh thread only
                // when the user asks a question.
                self.unresumed = true;
                self.notice = Some(
                    "This agent couldn't resume this conversation. It stays readable here; your \
                     next question will start a new one."
                        .to_owned(),
                );
                self.instructions = (!system_prompt).then_some(current_rules);
                self.apply_remembered_choices();
                return;
            }
            // The agent could not load it: the old conversation stays kept, and a new one starts
            // from the questions still queued.
            self.unresumed = false;
            self.notice = Some(
                "This agent couldn't resume the conversation, so a new one started.".to_owned(),
            );
            let questions: Vec<String> = self.queued.iter().map(|(q, _)| q.clone()).collect();
            self.thread = Thread::new(super::SERVER_NAME);
            self.stored = Arc::default();
            self.sent_instructions = None;
            for question in questions {
                let _ = self.thread.ask(&question);
            }
            self.list = new_list(self.thread.entries.len());
        } else {
            self.unresumed = false;
        }
        self.session_id = self
            .connection
            .as_ref()
            .and_then(|c| c.session())
            .map(|s| s.0.to_string());
        self.agent_of_conversation = Some(self.settings.chat.agent.clone());
        // Send the current rules whenever the agent did not take them as a system prompt and
        // either the session is new or the rules changed since this session last received them.
        if system_prompt {
            self.instructions = None;
            self.sent_instructions = Some(current_rules);
        } else if !resumed || self.sent_instructions.as_deref() != Some(current_rules.as_str()) {
            self.instructions = Some(current_rules);
        } else {
            self.instructions = None;
        }
        self.apply_remembered_choices();
        self.persist(cx);
        self.next_queued();
    }

    /// Put back the model, effort and speed last chosen with this agent.
    fn apply_remembered_choices(&mut self) {
        let Some(connection) = &self.connection else {
            return;
        };
        let Some(remembered) = self.settings.chat.choices.get(&self.settings.chat.agent) else {
            return;
        };
        for (option, value) in remembered {
            let Some(current) = self.config.iter().find(|o| o.id.0.as_ref() == option) else {
                continue;
            };
            if current_value(current).as_deref() == Some(value.as_str()) || !offers(current, value)
            {
                continue;
            }
            if connection.set_config_option(option, value).is_ok() {
                set_current(&mut self.config, option, value);
            }
        }
    }

    fn next_queued(&mut self) {
        if !matches!(self.status, Status::Ready) || self.queued.is_empty() {
            return;
        }
        let (question, context) = self.queued.remove(0);
        self.prompt(question, context);
    }

    fn splice(&self, splice: Splice) {
        self.list
            .splice(splice.start..splice.start + splice.removed, splice.inserted);
    }

    /// Keep the conversation in the catalog. Writes run one at a time off the window's thread,
    /// and a slower earlier snapshot is skipped if a newer one has already landed.
    fn persist(&mut self, cx: &mut Context<Self>) {
        let Some(save) = self.save.clone() else {
            return;
        };
        if self.unresumed || !self.has_conversation() {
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
            .unwrap_or_else(|| self.settings.chat.agent.clone());
        self.persist_seq += 1;
        let seq = self.persist_seq;
        let snapshot = PersistSnapshot {
            catalog: self.settings.catalog.clone(),
            career: save.career,
            source: save.source,
            agent,
            session_id: self.session_id.clone(),
            title,
            entries,
            sent_instructions: self.sent_instructions.clone(),
        };
        let stored = Arc::clone(&self.stored);
        cx.background_spawn(async move {
            if let Err(e) = write_persist_snapshot(&stored, seq, &snapshot) {
                eprintln!("[chat] couldn't keep the conversation: {e}");
            }
        })
        .detach();
    }
}

/// Write `snapshot` to the catalog if no newer sequence has already been persisted for this
/// conversation. Returns `Ok(true)` when written, `Ok(false)` when skipped as stale.
fn write_persist_snapshot(
    stored: &Mutex<PersistState>,
    seq: u64,
    snapshot: &PersistSnapshot,
) -> fm_store::Result<bool> {
    let mut state = lock(stored);
    if seq <= state.last_written_seq {
        return Ok(false);
    }
    let catalog = Catalog::open(&snapshot.catalog)?;
    let updated = if let Some(existing) = state.row.as_ref() {
        catalog.save_conversation(
            existing.id,
            snapshot.session_id.as_deref(),
            &snapshot.title,
            &snapshot.entries,
            snapshot.sent_instructions.as_deref(),
        )?
    } else {
        false
    };
    if !updated {
        let id = catalog.create_conversation(
            &snapshot.career,
            snapshot.source.as_deref(),
            &snapshot.agent,
        )?;
        state.row = Some(StoredRow {
            id,
            source: snapshot.source.clone(),
        });
        catalog.save_conversation(
            id,
            snapshot.session_id.as_deref(),
            &snapshot.title,
            &snapshot.entries,
            snapshot.sent_instructions.as_deref(),
        )?;
    }
    state.last_written_seq = seq;
    Ok(true)
}

impl Drop for ChatSession {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            connection.close();
        }
    }
}

fn new_list(count: usize) -> ListState {
    ListState::new(count, ListAlignment::Bottom, px(600.))
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The value a select option has now.
pub fn current_value(option: &SessionConfigOption) -> Option<String> {
    match &option.kind {
        SessionConfigKind::Select(select) => Some(select.current_value.0.to_string()),
        _ => None,
    }
}

/// The values a select option offers, as `(value, name)`.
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

async fn read_events(
    this: gpui::WeakEntity<ChatSession>,
    mut receiver: mpsc::UnboundedReceiver<Event>,
    cx: &mut gpui::AsyncApp,
) {
    while let Some(first) = receiver.next().await {
        let mut batch = vec![first];
        while let Ok(event) = receiver.try_recv() {
            batch.push(event);
        }
        let alive = this.update(cx, |this, cx| {
            for event in batch {
                this.handle(event, cx);
            }
            cx.notify();
        });
        if alive.is_err() {
            break;
        }
    }
}

/// Why the agent's own MCP server list could not be read, and what to check.
fn own_servers_error(preset: &Preset, error: &std::io::Error, lang: Language) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        return start_error(&super::program_name(preset.program), error, preset, lang);
    }
    match lang {
        Language::English => format!(
            "Couldn't list {}'s MCP servers, so the Chat didn't start (Codex runs its own MCP \
             servers without asking): {error}. Check that `{} {} cli mcp list --json` works in a \
             terminal and check your Codex config.",
            preset.label,
            preset.program,
            preset.args.join(" "),
        ),
        Language::Portuguese => format!(
            "Não foi possível listar os servidores MCP de {}, por isso o Chat não arrancou (o \
             Codex corre os seus próprios servidores MCP sem perguntar): {error}. Verifica se \
             `{} {} cli mcp list --json` funciona num terminal e revê a configuração do Codex.",
            preset.label,
            preset.program,
            preset.args.join(" "),
        ),
    }
}

/// Why the agent's program did not start, with what to do about it.
fn start_error(program: &str, error: &std::io::Error, preset: &Preset, lang: Language) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        match (lang, preset.id) {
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

/// The catalog path the window uses, and the folder the Chat keeps its working directory in.
pub fn data_dir(catalog: &Path) -> PathBuf {
    if cfg!(test) {
        return catalog.with_extension("chat-data");
    }
    crate::notes::data_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| catalog.parent().unwrap_or(Path::new(".")).to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_first_question_is_cut_on_a_character() {
        assert_eq!(shorten("Quem renovar?\nmais", 60), "Quem renovar?");
        let cut = shorten(&"é".repeat(80), 10);
        assert_eq!(cut.chars().count(), 10);
        assert!(cut.ends_with('…'));
    }

    fn settings(agent: &str) -> Settings {
        Settings {
            chat: ChatPreferences {
                agent: agent.to_owned(),
                ..ChatPreferences::default()
            },
            fog_of_war: true,
            language: Language::Portuguese,
            bridge_addr: String::new(),
            catalog: PathBuf::from("/tmp/catalog.sqlite"),
            data_dir: PathBuf::from("/tmp"),
            exe: PathBuf::from("/bin/true"),
        }
    }

    #[cfg(unix)]
    #[gpui::test]
    fn local_pi_requires_review_before_each_new_session(cx: &mut gpui::TestAppContext) {
        use std::{fs, os::unix::fs::PermissionsExt};
        // Isolate HOME without mutating process-global state in a parallel test.
        if std::env::var_os("SCOUTR_PI_SESSION_FIXTURE").is_none() {
            let home = super::super::pi::Temp::new().unwrap();
            let root = &home.0;
            let dir = root.join(".pi/agent");
            fs::create_dir_all(&dir).unwrap();
            let helper = root.join("unexecuted");
            fs::write(&helper, b"not an executable program").unwrap();
            fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
            let registry = dir.join("models.json");
            fs::write(&registry,serde_json::json!({"providers":{"cliproxyapi":{
                "baseUrl":"http://127.0.0.1:8123/v1","api":"openai-responses",
                "apiKey":format!("!{}",helper.display()),"models":[{"id":"demo","reasoning":true}]
            }}}).to_string()).unwrap();
            fs::set_permissions(registry, fs::Permissions::from_mode(0o600)).unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .env_clear()
                .env("HOME", root)
                .env("SCOUTR_PI_SESSION_FIXTURE", "1");
            if let Some(libs) = std::env::var_os("LD_LIBRARY_PATH") {
                child.env("LD_LIBRARY_PATH", libs);
            }
            let run = child
                .args([
                    "--exact",
                    "chat::session::tests::local_pi_requires_review_before_each_new_session",
                ])
                .output()
                .unwrap();
            assert!(
                run.status.success() && String::from_utf8_lossy(&run.stdout).contains("1 passed"),
                "{run:?}"
            );
            return;
        }
        let session = cx.new(|_| ChatSession::new(settings("pi")));
        session.update(cx, |s, cx| {
            assert!(!s.settings.chat.pi_local && s.pi_profile.is_none());
            let mut options = settings("pi");
            options.chat.pi_local = true;
            options
                .chat
                .choices
                .entry(local::CHOICES.into())
                .or_default()
                .insert("model".into(), "demo".into());
            s.set_settings(options.clone(), cx);
            s.warm_up(cx);
            let question = "synthetic prompt";
            assert!(!s.send(question, AskContext::default(), cx));
            assert!(s.last_launch.is_none() && s.queued.is_empty() && !s.has_conversation());
            let old = s.pi_selected().unwrap();
            s.approve_pi(&old, cx);
            assert!(s.pi_permitted());
            s.warm_up(cx);
            assert!(s.last_launch.is_none());
            s.new_conversation(cx);
            assert!(!s.pi_approved());
            s.approve_pi(&old, cx);
            options
                .chat
                .choices
                .get_mut(local::CHOICES)
                .unwrap()
                .insert("effort".into(), "high".into());
            s.set_settings(options, cx);
            s.approve_pi(&old, cx); // stale rendered button
            assert!(!s.pi_approved());
            s.approve_pi(&s.pi_selected().unwrap(), cx);
            s.own_servers = Some(Arc::new(|| panic!("must not list personal MCP servers")));
            assert!(s.send(question, AskContext::default(), cx));
            // connect() records the launch then deliberately fails in tests.
            let launch = s.last_launch.as_ref().unwrap();
            assert_eq!(launch.args, [super::super::pi::COMMAND, local::FLAG]);
            let (_, grant) = launch
                .env
                .iter()
                .find(|(k, _)| k == local::APPROVAL)
                .unwrap();
            assert!(!grant.contains("unexecuted"));
            assert!(s.queued.is_empty() && !s.pi_approved());
        });
    }

    #[test]
    fn the_session_is_read_only_and_proposes_when_asked() {
        let policy = settings("claude").policy();
        assert!(policy.read_only);
        assert!(policy.proposals);
        assert_eq!(policy.fog_of_war, Some(FogOfWar::On));
        let rules = settings("codex").rules().instructions();
        assert!(rules.contains("chat_propose"), "{rules}");
        assert!(rules.contains("Portuguese (Portugal)"), "{rules}");
    }

    #[test]
    fn scoutr_commands_expand_in_the_windows_language_and_agent_commands_pass() {
        let session = ChatSession::new(settings("claude"));
        assert_eq!(
            session.expand("/squad"),
            commands::SCOUTR_COMMANDS[0].prompt_pt
        );
        assert!(session.expand("/renew Quenda").ends_with("\nQuenda"));
        assert_eq!(session.expand("/compact"), "/compact");
        assert_eq!(session.expand("olá"), "olá");
    }

    #[test]
    fn the_api_key_login_needs_the_variable_and_never_reads_it_into_the_launch() {
        let mut s = settings("claude");
        s.chat.claude_login = ClaudeLogin::ApiKey;
        let preset = s.preset().unwrap();
        // The launch never carries the key: either it fails for want of it, or the agent finds
        // it in the environment it inherits.
        assert!(
            preset
                .launch(&[])
                .env
                .iter()
                .all(|(k, _)| k != CLAUDE_API_KEY_ENV)
        );
        if std::env::var_os(CLAUDE_API_KEY_ENV).is_none_or(|k| k.is_empty()) {
            assert!(s.launch(preset).unwrap_err().contains(CLAUDE_API_KEY_ENV));
        }
        // With the API key the agent inherits it; with the subscription it never sees one.
        assert!(
            s.with_claude_login(preset, preset.launch(&[]))
                .unset
                .is_empty()
        );
        s.chat.claude_login = ClaudeLogin::Subscription;
        let subscription = s.with_claude_login(preset, preset.launch(&[]));
        assert_eq!(subscription.unset, [CLAUDE_API_KEY_ENV]);
    }

    #[test]
    fn a_custom_agent_is_unfenced_and_an_unknown_one_has_no_preset() {
        let mut s = settings("custom");
        s.chat.custom_command = "my-agent --acp".to_owned();
        assert!(ChatSession::new(s.clone()).unfenced());
        assert_eq!(s.launch(s.preset().unwrap()).unwrap().program, "my-agent");
        assert!(settings("nope").preset().is_none());
        assert!(!ChatSession::new(settings("claude")).unfenced());
    }

    #[gpui::test]
    fn codex_lists_its_own_servers_off_the_main_thread_while_starting(
        cx: &mut gpui::TestAppContext,
    ) {
        use std::sync::atomic::{AtomicBool, Ordering};
        let called = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&called);
        let session = cx.new(|_| {
            let mut s = ChatSession::new(settings("codex"));
            s.own_servers = Some(Arc::new(move || {
                flag.store(true, Ordering::SeqCst);
                Ok(vec![super::super::OwnServer {
                    name: "node_repl".to_owned(),
                    transport: ("command", "/bin/node_repl".to_owned()),
                }])
            }));
            s
        });
        session.update(cx, |s, cx| s.warm_up(cx));
        // The listing has not blocked the main thread; the session is already Starting.
        assert!(!called.load(Ordering::SeqCst));
        assert_eq!(
            session.read_with(cx, |s, _| s.status().clone()),
            Status::Starting
        );
        cx.run_until_parked();
        assert!(called.load(Ordering::SeqCst));
        let launch = session
            .read_with(cx, |s, _| s.last_launch.clone())
            .expect("launch reached connect");
        let (_, raw) = launch
            .env
            .iter()
            .find(|(k, _)| k == "CODEX_CONFIG")
            .expect("CODEX_CONFIG");
        let config: serde_json::Value = serde_json::from_str(raw).unwrap();
        assert_eq!(config["mcp_servers"]["node_repl"]["enabled"], false);
    }

    #[gpui::test]
    fn stopping_while_listing_servers_drops_the_pending_start(cx: &mut gpui::TestAppContext) {
        let session = cx.new(|_| {
            let mut s = ChatSession::new(settings("codex"));
            s.own_servers = Some(Arc::new(|| Ok(Vec::new())));
            s
        });
        session.update(cx, |s, cx| {
            s.warm_up(cx);
            assert_eq!(*s.status(), Status::Starting);
            s.stop();
        });
        cx.run_until_parked();
        assert_eq!(
            session.read_with(cx, |s, _| s.status().clone()),
            Status::Off
        );
        assert!(
            session
                .read_with(cx, |s, _| s.last_launch.clone())
                .is_none()
        );
    }

    #[gpui::test]
    fn codex_fails_closed_when_listing_its_own_servers_errors(cx: &mut gpui::TestAppContext) {
        let session = cx.new(|_| {
            let mut s = ChatSession::new(settings("codex"));
            s.own_servers = Some(Arc::new(|| {
                Err(std::io::Error::other("broken codex config"))
            }));
            s
        });
        session.update(cx, |s, cx| s.warm_up(cx));
        cx.run_until_parked();
        let status = session.read_with(cx, |s, _| s.status().clone());
        match status {
            Status::Failed(message) => {
                assert!(message.contains("broken codex config"), "{message}");
                assert!(message.contains("servidores MCP"), "{message}");
                assert!(message.contains("cli mcp list --json"), "{message}");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
        // English setting produces the English message too.
        let mut en = settings("codex");
        en.language = Language::English;
        let en_msg = own_servers_error(
            en.preset().unwrap(),
            &std::io::Error::other("broken codex config"),
            Language::English,
        );
        assert!(en_msg.contains("MCP servers"), "{en_msg}");
        assert!(en_msg.contains("cli mcp list --json"), "{en_msg}");
        assert!(
            session
                .read_with(cx, |s, _| s.last_launch.clone())
                .is_none(),
            "Codex must not launch when its own MCP servers could not be listed"
        );

        // Missing `npx` explains what to install.
        let missing = cx.new(|_| {
            let mut s = ChatSession::new(settings("codex"));
            s.own_servers = Some(Arc::new(|| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "no such file",
                ))
            }));
            s
        });
        missing.update(cx, |s, cx| s.warm_up(cx));
        cx.run_until_parked();
        match missing.read_with(cx, |s, _| s.status().clone()) {
            Status::Failed(message) => {
                assert!(message.contains("Node.js"), "{message}");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
        assert!(
            missing
                .read_with(cx, |s, _| s.last_launch.clone())
                .is_none()
        );
    }

    fn temp_catalog(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "fm-scoutr-session-{name}-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    fn ready_event(session_id: &str, system_prompt: bool, resumed: bool) -> Event {
        Event::Ready {
            agent: Box::new(acp::InitializeResponse::new(acp::PROTOCOL)),
            session: Box::new(acp::NewSessionResponse::new(SessionId::new(
                session_id.to_owned(),
            ))),
            system_prompt,
            resumed,
        }
    }

    #[gpui::test]
    fn opening_an_unresumable_conversation_keeps_it_readable_until_the_next_question(
        cx: &mut gpui::TestAppContext,
    ) {
        let catalog_path = temp_catalog("unresumed");
        let original_entries = vec![
            Entry::Question {
                text: "Quem renovar?".to_owned(),
            },
            Entry::Answer {
                text: "Quenda.".to_owned(),
            },
        ];
        let conv_id = {
            let catalog = Catalog::open(&catalog_path).unwrap();
            let id = catalog
                .create_conversation("Benfica", Some("/saves/a.fm"), "claude")
                .unwrap();
            catalog
                .save_conversation(
                    id,
                    Some("old-claude"),
                    "Quem renovar?",
                    &serde_json::to_string(&original_entries).unwrap(),
                    None,
                )
                .unwrap();
            id
        };

        let mut s = settings("custom");
        s.chat.custom_command = "/nonexistent/scoutr-test-agent".to_owned();
        s.catalog = catalog_path.clone();
        let session = cx.new(|_| ChatSession::new(s));
        session.update(cx, |s, cx| {
            s.set_save(
                Some(Save {
                    career: "Benfica".to_owned(),
                    source: Some("/saves/a.fm".to_owned()),
                }),
                cx,
            );
            s.open_conversation(conv_id, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            session.read_with(cx, |s, _| s.thread.entries.clone()),
            original_entries
        );

        // The agent starts a fresh session (could not resume the Claude conversation).
        session.update(cx, |s, cx| {
            s.feed(ready_event("fresh-1", false, false), cx);
        });
        cx.run_until_parked();

        // The opened conversation stays on screen and readable, with a notice.
        assert_eq!(
            session.read_with(cx, |s, _| s.thread.entries.clone()),
            original_entries
        );
        assert!(session.read_with(cx, |s, _| s.notice.is_some()));

        // The stored conversation in the catalog was not overwritten.
        let stored = Catalog::open(&catalog_path)
            .unwrap()
            .conversation(conv_id)
            .unwrap()
            .unwrap();
        assert_eq!(stored.agent, "claude");
        assert_eq!(stored.session_id.as_deref(), Some("old-claude"));

        // Sending a new question now starts a fresh thread and leaves the old row intact.
        session.update(cx, |s, cx| {
            s.send("E o meio-campo?", AskContext::default(), cx);
        });
        cx.run_until_parked();
        assert_eq!(
            session.read_with(cx, |s, _| s.thread.entries.clone()),
            vec![Entry::Question {
                text: "E o meio-campo?".to_owned(),
            }]
        );
        let catalog = Catalog::open(&catalog_path).unwrap();
        let all = catalog.conversations("Benfica").unwrap();
        assert_eq!(all.len(), 2, "{all:?}");
        let old = catalog.conversation(conv_id).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<Entry>>(&old.entries).unwrap(),
            original_entries
        );
        let _ = std::fs::remove_file(&catalog_path);
    }

    #[gpui::test]
    fn an_unresumable_conversation_with_a_queued_question_starts_a_new_thread(
        cx: &mut gpui::TestAppContext,
    ) {
        let catalog_path = temp_catalog("unresumed-queued");
        let original_entries = vec![Entry::Question {
            text: "Antiga".to_owned(),
        }];
        let conv_id = {
            let catalog = Catalog::open(&catalog_path).unwrap();
            let id = catalog
                .create_conversation("Benfica", Some("/saves/a.fm"), "claude")
                .unwrap();
            catalog
                .save_conversation(
                    id,
                    Some("old-claude"),
                    "Antiga",
                    &serde_json::to_string(&original_entries).unwrap(),
                    None,
                )
                .unwrap();
            id
        };

        let mut s = settings("custom");
        s.chat.custom_command = "/nonexistent/scoutr-test-agent".to_owned();
        s.catalog = catalog_path.clone();
        let session = cx.new(|_| ChatSession::new(s));
        session.update(cx, |s, cx| {
            s.set_save(
                Some(Save {
                    career: "Benfica".to_owned(),
                    source: Some("/saves/a.fm".to_owned()),
                }),
                cx,
            );
            s.open_conversation(conv_id, cx);
        });
        cx.run_until_parked();

        // Simulate the agent still starting when the user queues a question, then arriving fresh.
        session.update(cx, |s, cx| {
            s.status = Status::Starting;
            s.send("Nova", AskContext::default(), cx);
            s.feed(ready_event("fresh-2", false, false), cx);
        });
        cx.run_until_parked();

        assert_eq!(
            session.read_with(cx, |s, _| s.thread.entries.clone()),
            vec![Entry::Question {
                text: "Nova".to_owned(),
            }]
        );
        assert!(session.read_with(cx, |s, _| s.notice.is_some()));
        let catalog = Catalog::open(&catalog_path).unwrap();
        assert_eq!(catalog.conversations("Benfica").unwrap().len(), 2);
        let old = catalog.conversation(conv_id).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<Entry>>(&old.entries).unwrap(),
            original_entries
        );
        let _ = std::fs::remove_file(&catalog_path);
    }

    #[gpui::test]
    fn a_conversation_keeps_saving_after_its_original_save_is_removed(
        cx: &mut gpui::TestAppContext,
    ) {
        let catalog_path = temp_catalog("removed-save");
        let mut s = settings("custom");
        s.chat.custom_command = "/nonexistent/scoutr-test-agent".to_owned();
        s.catalog = catalog_path.clone();
        let session = cx.new(|_| ChatSession::new(s));

        session.update(cx, |s, cx| {
            s.set_save(
                Some(Save {
                    career: "Benfica".to_owned(),
                    source: Some("/saves/a.fm".to_owned()),
                }),
                cx,
            );
            s.send("Primeira pergunta", AskContext::default(), cx);
        });
        cx.run_until_parked();
        assert_eq!(
            Catalog::open(&catalog_path)
                .unwrap()
                .conversations("Benfica")
                .unwrap()
                .len(),
            1
        );

        // Removing `/saves/a.fm` deletes its catalog rows while another save of the same career
        // becomes active and the conversation stays open in the panel.
        assert_eq!(
            Catalog::open(&catalog_path)
                .unwrap()
                .delete_conversations_for_source("/saves/a.fm")
                .unwrap(),
            1
        );
        session.update(cx, |s, cx| {
            s.set_save(
                Some(Save {
                    career: "Benfica".to_owned(),
                    source: Some("/saves/b.fm".to_owned()),
                }),
                cx,
            );
            s.send("Segunda pergunta", AskContext::default(), cx);
        });
        cx.run_until_parked();

        let catalog = Catalog::open(&catalog_path).unwrap();
        let kept = catalog.conversations("Benfica").unwrap();
        assert_eq!(
            kept.len(),
            1,
            "the conversation must be saved under a new row"
        );
        assert_eq!(kept[0].source.as_deref(), Some("/saves/b.fm"));
        let full = catalog.conversation(kept[0].id).unwrap().unwrap();
        let entries: Vec<Entry> = serde_json::from_str(&full.entries).unwrap();
        assert_eq!(
            entries,
            vec![
                Entry::Question {
                    text: "Primeira pergunta".to_owned(),
                },
                Entry::Question {
                    text: "Segunda pergunta".to_owned(),
                },
            ]
        );
        let _ = std::fs::remove_file(&catalog_path);
    }

    #[gpui::test]
    fn resuming_after_rules_change_sends_the_updated_instructions(cx: &mut gpui::TestAppContext) {
        let catalog_path = temp_catalog("rules-change");
        let mut s = settings("custom");
        s.chat.custom_command = "/nonexistent/scoutr-test-agent".to_owned();
        s.catalog = catalog_path.clone();
        s.fog_of_war = true;
        let session = cx.new(|_| ChatSession::new(s.clone()));

        session.update(cx, |s, cx| {
            s.set_save(
                Some(Save {
                    career: "Benfica".to_owned(),
                    source: Some("/saves/a.fm".to_owned()),
                }),
                cx,
            );
            s.feed(ready_event("s-1", false, false), cx);
        });
        assert!(
            session
                .read_with(cx, |s, _| s.instructions.clone())
                .is_some_and(|i| i.contains("Fog of war is on"))
        );

        // Toggle Fog of War off in Settings: set_settings stops the agent while keeping the
        // conversation, and the restarted agent resumes the same session without systemPrompt.
        let mut updated = s.clone();
        updated.fog_of_war = false;
        session.update(cx, |s, cx| {
            s.set_settings(updated.clone(), cx);
            s.feed(ready_event("s-1", false, true), cx);
        });
        let after = session.read_with(cx, |s, _| s.instructions.clone());
        assert!(
            after
                .as_deref()
                .is_some_and(|i| i.contains("Fog of war is off")),
            "expected updated instructions on resume, got {after:?}"
        );

        // Once the session has received those rules (e.g. via systemPrompt or a prompt), resuming
        // again with the same rules does not resend them — even across a catalog reopen.
        session.update(cx, |s, cx| {
            s.feed(ready_event("s-1", true, true), cx);
            s.send("Pergunta", AskContext::default(), cx);
        });
        cx.run_until_parked();
        let kept = Catalog::open(&catalog_path)
            .unwrap()
            .conversations("Benfica")
            .unwrap();
        assert_eq!(kept.len(), 1);
        let conv_id = kept[0].id;

        let same_rules = cx.new(|_| ChatSession::new(updated.clone()));
        same_rules.update(cx, |s, cx| {
            s.open_conversation(conv_id, cx);
        });
        cx.run_until_parked();
        same_rules.update(cx, |s, cx| {
            s.feed(ready_event("s-1", false, true), cx);
        });
        assert_eq!(
            same_rules.read_with(cx, |s, _| s.instructions.clone()),
            None
        );

        // Opening the same stored conversation after changing the language resends the new rules.
        let mut english = updated;
        english.language = Language::English;
        let changed_rules = cx.new(|_| ChatSession::new(english));
        changed_rules.update(cx, |s, cx| {
            s.open_conversation(conv_id, cx);
        });
        cx.run_until_parked();
        changed_rules.update(cx, |s, cx| {
            s.feed(ready_event("s-1", false, true), cx);
        });
        assert!(
            changed_rules
                .read_with(cx, |s, _| s.instructions.clone())
                .is_some_and(|i| i.contains("answer in English."))
        );
        let _ = std::fs::remove_file(&catalog_path);
    }

    #[gpui::test]
    fn initial_save_selection_does_not_stop_a_warm_up_in_progress(cx: &mut gpui::TestAppContext) {
        let session = cx.new(|_| {
            let mut s = ChatSession::new(settings("codex"));
            s.own_servers = Some(Arc::new(|| Ok(Vec::new())));
            s
        });
        session.update(cx, |s, cx| {
            s.warm_up(cx);
            assert_eq!(*s.status(), Status::Starting);
            s.set_save(
                Some(Save {
                    career: "Benfica".to_owned(),
                    source: Some("/saves/a.fm".to_owned()),
                }),
                cx,
            );
            assert_eq!(*s.status(), Status::Starting);
        });
        cx.run_until_parked();
        assert!(session.read_with(cx, |s, _| s.last_launch.is_some()));
    }

    #[test]
    fn an_older_persist_snapshot_cannot_overwrite_a_newer_one() {
        let catalog_path = temp_catalog("ordered-persist");
        let stored = Mutex::new(PersistState::default());

        let q1 = vec![Entry::Question {
            text: "Primeira pergunta".to_owned(),
        }];
        let q1_a1 = vec![
            Entry::Question {
                text: "Primeira pergunta".to_owned(),
            },
            Entry::Answer {
                text: "Resposta".to_owned(),
            },
        ];
        let q1_a1_q2 = vec![
            Entry::Question {
                text: "Primeira pergunta".to_owned(),
            },
            Entry::Answer {
                text: "Resposta".to_owned(),
            },
            Entry::Question {
                text: "Segunda pergunta".to_owned(),
            },
        ];

        let snapshot = |session_id: Option<&str>, title: &str, entries: &[Entry]| PersistSnapshot {
            catalog: catalog_path.clone(),
            career: "Benfica".to_owned(),
            source: Some("/saves/a.fm".to_owned()),
            agent: "claude".to_owned(),
            session_id: session_id.map(str::to_owned),
            title: title.to_owned(),
            entries: serde_json::to_string(entries).unwrap(),
            sent_instructions: None,
        };

        let older = snapshot(None, "Primeira pergunta", &q1);
        let newer = snapshot(Some("sess-1"), "Plantel", &q1_a1);
        let newest = snapshot(Some("sess-1"), "Plantel", &q1_a1_q2);

        // Newer snapshot (seq 2) lands before the earlier snapshot (seq 1).
        assert!(write_persist_snapshot(&stored, 2, &newer).unwrap());
        assert!(!write_persist_snapshot(&stored, 1, &older).unwrap());

        let catalog = Catalog::open(&catalog_path).unwrap();
        let rows = catalog.conversations("Benfica").unwrap();
        assert_eq!(rows.len(), 1);
        let kept = catalog.conversation(rows[0].id).unwrap().unwrap();
        assert_eq!(kept.session_id.as_deref(), Some("sess-1"));
        assert_eq!(kept.title, "Plantel");
        assert_eq!(
            serde_json::from_str::<Vec<Entry>>(&kept.entries).unwrap(),
            q1_a1
        );

        // A later snapshot (seq 3) still updates the same catalog row cleanly.
        assert!(write_persist_snapshot(&stored, 3, &newest).unwrap());
        let rows = catalog.conversations("Benfica").unwrap();
        assert_eq!(rows.len(), 1);
        let kept = catalog.conversation(rows[0].id).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<Entry>>(&kept.entries).unwrap(),
            q1_a1_q2
        );

        let _ = std::fs::remove_file(&catalog_path);
    }

    #[gpui::test]
    fn save_removed_skips_stale_in_flight_persist(cx: &mut gpui::TestAppContext) {
        let catalog_path = temp_catalog("save-removed-stale");
        let mut s = settings("custom");
        s.chat.custom_command = "/nonexistent/scoutr-test-agent".to_owned();
        s.catalog = catalog_path.clone();
        let session = cx.new(|_| ChatSession::new(s));

        let (stored_handle, stale_seq) = session.update(cx, |s, cx| {
            s.set_save(
                Some(Save {
                    career: "Benfica".to_owned(),
                    source: Some("/saves/a.fm".to_owned()),
                }),
                cx,
            );
            s.persist_seq += 1;
            let seq = s.persist_seq;
            let stored = Arc::clone(&s.stored);
            // Save is trashed before the queued snapshot gets a chance to write.
            s.save_removed(Path::new("/saves/a.fm"), true);
            (stored, seq)
        });

        let stale = PersistSnapshot {
            catalog: catalog_path.clone(),
            career: "Benfica".to_owned(),
            source: Some("/saves/a.fm".to_owned()),
            agent: "custom".to_owned(),
            session_id: None,
            title: "Stale".to_owned(),
            entries: serde_json::to_string(&[Entry::Question {
                text: "Stale".to_owned(),
            }])
            .unwrap(),
            sent_instructions: None,
        };
        assert!(!write_persist_snapshot(&stored_handle, stale_seq, &stale).unwrap());
        assert!(
            Catalog::open(&catalog_path)
                .unwrap()
                .conversations("Benfica")
                .unwrap()
                .is_empty()
        );
        let _ = std::fs::remove_file(&catalog_path);
    }
}
