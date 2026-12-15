//! Pi v1.10.0 JSONL RPC, behind the same ACP UI contract as the other providers.
//! Only the owned, policy-pinned MCP server is available. See docs/app.md.
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};

pub(crate) mod local;

pub(super) const COMMAND: &str = "pi-chat";
const SESSION: &str = "scoutr-pi";
const TOOL_PREFIX: &str = "mcp__scoutr_chat__";
pub(crate) const THINKING: &[&str] = &["off", "minimal", "low", "medium", "high", "xhigh", "max"];

enum Input {
    Host(Value),
    Pi(Value),
    HostClosed,
    PiClosed,
    BadRecord,
}

fn read_records(reader: impl BufRead, tx: SyncSender<Input>, pi: bool) {
    for line in reader.lines() {
        let message = line
            .ok()
            .and_then(|line| serde_json::from_str::<Value>(&line).ok());
        let Some(message) = message else {
            let _ = tx.send(Input::BadRecord);
            return;
        };
        let event = if pi {
            Input::Pi(message)
        } else {
            Input::Host(message)
        };
        if tx.send(event).is_err() {
            return;
        }
    }
    let _ = tx.send(if pi {
        Input::PiClosed
    } else {
        Input::HostClosed
    });
}

fn line(writer: &mut impl Write, value: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn reply(out: &mut impl Write, id: &Value, result: Value) -> io::Result<()> {
    line(out, &json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn fail(out: &mut impl Write, id: &Value, code: i32, message: &str) -> io::Result<()> {
    line(
        out,
        &json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}),
    )
}

fn update(out: &mut impl Write, value: Value) -> io::Result<()> {
    line(
        out,
        &json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":SESSION,"update":value}}),
    )
}

pub(super) struct Temp(pub(super) PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Temp {
    pub(super) fn new() -> io::Result<Self> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("scoutr-pi-{}-{nonce}", std::process::id()));
        let mut dir = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        dir.create(&path)?;
        Ok(Self(path))
    }
}

struct Server {
    config: Value,
    env: BTreeMap<String, String>,
    proposals: bool,
}

impl Server {
    fn from_session(params: &Value, own_exe: &Path) -> io::Result<Self> {
        let mismatch = || io::Error::other("Pi needs exactly one policy-pinned Scoutr MCP server.");
        let Some([server]) = params["mcpServers"].as_array().map(Vec::as_slice) else {
            return Err(mismatch());
        };
        if server["name"] != super::SERVER_NAME
            || server["command"]
                .as_str()
                .and_then(|p| std::fs::canonicalize(p).ok())
                .as_deref()
                != Some(own_exe)
            || server.get("url").is_some()
        {
            return Err(mismatch());
        }
        let args = serde_json::from_value::<Vec<String>>(server["args"].clone())
            .map_err(|_| mismatch())?;
        let (command, flags) = args.split_first().ok_or_else(mismatch)?;
        let policy = super::parse_mcp_args(flags).map_err(|_| mismatch())?;
        if command != super::MCP_COMMAND
            || !policy.read_only
            || !matches!(
                policy.fog_of_war,
                Some(fm_mcp::fog::FogOfWar::On | fm_mcp::fog::FogOfWar::Off)
            )
            || args != super::mcp_args(policy)
        {
            return Err(mismatch());
        }
        let mut env = BTreeMap::new();
        let mut mcp_env = BTreeMap::new();
        for entry in server["env"].as_array().ok_or_else(mismatch)? {
            let name = entry["name"].as_str().ok_or_else(mismatch)?;
            let value = entry["value"].as_str().ok_or_else(mismatch)?;
            if !matches!(
                name,
                "FM_SCOUTR_CATALOG" | "FM_SCOUTR_SAVES" | "FM_BRIDGE_ADDR"
            ) || env.insert(name.to_owned(), value.to_owned()).is_some()
            {
                return Err(mismatch());
            }
            // Config values beginning with ! are executable in Pi. Do not copy
            // paths/settings there: use one interpolation of a fixed variable name.
            mcp_env.insert(name, format!("${{{name}}}"));
        }
        Ok(Self {
            config: json!({"autoEnableCodemode":false,"mcpServers":{
                (super::SERVER_NAME):{"command":own_exe,"args":args,"env":mcp_env,"exposure":"direct"}
            }}),
            env,
            proposals: policy.proposals,
        })
    }

    fn accepts<'a>(&self, name: &'a str) -> Option<&'a str> {
        let tool = name.strip_prefix(TOOL_PREFIX)?;
        (super::guard::is_read_only(tool) && (tool != super::propose::NAME || self.proposals))
            .then_some(tool)
    }
}

fn pi_args(agent: &Path) -> Vec<std::ffi::OsString> {
    [
        "--mode",
        "rpc",
        "--no-session",
        "--no-approve",
        "--no-extensions",
        "-e",
        "builtin:mcp",
        "--no-builtin-tools",
        "--no-skills",
        "--no-prompt-templates",
        "--no-themes",
        "--no-context-files",
        "--offline",
        "--exclude-tools",
        "codemode,tool_search",
        "--tools",
        "mcp__scoutr_chat__*",
        "--agent-dir",
    ]
    .map(std::ffi::OsString::from)
    .into_iter()
    .chain([agent.as_os_str().to_owned()])
    .collect()
}

struct Process {
    child: Child,
    input: Option<ChildStdin>,
    // Delete only the newly created private profile, not the user's ~/.pi.
    _temp: Temp,
}

impl Drop for Process {
    fn drop(&mut self) {
        // Pi closes its private MCP server when RPC stdin is closed.
        drop(self.input.take());
        for _ in 0..50 {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn verify_version(program: &Path, agent: &Path, cwd: &Path) -> io::Result<()> {
    use std::io::Read;
    // The switches below are the audited fence for this Pi version. Do not silently
    // proceed against a different CLI which may interpret the same switches differently.
    let mut child = Command::new(program)
        .arg("--agent-dir")
        .arg(agent)
        .args(["--offline", "--no-approve", "--version"])
        .current_dir(cwd)
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .env_remove("PI_CODING_AGENT_DIR")
        .env_remove("PI_PACKAGE_DIR")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| io::Error::other(format!("Couldn't find Pi v1.10.0 on PATH: {e}")))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait()? {
            let mut version = String::new();
            child
                .stdout
                .take()
                .expect("piped Pi version")
                .take(64)
                .read_to_string(&mut version)?;
            if status.success() && version.trim() == "1.10.0" {
                return Ok(());
            }
            return Err(io::Error::other(
                "Scoutr's Pi adapter requires v1.10.0; this executable was not verified.",
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(io::Error::other(
        "Pi did not report its version within five seconds.",
    ))
}

fn start(
    server: &Server,
    tx: SyncSender<Input>,
    program: &Path,
    local: Option<&local::Selection>,
) -> io::Result<Process> {
    let dir = Temp::new()?;
    let agent = dir.0.join("agent");
    let cwd = dir.0.join("cwd");
    std::fs::create_dir(&agent)?;
    std::fs::create_dir(&cwd)?;
    // Local mode accepts only the version-pinned npm bundle (not a shell
    // shim), executed under the app-owned Node transport guard.
    let mut command = if let Some(local) = local {
        local.command(&agent)?
    } else {
        verify_version(program, &agent, &cwd)?;
        Command::new(program)
    };
    std::fs::write(agent.join("mcp.json"), serde_json::to_vec(&server.config)?)?;
    // The fixed, installed binary is executed directly. No npm download or shell.
    // On Windows a .cmd shim is intentionally not accepted; install pi.exe or use
    // an ACP provider instead of invoking cmd.exe to interpret arbitrary settings.
    command
        .args(pi_args(&agent))
        .current_dir(cwd)
        .envs(&server.env)
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .env_remove("PI_CODING_AGENT_DIR")
        .env_remove("PI_PACKAGE_DIR")
        .env("PI_TELEMETRY", "0")
        .env_remove("FM_SCOUTR_ACP_TRACE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|e| {
        io::Error::other(format!(
            "Couldn't start Pi. Install the pi v1.10.0 executable on PATH: {e}"
        ))
    })?;
    let input = child.stdin.take().expect("piped Pi stdin");
    let stdout = child.stdout.take().expect("piped Pi stdout");
    std::thread::spawn(move || read_records(BufReader::new(stdout), tx, true));
    Ok(Process {
        child,
        input: Some(input),
        _temp: dir,
    })
}

struct Turn {
    id: Value,
    rpc_id: u64,
    accepted: bool,
    settled: Option<bool>,
    error: bool,
    deadline: Instant,
    tools: BTreeMap<String, String>,
}

struct Pump {
    rx: Receiver<Input>,
    tx: SyncSender<Input>,
    exe: PathBuf,
    program: PathBuf,
    child: Option<Process>,
    local: Option<local::Selection>,
    server: Option<Server>,
    next_id: u64,
    models: Vec<Value>,
    levels: Vec<String>,
    state: Value,
    turn: Option<Turn>,
    queued: VecDeque<Value>,
}

impl Pump {
    fn rpc(&mut self, kind: &str, data: Value) -> io::Result<u64> {
        self.next_id += 1;
        let mut command = data;
        command["type"] = json!(kind);
        command["id"] = json!(wire_id(self.next_id));
        let child = self
            .child
            .as_mut()
            .ok_or_else(|| io::Error::other("Pi is not running"))?;
        let input = child
            .input
            .as_mut()
            .ok_or_else(|| io::Error::other("Pi stdin is closed"))?;
        line(input, &command)?;
        Ok(self.next_id)
    }

    fn query(&mut self, kind: &str, data: Value) -> io::Result<Value> {
        let id = self.rpc(kind, data)?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let event = self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| io::Error::other("Pi didn't confirm the RPC within 30 seconds."))?;
            match event {
                Input::Pi(v) if v["type"] == "response" && v["id"] == wire_id(id) => {
                    if v["command"] != kind || v["success"] != true {
                        return Err(io::Error::other(format!(
                            "Pi rejected {kind}. Check its selected provider/model."
                        )));
                    }
                    return Ok(v["data"].clone());
                }
                Input::Host(v) if self.queued.len() < 32 => self.queued.push_back(v),
                Input::Host(_) => return Err(io::Error::other("Too many queued Pi requests.")),
                Input::HostClosed | Input::PiClosed | Input::BadRecord => {
                    return Err(io::Error::other(
                        "Pi closed the stream or sent an invalid RPC record.",
                    ));
                }
                Input::Pi(_) => {}
            }
        }
    }

    fn refresh_state(&mut self) -> io::Result<()> {
        self.state = self.query("get_state", json!({}))?;
        self.levels = if self.state["model"]["reasoning"] == true {
            serde_json::from_value(
                self.query("get_available_thinking_levels", json!({}))?["levels"].clone(),
            )
            .map_err(|_| io::Error::other("Pi returned invalid thinking levels."))?
        } else {
            Vec::new()
        };
        Ok(())
    }

    fn config(&self) -> Vec<Value> {
        // Preferences and approval for a local model are a single indivisible
        // choice in Settings. ACP must not override it or replay isolated choices.
        if self.local.is_some() {
            return Vec::new();
        }
        let mut options = vec![];
        if let Some(active) = model_key(&self.state["model"]) {
            let mut entries = BTreeMap::from([(active.clone(), active.clone())]);
            for model in &self.models {
                if let Some(key) = model_key(model) {
                    entries.insert(key.clone(), key);
                }
            }
            options.push(json!({"id":"model","name":"Model","category":"model","type":"select",
                "currentValue":active,"options":entries.into_iter().map(|(value,name)|json!({"value":value,"name":name})).collect::<Vec<_>>()}));
        }
        if self.state["model"]["reasoning"] == true
            && let Some(level) = self.state["thinkingLevel"].as_str()
            && self.levels.iter().any(|supported| supported == level)
        {
            options.push(json!({"id":"effort","name":"Thinking","category":"thought_level","type":"select",
                "currentValue":level, "options":self.levels.iter().filter(|l| THINKING.contains(&l.as_str())).map(|l|json!({"value":l,"name":l})).collect::<Vec<_>>()}));
        }
        options
    }

    fn verify_local(&self) -> io::Result<()> {
        if let Some(local) = &self.local {
            local.recheck()?;
            if !local.matches_state(&self.state)
                || (local.model.reasoning && !self.levels.contains(&local.effort))
            {
                return Err(io::Error::other(
                    "Pi did not confirm the approved provider, endpoint, model and reasoning. Nothing sent.",
                ));
            }
        }
        Ok(())
    }

    fn handle_host(&mut self, v: Value, out: &mut impl Write) -> io::Result<()> {
        let id = &v["id"];
        let params = &v["params"];
        match v["method"].as_str() {
            Some("initialize") => reply(
                out,
                id,
                json!({"protocolVersion":1,"agentCapabilities":{"loadSession":false},"authMethods":[]}),
            ),
            Some("session/new") if self.child.is_none() => {
                let setup = (|| -> io::Result<()> {
                    let server = Server::from_session(params, &self.exe)?;
                    self.child = Some(start(
                        &server,
                        self.tx.clone(),
                        &self.program,
                        self.local.as_ref(),
                    )?);
                    self.server = Some(server);
                    self.refresh_state()?;
                    if self.local.is_some() {
                        self.verify_local()?;
                        self.models = vec![self.state["model"].clone()];
                        return Ok(());
                    }
                    self.models = serde_json::from_value(
                        self.query("get_available_models", json!({}))?["models"].clone(),
                    )
                    .map_err(|_| io::Error::other("Pi returned an invalid model list."))?;
                    Ok(())
                })();
                if let Err(e) = setup {
                    self.child = None;
                    self.server = None;
                    return fail(out, id, -32603, &e.to_string());
                }
                if self.models.is_empty() || model_key(&self.state["model"]).is_none() {
                    return fail(
                        out,
                        id,
                        -32000,
                        "Pi has no authenticated model in the isolated environment.",
                    );
                }
                reply(
                    out,
                    id,
                    json!({"sessionId":SESSION,"configOptions":self.config()}),
                )
            }
            Some("session/prompt") if params["sessionId"] == SESSION && self.turn.is_none() => {
                let Some(blocks) = params["prompt"].as_array() else {
                    return fail(out, id, -32602, "Pi needs a text prompt.");
                };
                let Some(text) = blocks
                    .iter()
                    .map(|b| (b["type"] == "text").then(|| b["text"].as_str()).flatten())
                    .collect::<Option<Vec<_>>>()
                else {
                    return fail(out, id, -32602, "Pi in Scoutr accepts text only.");
                };
                if self.local.is_some()
                    && let Err(e) = self.refresh_state().and_then(|_| self.verify_local())
                {
                    fail(out, id, -32603, &e.to_string())?;
                    return Err(e);
                }
                match self.rpc("prompt", json!({"message":text.join("\n\n")})) {
                    Ok(rpc_id) => {
                        self.turn = Some(Turn {
                            id: id.clone(),
                            rpc_id,
                            accepted: false,
                            settled: None,
                            error: false,
                            deadline: Instant::now() + Duration::from_secs(300),
                            tools: BTreeMap::new(),
                        });
                        Ok(())
                    }
                    Err(e) => fail(out, id, -32603, &e.to_string()),
                }
            }
            Some("session/set_config_option")
                if params["sessionId"] == SESSION && self.turn.is_none() =>
            {
                let option = params["configId"].as_str().unwrap_or("");
                let value = params["value"].as_str().unwrap_or("");
                let allowed = self.config().iter().any(|o| {
                    o["id"] == option
                        && o["options"]
                            .as_array()
                            .is_some_and(|entries| entries.iter().any(|e| e["value"] == value))
                });
                if !allowed {
                    return fail(
                        out,
                        id,
                        -32602,
                        "Only listed Pi models and thinking levels can be selected.",
                    );
                }
                let result = if option == "model" {
                    let (provider, model_id) = value.split_once('/').expect("validated model");
                    self.query("set_model", json!({"provider":provider,"modelId":model_id}))
                } else {
                    self.query("set_thinking_level", json!({"level":value}))
                };
                match result.and_then(|_| self.refresh_state()) {
                    Ok(()) => reply(out, id, json!({"configOptions":self.config()})),
                    Err(e) => fail(out, id, -32603, &e.to_string()),
                }
            }
            Some("session/cancel") if params["sessionId"] == SESSION && self.turn.is_some() => {
                self.rpc("abort", json!({}))?;
                Ok(())
            }
            _ if id.is_null() => Ok(()),
            _ => fail(out, id, -32601, "Not supported by the Scoutr Pi adapter."),
        }
    }

    fn handle_pi(&mut self, v: Value, out: &mut impl Write) -> io::Result<()> {
        let Some(turn) = self.turn.as_mut() else {
            return Ok(());
        };
        match v["type"].as_str() {
            Some("response") if v["id"] == wire_id(turn.rpc_id) => {
                if v["success"] != true || v["command"] != "prompt" {
                    let id = turn.id.clone();
                    self.turn = None;
                    return fail(
                        out,
                        &id,
                        -32603,
                        "Pi couldn't accept the prompt. Check the provider/model and its credentials.",
                    );
                }
                match v["data"]["disposition"].as_str() {
                    Some("started") => turn.accepted = true,
                    _ => {
                        let id = turn.id.clone();
                        self.turn = None;
                        return fail(out, &id, -32603, "Pi did not start a model turn.");
                    }
                }
            }
            Some("message_update") => {
                let e = &v["assistantMessageEvent"];
                let kind = match e["type"].as_str() {
                    Some("text_delta") => Some("agent_message_chunk"),
                    Some("thinking_delta") => Some("agent_thought_chunk"),
                    _ => None,
                };
                if let (Some(kind), Some(text)) = (kind, e["delta"].as_str()) {
                    update(
                        out,
                        json!({"sessionUpdate":kind,"content":{"type":"text","text":text}}),
                    )?;
                }
            }
            Some("message_end") if v["message"]["role"] == "assistant" => {
                turn.error = v["message"]["stopReason"] == "error";
            }
            Some("tool_execution_start") => {
                let tool = v["toolName"]
                    .as_str()
                    .and_then(|name| self.server.as_ref()?.accepts(name));
                let Some((tool, call)) = tool.zip(v["toolCallId"].as_str()) else {
                    return Err(io::Error::other(
                        "Pi reported a tool outside the read-only Scoutr server; ended the session.",
                    ));
                };
                if turn
                    .tools
                    .insert(call.to_owned(), tool.to_owned())
                    .is_some()
                {
                    return Err(io::Error::other("Pi reused a tool-call identity."));
                }
                update(
                    out,
                    json!({"sessionUpdate":"tool_call","toolCallId":call,"title":tool,
                  "kind":"other","status":"in_progress","rawInput":{"server":super::SERVER_NAME,"tool":tool,"arguments":v["args"]}}),
                )?;
            }
            Some("tool_execution_end") => {
                let allowed = |name| self.server.as_ref()?.accepts(name);
                let Some((tool, call)) = v["toolName"]
                    .as_str()
                    .and_then(allowed)
                    .zip(v["toolCallId"].as_str())
                else {
                    return Err(io::Error::other(
                        "Pi reported an unrecognized tool result; ended the session.",
                    ));
                };
                if turn.tools.remove(call).as_deref() != Some(tool) {
                    return Err(io::Error::other(
                        "Pi did not previously identify this tool call.",
                    ));
                }
                update(
                    out,
                    json!({"sessionUpdate":"tool_call_update","toolCallId":call,
                    "status":if v["isError"]==true {"failed"}else{"completed"},"rawOutput":v["result"]}),
                )?;
            }
            Some("agent_settled") => turn.settled = Some(v["aborted"] == true),
            Some("extension_ui_request" | "bash_execution_update") => {
                return Err(io::Error::other(
                    "Pi attempted a capability outside Scoutr's chat session.",
                ));
            }
            _ => {}
        }
        if turn.accepted
            && let Some(aborted) = turn.settled
        {
            let turn = self.turn.take().expect("active turn");
            if turn.error && !aborted {
                fail(
                    out,
                    &turn.id,
                    -32603,
                    "Pi's model returned an error. Verify its credentials and model selection.",
                )?;
            } else {
                reply(
                    out,
                    &turn.id,
                    json!({"stopReason":if aborted {"cancelled"}else{"end_turn"}}),
                )?;
            }
        }
        Ok(())
    }

    fn run(&mut self, mut out: impl Write) -> io::Result<()> {
        loop {
            let timeout = self
                .turn
                .as_ref()
                .map(|t| t.deadline.saturating_duration_since(Instant::now()));
            if timeout.is_some_and(|remaining| remaining.is_zero()) {
                return Err(io::Error::other(
                    "Pi's model didn't finish within five minutes.",
                ));
            }
            let event = if let Some(v) = self.queued.pop_front() {
                Input::Host(v)
            } else if let Some(timeout) = timeout {
                self.rx.recv_timeout(timeout).map_err(|_| {
                    io::Error::other("Pi's model didn't finish within five minutes.")
                })?
            } else {
                match self.rx.recv() {
                    Ok(v) => v,
                    Err(_) => return Ok(()),
                }
            };
            let result = match event {
                Input::Host(v) => self.handle_host(v, &mut out),
                Input::Pi(v) => self.handle_pi(v, &mut out),
                Input::HostClosed => return Ok(()),
                Input::PiClosed if self.child.is_some() => Err(io::Error::other(
                    "Pi exited unexpectedly. Check that the v1.10.0 CLI is installed.",
                )),
                Input::PiClosed => Ok(()),
                Input::BadRecord => Err(io::Error::other("Pi sent an invalid JSONL record.")),
            };
            if let Err(error) = result {
                if let Some(turn) = self.turn.take() {
                    fail(&mut out, &turn.id, -32603, &error.to_string())?;
                }
                return Err(error);
            }
        }
    }
}

fn wire_id(id: u64) -> String {
    format!("scoutr-{id}")
}

fn model_key(model: &Value) -> Option<String> {
    let provider = model["provider"].as_str()?;
    let id = model["id"].as_str()?;
    (!provider.is_empty() && !provider.contains('/') && !id.is_empty())
        .then(|| format!("{provider}/{id}"))
}

pub(super) fn serve(local_mode: bool) -> io::Result<()> {
    let local = local::Selection::restore()?;
    if local.is_some() != local_mode {
        return Err(io::Error::other(
            "Missing or unexpected local Pi authorization.",
        ));
    }
    let (tx, rx) = mpsc::sync_channel(64);
    let host = tx.clone();
    std::thread::spawn(move || read_records(io::stdin().lock(), host, false));
    let exe = std::env::current_exe()?.canonicalize()?;
    Pump {
        rx,
        tx,
        exe,
        program: PathBuf::from(if cfg!(windows) { "pi.exe" } else { "pi" }),
        child: None,
        local,
        server: None,
        next_id: 0,
        models: vec![],
        levels: vec![],
        state: Value::Null,
        turn: None,
        queued: VecDeque::new(),
    }
    .run(io::stdout().lock())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::acp;

    fn workspace() -> (PathBuf, Value) {
        let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
        let server = crate::chat::scoutr_server(
            &exe,
            fm_mcp::Policy {
                read_only: true,
                proposals: true,
                fog_of_war: Some(fm_mcp::fog::FogOfWar::On),
            },
            &crate::chat::HostEnv {
                catalog: Some(PathBuf::from("!never run this")),
                ..Default::default()
            },
        );
        let session = json!({"mcpServers":[server]});
        (exe, session)
    }

    fn pump() -> Pump {
        let (tx, rx) = mpsc::sync_channel(64);
        let (exe, session) = workspace();
        let server = Server::from_session(&session, &exe).unwrap();
        Pump {
            rx,
            tx,
            exe,
            program: PathBuf::new(),
            child: None,
            local: None,
            server: Some(server),
            next_id: 1,
            models: vec![],
            levels: vec![],
            state: Value::Null,
            turn: Some(Turn {
                id: json!(9),
                rpc_id: 1,
                accepted: false,
                settled: None,
                error: false,
                deadline: Instant::now() + Duration::from_secs(5),
                tools: BTreeMap::new(),
            }),
            queued: VecDeque::new(),
        }
    }

    fn records(out: &[u8]) -> Vec<Value> {
        BufReader::new(out)
            .lines()
            .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
            .collect()
    }

    #[test]
    fn only_a_read_only_pinned_self_server_and_fixed_pi_tools_are_configured() {
        let (exe, session) = workspace();
        let server = Server::from_session(&session, &exe).unwrap();
        assert_eq!(
            server.config["mcpServers"][super::super::SERVER_NAME]["env"]["FM_SCOUTR_CATALOG"],
            "${FM_SCOUTR_CATALOG}"
        );
        assert_eq!(server.env["FM_SCOUTR_CATALOG"], "!never run this");
        assert!(!server.config.to_string().contains("never run this"));
        assert_eq!(
            server.accepts("mcp__scoutr_chat__game_state"),
            Some("game_state")
        );
        for tool in [
            "bash",
            "tool_search",
            "codemode",
            "mcp__filesystem__read",
            "mcp__scoutr_chat__game_inbox_mark",
            "mcp__scoutr_chat__server_fog_of_war_set",
        ] {
            assert!(server.accepts(tool).is_none());
        }
        let args = pi_args(Path::new("/profile only"));
        for opt in [
            "--no-extensions",
            "--no-approve",
            "--no-session",
            "--no-builtin-tools",
            "builtin:mcp",
            "--agent-dir",
            "mcp__scoutr_chat__*",
            "codemode,tool_search",
        ] {
            assert!(args.contains(&opt.into()));
        }
        for mutation in [
            ("args", json!(["mcp", "--fog", "on"])),
            ("args", json!(["mcp", "--read-only"])),
            (
                "args",
                json!(["mcp", "--read-only", "--fog", "off", "--nogate"]),
            ),
            ("command", json!("/foreign")),
            ("name", json!("foreign")),
            ("env", json!([{"name":"NODE_OPTIONS","value":"-r foreign"}])),
        ] {
            let mut reject = session.clone();
            reject["mcpServers"][0][mutation.0] = mutation.1;
            assert!(Server::from_session(&reject, &exe).is_err());
        }
    }

    #[test]
    fn rpc_fixture_streams_text_and_scoutr_receipts_until_settled_not_agent_end() {
        let mut p = pump();
        let mut out = vec![];
        let fixture = r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"Olá"}}
{"type":"tool_execution_start","toolCallId":"c1","toolName":"mcp__scoutr_chat__game_state","args":{}}
{"type":"tool_execution_end","toolCallId":"c1","toolName":"mcp__scoutr_chat__game_state","result":{"content":[{"type":"text","text":"ok"}]},"isError":false}
{"type":"agent_end"}
{"type":"agent_settled","aborted":false}
"#;
        let (send, recv) = mpsc::sync_channel(16);
        read_records(BufReader::new(fixture.as_bytes()), send, true);
        while let Ok(Input::Pi(event)) = recv.recv() {
            p.handle_pi(event, &mut out).unwrap();
        }
        // The model can settle before the RPC acknowledgment arrives.
        assert_eq!(records(&out).len(), 3);
        assert!(p.turn.is_some());
        p.handle_pi(json!({"type":"response","command":"prompt","id":"scoutr-1","success":true,"data":{"disposition":"started"}}),&mut out).unwrap();
        let rows = records(&out);
        for row in &rows[..3] {
            serde_json::from_value::<acp::SessionNotification>(row["params"].clone()).unwrap();
        }
        assert_eq!(rows[0]["params"]["update"]["content"]["text"], "Olá");
        assert_eq!(
            rows[2]["params"]["update"]["rawOutput"]["content"][0]["text"],
            "ok"
        );
        assert_eq!(
            rows[3],
            json!({"jsonrpc":"2.0","id":9,"result":{"stopReason":"end_turn"}})
        );
        assert!(p.turn.is_none());
    }

    #[test]
    fn provider_errors_cancelled_runs_and_foreign_tools_are_not_successful_replies() {
        for (error, aborted) in [(true, false), (false, true)] {
            let mut p = pump();
            let mut out = vec![];
            p.handle_pi(json!({"type":"response","command":"prompt","id":"scoutr-1","success":true,"data":{"disposition":"started"}}), &mut out).unwrap();
            if error {
                p.handle_pi(json!({"type":"message_end","message":{"role":"assistant","stopReason":"error","errorMessage":"private provider text"}}), &mut out).unwrap();
            }
            p.handle_pi(json!({"type":"agent_settled","aborted":aborted}), &mut out)
                .unwrap();
            let v = records(&out);
            if error {
                assert_eq!(v[0]["error"]["code"], -32603);
                assert!(!String::from_utf8_lossy(&out).contains("private provider text"));
            } else {
                assert_eq!(v[0]["result"]["stopReason"], "cancelled");
            }
        }
        let mut p = pump();
        assert!(
            p.handle_pi(
                json!({"type":"tool_execution_start","toolCallId":"x","toolName":"bash"}),
                &mut vec![]
            )
            .is_err()
        );
        let mut out = vec![];
        p.handle_host(
            json!({"id":4,"method":"bash","params":{"command":"forbidden"}}),
            &mut out,
        )
        .unwrap();
        assert_eq!(records(&out)[0]["error"]["code"], -32601);
    }

    #[cfg(unix)]
    #[test]
    fn fake_pi_process_receives_only_documented_rpc_and_closes_its_profile() {
        use std::os::unix::fs::PermissionsExt;
        let home = Temp::new().unwrap();
        let executable = home.0.join("pi-fixture");
        // A fixed test fixture, never a command from a prompt or provider.
        std::fs::write(&executable, r#"#!/bin/sh
agent=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "--version" ]; then printf '%s\n' '1.10.0'; exit 0; fi
  if [ "$1" = "--agent-dir" ]; then shift; agent="$1"; fi
  shift
done
[ -s "$agent/mcp.json" ] || exit 41
while IFS= read -r request; do
  case "$request" in
    *'"type":"get_state"'*'"id":"scoutr-2"'*)
      printf '%s\n' '{"type":"response","id":"scoutr-2","command":"get_state","success":true,"data":{"model":{"id":"fixture","provider":"test","reasoning":true},"thinkingLevel":"low"}}';;
    *'"type":"get_available_thinking_levels"'*'"id":"scoutr-3"'*)
      printf '%s\n' '{"type":"response","id":"scoutr-3","command":"get_available_thinking_levels","success":true,"data":{"levels":["off","low"]}}';;
    *'"type":"get_available_models"'*'"id":"scoutr-4"'*)
      printf '%s\n' '{"type":"response","id":"scoutr-4","command":"get_available_models","success":true,"data":{"models":[{"id":"fixture","provider":"test","reasoning":true}]}}';;
    *'"type":"prompt"'*'"id":"scoutr-5"'*)
      printf '%s\n' '{"type":"response","id":"scoutr-5","command":"prompt","success":true,"data":{"disposition":"started"}}'
      printf '%s\n' '{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"Resposta"}}'
      printf '%s\n' '{"type":"agent_settled","aborted":false}';;
    *) exit 42;;
  esac
done
"#).unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut p = pump();
        p.program = executable;
        p.turn = None;
        let (_, params) = workspace();
        let mut out = vec![];
        p.handle_host(
            json!({"method":"session/new","id":1,"params":params}),
            &mut out,
        )
        .unwrap();
        assert_eq!(records(&out)[0]["result"]["sessionId"], SESSION);
        assert!(
            p.config()[1]["options"]
                .as_array()
                .is_some_and(|options| options.len() == 2)
        );
        p.handle_host(
            json!({"method":"session/prompt","id":2,"params":{"sessionId":SESSION,
            "prompt":[{"type":"text","text":"Pergunta"}]}}),
            &mut out,
        )
        .unwrap();
        while p.turn.is_some() {
            let Input::Pi(event) = p.rx.recv_timeout(Duration::from_secs(2)).unwrap() else {
                panic!("Pi fixture exited");
            };
            p.handle_pi(event, &mut out).unwrap();
        }
        let profile = p.child.as_ref().unwrap()._temp.0.clone();
        let rows = records(&out);
        assert_eq!(rows[1]["params"]["update"]["content"]["text"], "Resposta");
        assert_eq!(rows[2]["result"]["stopReason"], "end_turn");
        drop(p);
        assert!(!profile.exists());
    }

    #[test]
    fn model_and_thinking_choices_use_the_current_model_and_acp_schema() {
        let mut p = pump();
        p.state = json!({"model":{"provider":"provider","id":"a/model","reasoning":true},"thinkingLevel":"medium"});
        p.models = vec![json!({"provider":"provider","id":"b"})];
        p.levels = vec!["off".into(), "medium".into()];
        let response = serde_json::from_value::<acp::NewSessionResponse>(
            json!({"sessionId":SESSION,"configOptions":p.config()}),
        )
        .unwrap();
        assert_eq!(response.config_options.unwrap().len(), 2);
        p.state["model"]["reasoning"] = json!(false);
        assert_eq!(p.config().len(), 1);
    }
}
