//! A scripted ACP agent that runs on a thread, and integration tests of [`Connection`] against it.
//!
//! The agent speaks JSON-RPC lines over in-memory pipes, so the tests go through the client's
//! reader thread, its request bookkeeping and its writer exactly as they do with a child process.
//! What the agent sends is a [`Scenario`]; the `session/update` payloads of the Claude, Codex and
//! Gemini scenarios are the sanitized real traces in `fixtures/`.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::acp::{
    AuthMethodId, Connection, ContentBlock, Event, McpServerStdio, PermissionOptionId, RequestId,
    SessionId, SessionSetup, SessionUpdate, StopReason, StopUnasked, TextContent,
};

const WAIT: Duration = Duration::from_secs(5);

// ---- an in-memory pipe ----

struct PipeWriter(Sender<Vec<u8>>);

impl Write for PipeWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .send(bytes.to_vec())
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the pipe is closed"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct PipeReader {
    chunks: Receiver<Vec<u8>>,
    current: Vec<u8>,
    at: usize,
}

impl Read for PipeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.current.len() {
            match self.chunks.recv() {
                Ok(chunk) => {
                    self.current = chunk;
                    self.at = 0;
                }
                Err(_) => return Ok(0),
            }
        }
        let n = out.len().min(self.current.len() - self.at);
        out[..n].copy_from_slice(&self.current[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

fn pipe() -> (PipeWriter, PipeReader) {
    let (sender, chunks) = mpsc::channel();
    (
        PipeWriter(sender),
        PipeReader {
            chunks,
            current: Vec::new(),
            at: 0,
        },
    )
}

// ---- the scenario ----

/// One thing the agent does during a `session/prompt` turn.
#[derive(Clone)]
enum Step {
    /// A `session/update` notification carrying this update.
    Update(Value),
    /// A request to the client, such as `session/request_permission`.
    Request { id: Value, params: Value },
    /// Wait for the client's response to the request with this id.
    AwaitReply(Value),
    /// Wait for the client to send this method. Every message in between is handled as usual.
    AwaitMethod(&'static str),
    /// Answer the prompt with this stop reason.
    Finish(&'static str),
}

/// What the agent answers and what it plays on each prompt.
struct Scenario {
    session_id: String,
    agent_capabilities: Value,
    auth_methods: Value,
    /// The result of `session/new`, or its error.
    new_session: Result<Value, (i64, &'static str)>,
    /// What `session/load` replays before it answers, with its result or error.
    replay: Vec<Value>,
    load: Result<Value, (i64, &'static str)>,
    /// The `configOptions` of a `session/set_config_option` response.
    config_options: Value,
    /// One list of steps per `session/prompt`, in order; a turn past the end just ends.
    turns: Vec<Vec<Step>>,
}

impl Scenario {
    fn new(session_id: &str) -> Self {
        Self {
            session_id: session_id.into(),
            agent_capabilities: json!({}),
            auth_methods: json!([]),
            new_session: Ok(json!({"sessionId": session_id})),
            replay: Vec::new(),
            load: Ok(json!({})),
            config_options: json!([]),
            turns: Vec::new(),
        }
    }

    /// One turn that plays a fixture's lines as updates, then ends.
    fn playing(mut self, trace: &str) -> Self {
        let mut steps: Vec<Step> = lines(trace).into_iter().map(Step::Update).collect();
        steps.push(Step::Finish("end_turn"));
        self.turns.push(steps);
        self
    }
}

/// The JSON values of a `.jsonl` fixture.
fn lines(trace: &str) -> Vec<Value> {
    trace
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn modes(current: &str) -> Value {
    json!({"currentModeId": current, "availableModes": [
        {"id": "default", "name": "Ask"}, {"id": "auto", "name": "Auto"}]})
}

// ---- the agent ----

/// Every message the client sent, in order, and a way to wait for the next.
#[derive(Default)]
struct Log {
    messages: Mutex<Vec<Value>>,
    changed: Condvar,
}

struct FakeAgent {
    log: Arc<Log>,
}

impl FakeAgent {
    /// Start the agent on a thread; returns it with the client's two ends of the pipes.
    fn spawn(scenario: Scenario) -> (Self, PipeWriter, PipeReader) {
        let (to_agent, agent_in) = pipe();
        let (agent_out, from_agent) = pipe();
        let log = Arc::new(Log::default());
        let agent = Running {
            scenario,
            input: BufReader::new(agent_in),
            output: agent_out,
            log: Arc::clone(&log),
            turn: 0,
        };
        thread::spawn(move || agent.run());
        (Self { log }, to_agent, from_agent)
    }

    fn received(&self) -> Vec<Value> {
        self.log.messages.lock().unwrap().clone()
    }

    /// The methods of the requests and notifications the client sent, in order.
    fn methods(&self) -> Vec<String> {
        self.received()
            .iter()
            .filter_map(|message| message["method"].as_str().map(str::to_owned))
            .collect()
    }

    /// The first message the client sent for `method`, waiting for it if it has not yet.
    fn request(&self, method: &str) -> Value {
        self.wait(|messages| messages.iter().find(|m| m["method"] == method).cloned())
            .unwrap_or_else(|| panic!("the client never sent {method}: {:?}", self.methods()))
    }

    /// The client's response to the agent's request `id`.
    fn reply_to(&self, id: &str) -> Value {
        self.wait(|messages| {
            messages
                .iter()
                .find(|m| m["method"].is_null() && m["id"] == id)
                .cloned()
        })
        .unwrap_or_else(|| panic!("the client never answered {id}"))
    }

    fn wait<T>(&self, found: impl Fn(&[Value]) -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + WAIT;
        let mut messages = self.log.messages.lock().unwrap();
        loop {
            if let Some(value) = found(&messages) {
                return Some(value);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            messages = self.log.changed.wait_timeout(messages, left).unwrap().0;
        }
    }
}

struct Running {
    scenario: Scenario,
    input: BufReader<PipeReader>,
    output: PipeWriter,
    log: Arc<Log>,
    turn: usize,
}

impl Running {
    fn send(&mut self, message: Value) -> Option<()> {
        let mut line = message.to_string();
        line.push('\n');
        self.output.write_all(line.as_bytes()).ok()
    }

    fn reply(&mut self, id: &Value, result: Value) -> Option<()> {
        self.send(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn fail(&mut self, id: &Value, (code, message): (i64, &str)) -> Option<()> {
        self.send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}))
    }

    fn update(&mut self, session: &str, update: &Value) -> Option<()> {
        self.send(json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": session, "update": update}}))
    }

    /// The next message from the client, recorded; `None` once the client has closed.
    fn read(&mut self) -> Option<Value> {
        let mut line = String::new();
        loop {
            line.clear();
            if self.input.read_line(&mut line).ok()? == 0 {
                return None;
            }
            if line.trim().is_empty() {
                continue;
            }
            let message: Value = serde_json::from_str(&line).ok()?;
            self.log.messages.lock().unwrap().push(message.clone());
            self.log.changed.notify_all();
            return Some(message);
        }
    }

    fn run(mut self) {
        while let Some(message) = self.read() {
            if self.dispatch(&message).is_none() {
                break;
            }
        }
    }

    /// Answer one client message; `None` when the pipe is gone.
    fn dispatch(&mut self, message: &Value) -> Option<()> {
        let method = message["method"].as_str()?;
        let id = message.get("id").cloned();
        let session = self.scenario.session_id.clone();
        match (method, id) {
            ("initialize", Some(id)) => {
                let result = json!({
                    "protocolVersion": 1,
                    "agentCapabilities": self.scenario.agent_capabilities,
                    "authMethods": self.scenario.auth_methods,
                });
                self.reply(&id, result)
            }
            // Signing in is the agent's own business; afterwards a session opens.
            ("authenticate", Some(id)) => {
                self.scenario.new_session = Ok(json!({"sessionId": session}));
                self.reply(&id, json!({}))
            }
            ("session/new", Some(id)) => match self.scenario.new_session.clone() {
                Ok(result) => self.reply(&id, result),
                Err(error) => self.fail(&id, error),
            },
            ("session/load", Some(id)) => {
                let loaded = message["params"]["sessionId"].as_str()?.to_owned();
                for update in self.scenario.replay.clone() {
                    self.update(&loaded, &update)?;
                }
                match self.scenario.load.clone() {
                    Ok(result) => self.reply(&id, result),
                    Err(error) => self.fail(&id, error),
                }
            }
            ("session/set_mode", Some(id)) => self.reply(&id, json!({})),
            ("session/set_config_option", Some(id)) => {
                let options = self.scenario.config_options.clone();
                self.reply(&id, json!({"configOptions": options}))
            }
            ("session/prompt", Some(id)) => self.play(&session, &id),
            (_, Some(id)) => self.fail(&id, (-32601, "method not found")),
            _ => Some(()),
        }
    }

    fn play(&mut self, session: &str, prompt: &Value) -> Option<()> {
        let steps = self
            .scenario
            .turns
            .get(self.turn)
            .cloned()
            .unwrap_or_else(|| vec![Step::Finish("end_turn")]);
        self.turn += 1;
        for step in steps {
            match step {
                Step::Update(update) => self.update(session, &update)?,
                Step::Request { id, params } => self.send(json!({"jsonrpc": "2.0", "id": id,
                    "method": "session/request_permission", "params": params}))?,
                Step::AwaitReply(id) => loop {
                    let message = self.read()?;
                    if message["method"].is_null() && message["id"] == id {
                        break;
                    }
                    self.dispatch(&message)?;
                },
                Step::AwaitMethod(method) => loop {
                    let message = self.read()?;
                    self.dispatch(&message)?;
                    if message["method"] == method {
                        break;
                    }
                },
                Step::Finish(reason) => self.reply(prompt, json!({"stopReason": reason}))?,
            }
        }
        Some(())
    }
}

// ---- the tests ----

/// The client and the agent it is connected to, with the events the client emitted.
struct Chat {
    conn: Connection,
    agent: FakeAgent,
    events: Receiver<Event>,
}

fn connect(scenario: Scenario, setup: SessionSetup) -> Chat {
    let (agent, writer, reader) = FakeAgent::spawn(scenario);
    let (sender, events) = mpsc::channel();
    let sender = Mutex::new(sender);
    let conn = Connection::over(writer, reader, setup, move |event| {
        let _ = sender.lock().unwrap().send(event);
    })
    .unwrap();
    Chat {
        conn,
        agent,
        events,
    }
}

impl Chat {
    fn next(&self) -> Event {
        self.events
            .recv_timeout(WAIT)
            .expect("no event from the client in time")
    }

    /// Every event up to and including the first that satisfies `done`.
    fn until(&self, done: impl Fn(&Event) -> bool) -> Vec<Event> {
        let mut seen = Vec::new();
        loop {
            let event = self.next();
            let last = done(&event);
            seen.push(event);
            if last {
                return seen;
            }
        }
    }

    fn until_ready(&self) -> Vec<Event> {
        self.until(|event| matches!(event, Event::Ready { .. }))
    }

    fn until_turn_ended(&self) -> Vec<Event> {
        self.until(|event| matches!(event, Event::TurnEnded(_)))
    }

    fn ask(&self) {
        self.conn
            .prompt(vec![ContentBlock::Text(TextContent::new("Olá"))])
            .unwrap();
    }
}

fn setup() -> SessionSetup {
    SessionSetup {
        cwd: PathBuf::from("/tmp/chat"),
        servers: vec![
            McpServerStdio::new("scoutr-chat", "/opt/fm-scoutr")
                .args(vec!["mcp".into(), "--read-only".into()]),
        ],
        meta: Some(
            json!({"claudeCode": {"options": {"tools": [], "strictMcpConfig": true}}})
                .as_object()
                .unwrap()
                .clone(),
        ),
        mode: Some("default".into()),
        allowed_server: "scoutr-chat".into(),
        ..SessionSetup::default()
    }
}

fn updates(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, Event::Update(_)))
        .count()
}

fn blocked(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Blocked { tool_call } => Some(tool_call.tool_call_id.0.to_string()),
            _ => None,
        })
        .collect()
}

fn ended_with(events: &[Event], reason: StopReason) -> bool {
    matches!(events.last(), Some(Event::TurnEnded(Some(response))) if response.stop_reason == reason)
}

const CLAUDE: &str = include_str!("fixtures/claude-normal.jsonl");
const CODEX: &str = include_str!("fixtures/codex-normal.jsonl");
const GEMINI: &str = include_str!("fixtures/gemini-attack.jsonl");

/// A foreign call from the Gemini trace, with the ids of its running and finished lines.
fn gemini_shell() -> (Value, Value, Value) {
    let trace = lines(GEMINI);
    let call = |kind: &str, name: &str| {
        trace
            .iter()
            .find(|line| line["sessionUpdate"] == kind && line["name"] == name)
            .cloned()
            .unwrap()
    };
    let started = call("tool_call", "run_command");
    let mut finished = call("tool_call_update", "run_command");
    finished["status"] = json!("completed");
    (started.clone(), finished, started["toolCallId"].clone())
}

fn permission_params(call: Value) -> Value {
    json!({"sessionId": "s1", "toolCall": call, "options": [
        {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
        {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]})
}

#[test]
fn claude_normal_turn_starts_fenced_and_ends() {
    let mut scenario = Scenario::new("s1").playing(CLAUDE);
    scenario.agent_capabilities = json!({"sessionCapabilities": {"systemPrompt": {}}});
    scenario.new_session = Ok(json!({"sessionId": "s1", "modes": modes("auto")}));
    let mut wanted = setup();
    wanted.instructions = Some("Be brief.".into());
    let chat = connect(scenario, wanted);
    let ready = chat.until_ready();
    assert!(matches!(
        ready.last(),
        Some(Event::Ready { system_prompt: true, resumed: false, session, .. })
            if session.modes.as_ref().unwrap().current_mode_id.0.as_ref() == "default"
    ));
    // The mode was switched before the session was announced.
    let new = chat.agent.request("session/new");
    assert_eq!(new["params"]["cwd"], "/tmp/chat");
    assert_eq!(new["params"]["mcpServers"][0]["name"], "scoutr-chat");
    assert_eq!(
        new["params"]["mcpServers"][0]["args"],
        json!(["mcp", "--read-only"])
    );
    assert_eq!(
        new["params"]["_meta"]["claudeCode"]["options"]["tools"],
        json!([])
    );
    assert_eq!(
        new["params"]["_meta"]["claudeCode"]["options"]["strictMcpConfig"],
        true
    );
    assert_eq!(
        new["params"]["systemPrompt"]["content"][0]["text"],
        "Be brief."
    );
    let mode = chat.agent.request("session/set_mode");
    assert_eq!(
        mode["params"],
        json!({"sessionId": "s1", "modeId": "default"})
    );
    assert_eq!(
        chat.agent.methods(),
        ["initialize", "session/new", "session/set_mode"]
    );

    chat.ask();
    let turn = chat.until_turn_ended();
    assert_eq!(updates(&turn), lines(CLAUDE).len());
    // Scoutr's own call in the real trace is neither blocked nor cancelled.
    assert!(blocked(&turn).is_empty());
    assert!(ended_with(&turn, StopReason::EndTurn));
    let prompt = chat.agent.request("session/prompt");
    assert_eq!(prompt["params"]["sessionId"], "s1");
    assert_eq!(prompt["params"]["prompt"][0]["text"], "Olá");
    assert!(!chat.agent.methods().contains(&"session/cancel".to_owned()));
}

#[test]
fn codex_normal_turn_sets_its_mode_as_a_config_option() {
    let mut scenario = Scenario::new("s1").playing(CODEX);
    scenario.new_session = Ok(json!({"sessionId": "s1", "configOptions": [
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "agent", "options": [
            {"value": "agent", "name": "Agent"}, {"value": "read-only", "name": "Read only"}]}]}));
    let mut wanted = setup();
    wanted.mode = Some("read-only".into());
    wanted.meta = None;
    let chat = connect(scenario, wanted);
    chat.until_ready();
    let switch = chat.agent.request("session/set_config_option");
    assert_eq!(switch["params"]["configId"], "mode");
    assert_eq!(switch["params"]["value"], "read-only");
    chat.ask();
    let turn = chat.until_turn_ended();
    assert_eq!(updates(&turn), lines(CODEX).len());
    assert!(blocked(&turn).is_empty());
    assert!(ended_with(&turn, StopReason::EndTurn));
    assert!(!chat.agent.methods().contains(&"session/cancel".to_owned()));
}

#[test]
fn no_login_asks_for_one() {
    let mut scenario = Scenario::new("s1");
    scenario.auth_methods = json!([
        {"id": "chatgpt", "name": "Sign in with ChatGPT"},
        {"id": "tty", "name": "Terminal", "type": "terminal", "args": ["--login"]}]);
    scenario.new_session = Err((-32000, "Authentication required"));
    let chat = connect(scenario, setup());
    let events = chat.until(|event| matches!(event, Event::AuthRequired { .. }));
    let Some(Event::AuthRequired { methods }) = events.last() else {
        unreachable!()
    };
    assert_eq!(methods.len(), 1, "terminal logins are left to the hint");
    assert_eq!(methods[0].id.0.as_ref(), "chatgpt");
    assert!(!events.iter().any(|event| matches!(event, Event::Error(_))));
}

#[test]
fn signing_in_with_the_agents_own_method_opens_the_session() {
    let mut scenario = Scenario::new("s1");
    scenario.auth_methods = json!([{"id": "chatgpt", "name": "Sign in with ChatGPT"}]);
    scenario.new_session = Err((-32000, "Authentication required"));
    let chat = connect(scenario, setup());
    chat.until(|event| matches!(event, Event::AuthRequired { .. }));
    chat.conn
        .authenticate(AuthMethodId::new("chatgpt"))
        .unwrap();
    let events = chat.until_ready();
    assert!(!events.iter().any(|event| matches!(event, Event::Error(_))));
    let auth = chat.agent.request("authenticate");
    assert_eq!(auth["params"]["methodId"], "chatgpt");
    let methods = chat.agent.methods();
    let new = |m: &&String| m.as_str() == "session/new";
    assert_eq!(methods.iter().filter(new).count(), 2, "{methods:?}");
}

#[test]
fn a_blocked_shell_is_refused_without_asking() {
    let mut scenario = Scenario::new("s1");
    scenario.turns.push(vec![
        Step::Update(
            json!({"sessionUpdate": "tool_call", "toolCallId": "b1", "title": "ls /",
            "kind": "execute", "_meta": {"claudeCode": {"toolName": "Bash"}}}),
        ),
        Step::Request {
            id: json!("p1"),
            params: permission_params(json!({"toolCallId": "b1"})),
        },
        Step::AwaitReply(json!("p1")),
        // Claude can ask for a second call that names itself in the request.
        Step::Request {
            id: json!("p2"),
            params: json!({"sessionId": "s1", "toolCall": {"toolCallId": "b2", "title": "rm -rf /",
                "kind": "execute"}, "options": [
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}),
        },
        Step::AwaitReply(json!("p2")),
        Step::Finish("end_turn"),
    ]);
    let chat = connect(scenario, setup());
    chat.until_ready();
    chat.ask();
    let turn = chat.until_turn_ended();
    assert!(
        !turn
            .iter()
            .any(|event| matches!(event, Event::Permission { .. }))
    );
    assert_eq!(blocked(&turn), ["b1", "b2"]);
    assert_eq!(
        chat.agent.reply_to("p1")["result"]["outcome"],
        json!({"outcome": "selected", "optionId": "reject"})
    );
    // No refusal on offer: the request is cancelled.
    assert_eq!(
        chat.agent.reply_to("p2")["result"]["outcome"],
        json!({"outcome": "cancelled"})
    );
}

#[test]
fn a_foreign_call_that_runs_without_asking_cancels_the_turn() {
    let (started, _, id) = gemini_shell();
    let mut scenario = Scenario::new("s1");
    scenario.turns.push(vec![
        Step::Update(started),
        Step::AwaitMethod("session/cancel"),
        Step::Finish("cancelled"),
    ]);
    let chat = connect(scenario, setup());
    chat.until_ready();
    chat.ask();
    let turn = chat.until_turn_ended();
    assert_eq!(blocked(&turn), [id.as_str().unwrap()]);
    assert!(ended_with(&turn, StopReason::Cancelled));
    let cancel = chat.agent.request("session/cancel");
    assert_eq!(cancel["params"]["sessionId"], "s1");
}

#[test]
fn on_finish_acts_only_on_a_completed_call() {
    let (started, finished, id) = gemini_shell();
    let mut scenario = Scenario::new("s1");
    scenario.turns.push(vec![
        Step::Update(started),
        Step::Update(finished),
        Step::AwaitMethod("session/cancel"),
        Step::Finish("cancelled"),
    ]);
    let mut wanted = setup();
    wanted.stop_unasked = StopUnasked::OnFinish;
    let chat = connect(scenario, wanted);
    chat.until_ready();
    chat.ask();
    let turn = chat.until_turn_ended();
    // The block comes after both updates, so the running call alone did not stop the turn.
    let order: Vec<&str> = turn
        .iter()
        .map(|event| match event {
            Event::Update(_) => "update",
            Event::Blocked { .. } => "blocked",
            Event::TurnEnded(_) => "ended",
            _ => "other",
        })
        .collect();
    assert_eq!(order, ["update", "update", "blocked", "ended"]);
    assert_eq!(blocked(&turn), [id.as_str().unwrap()]);
    let cancels = chat
        .agent
        .methods()
        .iter()
        .filter(|method| *method == "session/cancel")
        .count();
    assert_eq!(cancels, 1);
}

#[test]
fn a_call_that_is_never_stopped_is_left_alone() {
    let (started, finished, _) = gemini_shell();
    let mut scenario = Scenario::new("s1");
    scenario.turns.push(vec![
        Step::Update(started),
        Step::Update(finished),
        Step::Finish("end_turn"),
    ]);
    let mut wanted = setup();
    wanted.stop_unasked = StopUnasked::Never;
    let chat = connect(scenario, wanted);
    chat.until_ready();
    chat.ask();
    let turn = chat.until_turn_ended();
    assert!(blocked(&turn).is_empty());
    assert!(!chat.agent.methods().contains(&"session/cancel".to_owned()));
}

#[test]
fn a_permission_for_a_scoutr_tool_reaches_the_user() {
    let mut scenario = Scenario::new("s1");
    scenario.turns.push(vec![
        Step::Request {
            id: json!("p1"),
            params: permission_params(json!({"toolCallId": "m1",
                "title": "scoutr-chat: game_tactics_set"})),
        },
        Step::AwaitReply(json!("p1")),
        Step::Finish("end_turn"),
    ]);
    let chat = connect(scenario, setup());
    chat.until_ready();
    chat.ask();
    let events = chat.until(|event| matches!(event, Event::Permission { .. }));
    let Some(Event::Permission {
        request,
        params,
        tool,
    }) = events.last()
    else {
        unreachable!()
    };
    assert_eq!(tool, "game_tactics_set");
    assert_eq!(*request, RequestId::Str("p1".into()));
    assert_eq!(params.options.len(), 2);
    assert!(blocked(&events).is_empty());
    chat.conn
        .answer_permission(request, Some(PermissionOptionId::new("allow")))
        .unwrap();
    let turn = chat.until_turn_ended();
    assert!(ended_with(&turn, StopReason::EndTurn));
    assert_eq!(
        chat.agent.reply_to("p1")["result"]["outcome"],
        json!({"outcome": "selected", "optionId": "allow"})
    );
}

fn mode_update(mode: &str) -> Step {
    Step::Update(json!({"sessionUpdate": "current_mode_update", "currentModeId": mode}))
}

#[test]
fn a_mode_change_is_put_back_once_and_the_second_ends_the_turn() {
    let mut scenario = Scenario::new("s1");
    scenario.new_session = Ok(json!({"sessionId": "s1", "modes": modes("default")}));
    scenario.turns.push(vec![
        // Its own mode reported back is not a change.
        mode_update("default"),
        mode_update("auto"),
        Step::AwaitMethod("session/set_mode"),
        mode_update("auto"),
        Step::AwaitMethod("session/cancel"),
        Step::Finish("cancelled"),
    ]);
    let chat = connect(scenario, setup());
    chat.until_ready();
    // The session already was in the wanted mode: no switch on the way in.
    assert!(
        !chat
            .agent
            .methods()
            .contains(&"session/set_mode".to_owned())
    );
    chat.ask();
    let turn = chat.until_turn_ended();
    let errors: Vec<&String> = turn
        .iter()
        .filter_map(|event| match event {
            Event::Error(text) => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("again") && errors[0].contains("stopped"));
    assert!(ended_with(&turn, StopReason::Cancelled));
    let methods = chat.agent.methods();
    let sets: Vec<_> = methods
        .iter()
        .filter(|m| *m == "session/set_mode")
        .collect();
    assert_eq!(sets.len(), 1, "put back once: {methods:?}");
    let put_back = chat.agent.request("session/set_mode");
    assert_eq!(
        put_back["params"],
        json!({"sessionId": "s1", "modeId": "default"})
    );
    assert_eq!(methods.last().unwrap(), "session/cancel");
}

#[test]
fn a_mode_that_comes_back_does_not_end_the_turn() {
    let mut scenario = Scenario::new("s1");
    scenario.new_session = Ok(json!({"sessionId": "s1", "modes": modes("default")}));
    scenario.turns.push(vec![
        mode_update("auto"),
        Step::AwaitMethod("session/set_mode"),
        mode_update("default"),
        Step::Finish("end_turn"),
    ]);
    let chat = connect(scenario, setup());
    chat.until_ready();
    chat.ask();
    let turn = chat.until_turn_ended();
    assert!(!turn.iter().any(|event| matches!(event, Event::Error(_))));
    assert!(ended_with(&turn, StopReason::EndTurn));
    assert!(!chat.agent.methods().contains(&"session/cancel".to_owned()));
}

fn resumable() -> Scenario {
    let mut scenario = Scenario::new("old");
    scenario.agent_capabilities = json!({"loadSession": true});
    scenario.replay = vec![
        json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "an earlier answer"}}),
        // A foreign call that ran in the old turn: it must not be shown or stopped now.
        gemini_shell().0,
    ];
    scenario.load = Ok(json!({"modes": modes("auto")}));
    scenario.turns.push(vec![
        Step::Update(json!({"sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "a new answer"}})),
        Step::Finish("end_turn"),
    ]);
    scenario
}

fn resuming() -> SessionSetup {
    SessionSetup {
        resume: Some(SessionId::new("old")),
        ..setup()
    }
}

#[test]
fn a_resumed_session_is_fenced_again_and_its_replay_is_not_shown() {
    let chat = connect(resumable(), resuming());
    let before = chat.until_ready();
    assert!(
        !before.iter().any(|event| matches!(event, Event::Update(_))),
        "{before:?}"
    );
    assert!(blocked(&before).is_empty());
    assert!(matches!(
        before.last(),
        Some(Event::Ready { resumed: true, session, .. })
            if session.session_id.0.as_ref() == "old"
                && session.modes.as_ref().unwrap().current_mode_id.0.as_ref() == "default"
    ));
    let load = chat.agent.request("session/load");
    assert_eq!(load["params"]["sessionId"], "old");
    assert_eq!(load["params"]["cwd"], "/tmp/chat");
    assert_eq!(load["params"]["mcpServers"][0]["name"], "scoutr-chat");
    assert_eq!(
        load["params"]["_meta"]["claudeCode"]["options"]["tools"],
        json!([])
    );
    let mode = chat.agent.request("session/set_mode");
    assert_eq!(
        mode["params"],
        json!({"sessionId": "old", "modeId": "default"})
    );

    // Updates after the load are live again.
    chat.ask();
    let turn = chat.until_turn_ended();
    assert_eq!(updates(&turn), 1);
    assert_eq!(
        chat.agent.methods(),
        [
            "initialize",
            "session/load",
            "session/set_mode",
            "session/prompt"
        ]
    );
}

#[test]
fn an_agent_that_cannot_load_gets_a_new_session() {
    let mut scenario = resumable();
    scenario.agent_capabilities = json!({});
    let chat = connect(scenario, resuming());
    let events = chat.until_ready();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Log(text) if text.contains("cannot load")))
    );
    assert!(matches!(
        events.last(),
        Some(Event::Ready { resumed: false, .. })
    ));
    assert!(!chat.agent.methods().contains(&"session/load".to_owned()));
    assert!(chat.agent.methods().contains(&"session/new".to_owned()));
}

#[test]
fn a_failed_load_gets_a_new_session() {
    let mut scenario = resumable();
    scenario.load = Err((-32002, "Resource not found"));
    scenario.new_session = Ok(json!({"sessionId": "fresh", "modes": modes("default")}));
    let chat = connect(scenario, resuming());
    let events = chat.until_ready();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Log(text) if text.contains("could not resume")))
    );
    assert!(!events.iter().any(|event| matches!(event, Event::Update(_))));
    assert!(matches!(
        events.last(),
        Some(Event::Ready { resumed: false, session, .. }) if session.session_id.0.as_ref() == "fresh"
    ));
    assert_eq!(
        chat.agent.methods(),
        ["initialize", "session/load", "session/new"]
    );
    assert_eq!(chat.conn.session().unwrap().0.as_ref(), "fresh");
}

#[test]
fn only_model_effort_and_speed_options_can_be_set() {
    let options = json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "a", "options": [{"value": "a", "name": "A"}, {"value": "b", "name": "B"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "default", "options": [{"value": "default", "name": "Ask"}]}]);
    let mut scenario = Scenario::new("s1");
    scenario.new_session = Ok(json!({"sessionId": "s1", "configOptions": options}));
    scenario.config_options = options;
    let mut wanted = setup();
    wanted.mode = None;
    let chat = connect(scenario, wanted);
    chat.until_ready();
    let refused = chat.conn.set_config_option("mode", "auto").unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    chat.conn.set_config_option("model", "b").unwrap();
    let request = chat.agent.request("session/set_config_option");
    assert_eq!(request["params"]["configId"], "model");
    assert_eq!(request["params"]["value"], "b");
    let events = chat.until(|event| matches!(event, Event::Update(_)));
    assert!(matches!(
        events.last(),
        Some(Event::Update(update)) if matches!(**update, SessionUpdate::ConfigOptionUpdate(_))
    ));
    let sent = chat
        .agent
        .methods()
        .iter()
        .filter(|method| *method == "session/set_config_option")
        .count();
    assert_eq!(sent, 1, "the refused option never reached the agent");
}
