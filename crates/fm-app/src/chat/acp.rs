//! The client side of the Agent Client Protocol (ACP) over a child's stdio.
//!
//! ACP is JSON-RPC 2.0, one compact object per line, in both directions: the window asks the
//! chat agent to start a session and run prompts, and the agent asks the window for permission
//! and streams `session/update` notifications back. This module speaks only the subset the Chat
//! needs. It advertises no file system, terminal or terminal-auth capability, so the agent must
//! not call those, and any request it does make outside the subset gets a JSON-RPC error rather
//! than silence, which would leave it waiting.
//!
//! Nothing here knows about GPUI. Events go to a sink closure, which the window turns into
//! worker messages.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Value, json};

/// The ACP major version this client speaks.
pub const PROTOCOL_VERSION: u64 = 1;
/// JSON-RPC error code an agent returns from `session/new` until the user has logged in.
pub const AUTH_REQUIRED: i64 = -32000;
const METHOD_NOT_FOUND: i64 = -32601;

/// A program that speaks ACP on its stdio, and how to start it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
}

/// One stdio MCP server the agent should connect to for this session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    /// An absolute path: the agent runs it without a shell.
    pub command: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl McpServer {
    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "command": self.command,
            "args": self.args,
            "env": self.env.iter().map(|(name, value)| json!({"name": name, "value": value})).collect::<Vec<_>>(),
        })
    }
}

/// Which stream a piece of agent text belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Message,
    Thought,
}

/// One choice the agent offers when it asks for permission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionOption {
    pub id: String,
    pub name: String,
    /// `allow_once`, `allow_always`, `reject_once` or `reject_always`.
    pub kind: String,
}

/// A login method the agent advertises.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

/// What the agent said or did, in the order it arrived.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The session exists; prompts can be sent.
    Ready {
        session: String,
        agent: Option<String>,
    },
    /// The agent wants a login first. The methods are the ones it advertised.
    AuthRequired {
        methods: Vec<AuthMethod>,
    },
    Text {
        kind: TextKind,
        text: String,
    },
    ToolCall {
        id: String,
        title: String,
        status: String,
    },
    /// A change to a tool call. Absent fields keep their previous values.
    ToolCallUpdate {
        id: String,
        title: Option<String>,
        status: Option<String>,
    },
    /// The agent's plan, replaced as a whole on every update: `(content, status)`.
    Plan(Vec<(String, String)>),
    /// The agent waits for [`Connection::answer_permission`] with this `request`.
    Permission {
        request: Value,
        title: String,
        options: Vec<PermissionOption>,
    },
    /// The prompt turn is over: `end_turn`, `max_tokens`, `max_turn_requests`, `refusal` or
    /// `cancelled`.
    TurnEnded {
        stop_reason: String,
    },
    /// A request failed, or the agent sent something this client could not read.
    Error(String),
    /// A line the agent wrote to stderr.
    Log(String),
    /// The process ended; no more events follow.
    Exited(Option<i32>),
}

/// What a request in flight was for, so its response can be routed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Initialize,
    NewSession,
    Prompt,
    Authenticate,
}

struct Shared {
    stdin: Mutex<Option<ChildStdin>>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, Pending>>,
    permissions: Mutex<HashSet<String>>,
    session: Mutex<Option<String>>,
    cwd: PathBuf,
    servers: Vec<McpServer>,
    auth_methods: Mutex<Vec<AuthMethod>>,
    agent_name: Mutex<Option<String>>,
    sink: Box<dyn Fn(Event) + Send + Sync>,
}

impl Shared {
    fn write(&self, message: &Value) -> io::Result<()> {
        let mut stdin = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
        let stdin = stdin
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "the agent has exited"))?;
        let mut line = message.to_string();
        line.push('\n');
        stdin.write_all(line.as_bytes())?;
        stdin.flush()
    }

    fn request(&self, kind: Pending, method: &str, params: Value) -> io::Result<()> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, kind);
        let sent =
            self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        if sent.is_err() {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
        }
        sent
    }

    fn notify(&self, method: &str, params: Value) -> io::Result<()> {
        self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    fn reply(&self, id: &Value, result: Value) -> io::Result<()> {
        self.write(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn reply_error(&self, id: &Value, code: i64, message: &str) -> io::Result<()> {
        self.write(
            &json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        )
    }

    fn emit(&self, event: Event) {
        (self.sink)(event);
    }

    fn new_session(&self) -> io::Result<()> {
        self.request(
            Pending::NewSession,
            "session/new",
            json!({
                "cwd": self.cwd,
                "mcpServers": self.servers.iter().map(McpServer::to_json).collect::<Vec<_>>(),
            }),
        )
    }

    /// Route one line from the agent's stdout.
    fn handle_line(&self, line: &str) {
        let message: Value = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(error) => {
                self.emit(Event::Error(format!(
                    "unreadable message from the agent: {error}"
                )));
                return;
            }
        };
        let method = message.get("method").and_then(Value::as_str);
        let id = message.get("id").filter(|id| !id.is_null());
        match (method, id) {
            (Some(method), Some(id)) => self.handle_request(method, id, &message["params"]),
            (Some(method), None) => self.handle_notification(method, &message["params"]),
            (None, Some(id)) => self.handle_response(id, &message),
            (None, None) => self.emit(Event::Error("a message with no method and no id".into())),
        }
    }

    fn handle_request(&self, method: &str, id: &Value, params: &Value) {
        let answered = match method {
            "session/request_permission" => {
                let key = id.to_string();
                self.permissions
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(key);
                self.emit(permission_event(id, params));
                Ok(())
            }
            _ => self.reply_error(
                id,
                METHOD_NOT_FOUND,
                &format!("{method} is not supported by Scoutr"),
            ),
        };
        if let Err(error) = answered {
            self.emit(Event::Error(format!("could not answer {method}: {error}")));
        }
    }

    fn handle_notification(&self, method: &str, params: &Value) {
        if method == "session/update"
            && let Some(event) = update_event(&params["update"])
        {
            self.emit(event);
        }
    }

    fn handle_response(&self, id: &Value, message: &Value) {
        let Some(kind) = id.as_u64().and_then(|id| {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id)
        }) else {
            return;
        };
        if let Some(error) = message.get("error") {
            let code = error["code"].as_i64().unwrap_or_default();
            let text = error["message"].as_str().unwrap_or("no message").to_owned();
            if code == AUTH_REQUIRED && matches!(kind, Pending::NewSession | Pending::Prompt) {
                let methods = self
                    .auth_methods
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                self.emit(Event::AuthRequired { methods });
            } else {
                self.emit(Event::Error(text));
            }
            if kind == Pending::Prompt {
                self.emit(Event::TurnEnded {
                    stop_reason: "error".into(),
                });
            }
            return;
        }
        let result = &message["result"];
        let next = match kind {
            Pending::Initialize => {
                *self.auth_methods.lock().unwrap_or_else(|e| e.into_inner()) = auth_methods(result);
                let info = &result["agentInfo"];
                *self.agent_name.lock().unwrap_or_else(|e| e.into_inner()) = info["title"]
                    .as_str()
                    .or_else(|| info["name"].as_str())
                    .map(str::to_owned);
                self.new_session()
            }
            Pending::Authenticate => self.new_session(),
            Pending::NewSession => {
                match result["sessionId"].as_str() {
                    Some(session) => {
                        *self.session.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(session.to_owned());
                        let agent = self
                            .agent_name
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        self.emit(Event::Ready {
                            session: session.to_owned(),
                            agent,
                        });
                    }
                    None => self.emit(Event::Error("session/new returned no sessionId".into())),
                }
                Ok(())
            }
            Pending::Prompt => {
                self.emit(Event::TurnEnded {
                    stop_reason: result["stopReason"]
                        .as_str()
                        .unwrap_or("end_turn")
                        .to_owned(),
                });
                Ok(())
            }
        };
        if let Err(error) = next {
            self.emit(Event::Error(error.to_string()));
        }
    }
}

fn auth_methods(initialize: &Value) -> Vec<AuthMethod> {
    initialize["authMethods"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|method| method["type"].as_str().is_none_or(|kind| kind == "agent"))
        .filter_map(|method| {
            Some(AuthMethod {
                id: method["id"].as_str()?.to_owned(),
                name: method["name"].as_str().unwrap_or("Log in").to_owned(),
                description: method["description"].as_str().map(str::to_owned),
            })
        })
        .collect()
}

fn permission_event(id: &Value, params: &Value) -> Event {
    let tool = &params["toolCall"];
    let title = tool["title"]
        .as_str()
        .or_else(|| tool["toolCallId"].as_str())
        .unwrap_or("a tool call")
        .to_owned();
    let options = params["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|option| {
            Some(PermissionOption {
                id: option["optionId"].as_str()?.to_owned(),
                name: option["name"].as_str().unwrap_or_default().to_owned(),
                kind: option["kind"].as_str().unwrap_or_default().to_owned(),
            })
        })
        .collect();
    Event::Permission {
        request: id.clone(),
        title,
        options,
    }
}

/// The text of a content block, if it is a text block.
fn block_text(block: &Value) -> Option<String> {
    (block["type"] == "text")
        .then(|| block["text"].as_str())
        .flatten()
        .map(str::to_owned)
}

/// Turn one `session/update` payload into an event. Variants the Chat does not show yet
/// (commands, modes, usage, user echoes) are dropped.
fn update_event(update: &Value) -> Option<Event> {
    let text = |kind| block_text(&update["content"]).map(|text| Event::Text { kind, text });
    match update["sessionUpdate"].as_str()? {
        "agent_message_chunk" => text(TextKind::Message),
        "agent_thought_chunk" => text(TextKind::Thought),
        "tool_call" => Some(Event::ToolCall {
            id: update["toolCallId"].as_str()?.to_owned(),
            title: update["title"].as_str().unwrap_or_default().to_owned(),
            status: update["status"].as_str().unwrap_or("pending").to_owned(),
        }),
        "tool_call_update" => Some(Event::ToolCallUpdate {
            id: update["toolCallId"].as_str()?.to_owned(),
            title: update["title"].as_str().map(str::to_owned),
            status: update["status"].as_str().map(str::to_owned),
        }),
        "plan" => Some(Event::Plan(
            update["entries"]
                .as_array()?
                .iter()
                .map(|entry| {
                    (
                        entry["content"].as_str().unwrap_or_default().to_owned(),
                        entry["status"].as_str().unwrap_or("pending").to_owned(),
                    )
                })
                .collect(),
        )),
        _ => None,
    }
}

/// A running chat agent and its one session.
pub struct Connection {
    shared: Arc<Shared>,
    /// `None` once [`Connection::close`] has reaped it, so the group is signalled only once.
    child: Mutex<Option<Child>>,
}

impl Connection {
    /// Start the agent in `cwd`, then initialize it and open a session that uses `servers`.
    /// Everything after the spawn arrives through `sink`, beginning with [`Event::Ready`] or
    /// [`Event::AuthRequired`].
    pub fn start(
        launch: &Launch,
        cwd: &Path,
        servers: Vec<McpServer>,
        sink: impl Fn(Event) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Its own process group, so closing the Chat also ends what `npx` started under it.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn()?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let shared = Arc::new(Shared {
            stdin: Mutex::new(child.stdin.take()),
            next_id: AtomicU64::new(0),
            pending: Mutex::default(),
            permissions: Mutex::default(),
            session: Mutex::default(),
            cwd: cwd.to_path_buf(),
            servers,
            auth_methods: Mutex::default(),
            agent_name: Mutex::default(),
            sink: Box::new(sink),
        });
        spawn_stderr(stderr, Arc::clone(&shared));
        spawn_reader(stdout, Arc::clone(&shared));
        shared.request(
            Pending::Initialize,
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "clientCapabilities": {
                    "fs": {"readTextFile": false, "writeTextFile": false},
                    "terminal": false,
                },
                "clientInfo": {
                    "name": "fm-scoutr",
                    "title": "Scoutr",
                    "version": env!("CARGO_PKG_VERSION"),
                },
            }),
        )?;
        Ok(Self {
            shared,
            child: Mutex::new(Some(child)),
        })
    }

    pub fn session(&self) -> Option<String> {
        self.shared
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Run the agent's own login method, then open the session again.
    pub fn authenticate(&self, method: &str) -> io::Result<()> {
        self.shared.request(
            Pending::Authenticate,
            "authenticate",
            json!({"methodId": method}),
        )
    }

    /// Send one user turn. `blocks` are ACP content blocks; plain text and `resource` blocks are
    /// the ones every agent accepts.
    pub fn prompt(&self, blocks: Vec<Value>) -> io::Result<()> {
        let session = self.session().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotConnected, "the session has not started")
        })?;
        self.shared.request(
            Pending::Prompt,
            "session/prompt",
            json!({"sessionId": session, "prompt": blocks}),
        )
    }

    /// Stop the current turn. Every permission request still waiting is answered `cancelled`, as
    /// the protocol requires.
    pub fn cancel(&self) -> io::Result<()> {
        let Some(session) = self.session() else {
            return Ok(());
        };
        self.shared
            .notify("session/cancel", json!({"sessionId": session}))?;
        let waiting: Vec<String> = self
            .shared
            .permissions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .collect();
        for key in waiting {
            if let Ok(id) = serde_json::from_str::<Value>(&key) {
                self.shared
                    .reply(&id, json!({"outcome": {"outcome": "cancelled"}}))?;
            }
        }
        Ok(())
    }

    /// Answer a [`Event::Permission`] with one of its option ids, or `None` to cancel it.
    pub fn answer_permission(&self, request: &Value, option: Option<&str>) -> io::Result<()> {
        let waiting = self
            .shared
            .permissions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&request.to_string());
        if !waiting {
            return Ok(());
        }
        let outcome = match option {
            Some(option) => json!({"outcome": "selected", "optionId": option}),
            None => json!({"outcome": "cancelled"}),
        };
        self.shared.reply(request, json!({"outcome": outcome}))
    }

    /// End the agent and everything it started.
    pub fn close(&self) {
        drop(
            self.shared
                .stdin
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
        );
        let Some(mut child) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        #[cfg(unix)]
        if let Ok(pid) = i32::try_from(child.id()) {
            // SAFETY: `kill` has no memory effects; a negative pid names the group `start` made.
            unsafe {
                libc::kill(-pid, libc::SIGTERM);
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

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
        shared
            .stdin
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(sink: impl Fn(Event) + Send + Sync + 'static) -> Shared {
        Shared {
            stdin: Mutex::new(None),
            next_id: AtomicU64::new(0),
            pending: Mutex::default(),
            permissions: Mutex::default(),
            session: Mutex::default(),
            cwd: PathBuf::from("/tmp"),
            servers: Vec::new(),
            auth_methods: Mutex::default(),
            agent_name: Mutex::default(),
            sink: Box::new(sink),
        }
    }

    fn collect() -> (Shared, Arc<Mutex<Vec<Event>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        (
            shared(move |event| seen.lock().unwrap().push(event)),
            events,
        )
    }

    #[test]
    fn message_and_thought_chunks_become_text() {
        let (shared, events) = collect();
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Olá"}}}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"hmm"}}}}"#);
        assert_eq!(
            *events.lock().unwrap(),
            [
                Event::Text {
                    kind: TextKind::Message,
                    text: "Olá".into()
                },
                Event::Text {
                    kind: TextKind::Thought,
                    text: "hmm".into()
                },
            ]
        );
    }

    #[test]
    fn tool_calls_and_their_updates_keep_the_id() {
        let (shared, events) = collect();
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"save_squad_list","kind":"read","status":"pending"}}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"}}}"#);
        assert_eq!(
            *events.lock().unwrap(),
            [
                Event::ToolCall {
                    id: "t1".into(),
                    title: "save_squad_list".into(),
                    status: "pending".into()
                },
                Event::ToolCallUpdate {
                    id: "t1".into(),
                    title: None,
                    status: Some("completed".into())
                },
            ]
        );
    }

    #[test]
    fn a_permission_request_is_remembered_until_answered() {
        let (shared, events) = collect();
        shared.handle_line(r#"{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"t1","title":"Run game_tactics_set"},"options":[{"optionId":"ok","name":"Allow","kind":"allow_once"},{"optionId":"no","name":"Reject","kind":"reject_once"}]}}"#);
        let Event::Permission {
            request,
            title,
            options,
        } = events.lock().unwrap()[0].clone()
        else {
            panic!("expected a permission event");
        };
        assert_eq!(request, json!(7));
        assert_eq!(title, "Run game_tactics_set");
        assert_eq!(options.len(), 2);
        assert!(shared.permissions.lock().unwrap().contains("7"));
    }

    #[test]
    fn session_new_auth_error_asks_for_a_login() {
        let (shared, events) = collect();
        shared.auth_methods.lock().unwrap().push(AuthMethod {
            id: "chatgpt".into(),
            name: "Sign in with ChatGPT".into(),
            description: None,
        });
        shared
            .pending
            .lock()
            .unwrap()
            .insert(1, Pending::NewSession);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Authentication required"}}"#);
        assert!(matches!(
            &events.lock().unwrap()[0],
            Event::AuthRequired { methods } if methods[0].id == "chatgpt"
        ));
    }

    #[test]
    fn a_prompt_response_ends_the_turn_and_a_session_response_starts_it() {
        let (shared, events) = collect();
        shared
            .pending
            .lock()
            .unwrap()
            .insert(1, Pending::NewSession);
        shared.pending.lock().unwrap().insert(2, Pending::Prompt);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"sess_1"}}"#);
        shared.handle_line(r#"{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}"#);
        assert_eq!(
            *events.lock().unwrap(),
            [
                Event::Ready {
                    session: "sess_1".into(),
                    agent: None
                },
                Event::TurnEnded {
                    stop_reason: "end_turn".into()
                },
            ]
        );
        assert_eq!(shared.session.lock().unwrap().as_deref(), Some("sess_1"));
    }

    #[test]
    fn terminal_auth_methods_are_not_offered() {
        let methods = auth_methods(&json!({"authMethods": [
            {"id": "agent-login", "name": "Log in"},
            {"id": "tty", "name": "Terminal", "type": "terminal", "args": ["--login"]},
        ]}));
        assert_eq!(methods.len(), 1);
        assert_eq!(methods[0].id, "agent-login");
    }
}
