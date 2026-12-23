//! The Chat: a conversation with a chat agent (Claude, Codex, Gemini or any other ACP agent the
//! user already has installed and logged in), which reads the save and the game through Scoutr's
//! own tool registry.
//!
//! The window starts the agent over ACP ([`acp`]) and hands it one MCP server: this same
//! executable run as `fm-scoutr mcp`, under a [`fm_mcp::Policy`] that pins the user's fog of war
//! and, unless the user allows it, hides every write tool. Login and billing stay with the
//! agent's own CLI.

pub mod acp;
pub mod commands;
#[cfg(test)]
mod fake_agent;
pub mod guard;
pub mod hook;
pub mod manager;
pub mod pi;
pub mod propose;
pub mod thread;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use fm_mcp::Policy;
use fm_mcp::fog::FogOfWar;
use serde::{Deserialize, Serialize};

pub use manager::{
    AgentStatus, ChatHandle, ChatRuntime, ConfigChoice, ConfigOptionValue, ConversationSummaryDto,
    RuntimeConfig, RuntimeEvent, RuntimeSnapshot, SaveScope, SessionStatus,
    available_agents_status,
};

/// The first argument that makes `fm-scoutr` serve MCP on stdio instead of opening a window.
pub const MCP_COMMAND: &str = "mcp";
const READ_ONLY_FLAG: &str = "--read-only";
const PROPOSALS_FLAG: &str = "--proposals";
const FOG_FLAG: &str = "--fog";

/// The environment variable the Claude agent reads its API key from. The Chat only checks that it
/// is set; the key itself never passes through Scoutr.
pub const CLAUDE_API_KEY_ENV: &str = "ANTHROPIC_API_KEY";

/// Language for built-in prompt expansions, error messages, and the agent's fallback language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Portuguese,
}

impl Language {
    pub fn instruction_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Portuguese => "Portuguese (Portugal)",
        }
    }
}

/// How Claude authenticates when selected. Scoutr never stores any credential.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeLogin {
    #[default]
    Subscription,
    ApiKey,
}

/// User-facing Chat preferences. Never stores credentials.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatPreferences {
    /// A preset id (`opencode`, `claude`, `codex`, `gemini`, `pi`) or `custom`.
    pub agent: String,
    /// The ACP command for the `custom` agent, as typed.
    pub custom_command: String,
    /// The agent may propose writes through `chat_propose`.
    pub proposals: bool,
    pub claude_login: ClaudeLogin,
    /// Import validated Pi model metadata only. Approval is never persisted.
    pub pi_local: bool,
    /// The last model, effort and speed chosen, per agent: agent id → option id → value id.
    pub choices: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for ChatPreferences {
    fn default() -> Self {
        Self {
            agent: "opencode".to_owned(),
            custom_command: String::new(),
            proposals: true,
            claude_login: ClaudeLogin::default(),
            pi_local: false,
            choices: BTreeMap::new(),
        }
    }
}

/// A chat agent Scoutr knows how to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// Added to the agent's environment.
    pub env: &'static [(&'static str, &'static str)],
    /// How the user logs in when the agent reports that a login is required.
    pub login_hint: &'static str,
    /// How this agent is kept to Scoutr's tools when the session starts.
    pub fence: Fence,
}

/// What a preset can do, beyond the client's own refusal, to keep an agent off its built-in
/// tools. Each is what that adapter's published source reads; see `guard` for the refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fence {
    /// OpenCode (`opencode acp`): writes `<cwd>/opencode.json` with hard `policies` denying
    /// `mcp.use`, `skill.use`, `plugin.use`, `websearch.use`, and `tool.use` outside `scoutr-chat`,
    /// ordered `permissions` denying `*` while allowing read-only `scoutr-chat_*` tools (and
    /// asking on writes), plus explicit `disabled: true` stubs for every personal MCP server from
    /// `opencode --standalone debug config`. Pins session mode to `"build"`.
    OpenCode,
    /// `claude-agent-acp` passes `_meta.claudeCode.options` to the Claude Agent SDK: `tools: []`
    /// removes every built-in tool, `strictMcpConfig` hides every MCP server the user added to
    /// Claude (user settings, `.mcp.json`, plugins), and `allowedTools` lets read-only Scoutr
    /// tools run without a prompt. The session also switches to the `default` ("Manual") mode: the user's own
    /// settings may start Claude in `auto`, where its classifier, not the user, approves a write.
    ClaudeOptions,
    /// Codex: its `read-only` mode, and a `CODEX_CONFIG` ([`codex_config`]) that switches off its
    /// own tools and every MCP server the user added to Codex, so a call to one never runs
    /// unasked; in `read-only` Codex runs an MCP tool without asking.
    Codex,
    /// Antigravity (`agy`): a `PreToolUse` hook in the working directory (see [`hook`]) that
    /// denies every tool but Scoutr's before it runs. `agy` takes no tool options over ACP, and
    /// the user's own settings may let it run any tool without a permission request.
    Antigravity,
    /// A custom command: nothing at the start, only the client's refusal and its stop on a call
    /// that runs unasked. The panel says so.
    None,
    /// A fixed Pi RPC adapter with its own tools disabled.
    Pi,
}

/// The OpenCode primary agent mode pinned by Scoutr so custom agents cannot loosen permissions.
const OPENCODE_MODE: &str = "build";

/// The Claude mode that asks before every tool not already allowed.
const CLAUDE_ASKING_MODE: &str = "default";

/// Claude Code's own tools, refused again by name in case an older adapter ignores `tools`.
const CLAUDE_BUILT_IN_TOOLS: &[&str] = &[
    "Agent",
    "Bash",
    "BashOutput",
    "Edit",
    "Glob",
    "Grep",
    "KillShell",
    "MultiEdit",
    "NotebookEdit",
    "Read",
    "Skill",
    "Task",
    "TodoWrite",
    "WebFetch",
    "WebSearch",
    "Write",
];

/// The Codex mode the Chat starts in: no writes, and no network from its sandbox.
const CODEX_MODE: &str = "read-only";

/// Codex feature flags the Chat switches off: its shell, web search, sub-agents, image viewer and
/// generator, JavaScript runner, patch tool and ChatGPT apps (`codex_apps`, which may include a
/// desktop app with its own `exec_command`). Codex ignores a flag it does not know, but says so
/// as the answer's first text when a conversation resumes, so only current names are listed: the
/// image viewer is `view_image`, which Codex renamed from `view_image_tool`.
const CODEX_FEATURES_OFF: &[&str] = &[
    "shell_tool",
    "unified_exec",
    "web_search_request",
    "view_image",
    "image_generation",
    "multi_agent",
    "js_repl",
    "apply_patch_freeform",
    "apps",
    "connectors",
];

/// An MCP server the user added to their agent, as much of it as switching it off needs: its
/// name and where it runs. Its arguments, environment and headers are never read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OwnServer {
    pub name: String,
    /// `command` for a stdio server, `url` for an HTTP one.
    pub transport: (&'static str, String),
}

/// The JSON `<cwd>/opencode.json` Scoutr writes before starting `opencode acp`:
///
/// - `policies`: binary, non-overridable layer blocking every user MCP server (`mcp.use`), user
///   skill (`skill.use`), plugin (`plugin.use`), web search (`websearch.use`), and non-Scoutr tool
///   (`tool.use`), with allow exceptions only for `server` and `<server>_*`.
/// - `permissions`: ordered per-agent rules (last match wins) denying `*` (hiding built-in tools
///   from the model), asking on `<server>_*` writes, and allowing read-only Scoutr tools (plus
///   `chat_propose`).
/// - `mcp.servers`: belt-and-suspenders `disabled: true` stubs for every personal MCP server the
///   user configured in OpenCode (never containing secrets, arguments, or real commands).
pub fn opencode_config(server: &str, servers: &[OwnServer]) -> serde_json::Value {
    let tool_glob = format!("{server}_*");
    let mut permissions = vec![
        serde_json::json!({ "action": "*", "resource": "*", "effect": "deny" }),
        serde_json::json!({ "action": &tool_glob, "resource": "*", "effect": "ask" }),
    ];
    for name in fm_mcp::tools::TOOLS
        .iter()
        .filter(|tool| tool.read_only)
        .map(|tool| tool.name)
        .chain([propose::NAME])
    {
        permissions.push(serde_json::json!({
            "action": format!("{server}_{name}"),
            "resource": "*",
            "effect": "allow",
        }));
    }

    let policies = serde_json::json!([
        { "action": "mcp.use", "resource": "*", "effect": "deny" },
        { "action": "mcp.use", "resource": server, "effect": "allow" },
        { "action": "skill.use", "resource": "*", "effect": "deny" },
        { "action": "plugin.use", "resource": "*", "effect": "deny" },
        { "action": "websearch.use", "resource": "*", "effect": "deny" },
        { "action": "tool.use", "resource": "*", "effect": "deny" },
        { "action": "tool.use", "resource": &tool_glob, "effect": "allow" },
    ]);

    let mut config = serde_json::json!({
        "$schema": "https://opencode.ai/config.json",
        "policies": policies,
        "permissions": permissions,
    });

    let disabled: serde_json::Map<String, serde_json::Value> = servers
        .iter()
        .filter(|s| s.name != server)
        .map(|s| {
            (
                s.name.clone(),
                serde_json::json!({
                    "type": "local",
                    "command": ["false"],
                    "disabled": true,
                }),
            )
        })
        .collect();
    if !disabled.is_empty() {
        config["mcp"] = serde_json::json!({ "servers": disabled });
    }
    config
}

/// Extract only the configured MCP server names from `opencode debug config` output (a JSON array
/// of `{type, path, info}` documents) or a single config object. Commands, URLs, environment
/// variables, headers and secrets are never read or retained.
pub fn parse_opencode_servers(json: &str) -> Result<Vec<OwnServer>, serde_json::Error> {
    let root: serde_json::Value = serde_json::from_str(json)?;
    let mut names = BTreeSet::new();

    let mut collect_from_info = |info: &serde_json::Value| {
        let Some(servers) = info
            .pointer("/mcp/servers")
            .or_else(|| info.get("servers"))
            .and_then(serde_json::Value::as_object)
        else {
            return;
        };
        for (name, entry) in servers {
            let already_disabled = entry
                .get("disabled")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            if !already_disabled && name != SERVER_NAME {
                names.insert(name.clone());
            }
        }
    };

    match &root {
        serde_json::Value::Array(docs) => {
            for doc in docs {
                if doc.get("type").and_then(serde_json::Value::as_str) == Some("document")
                    && let Some(info) = doc.get("info")
                {
                    collect_from_info(info);
                }
            }
        }
        serde_json::Value::Object(_) => collect_from_info(&root),
        _ => {}
    }

    Ok(names
        .into_iter()
        .map(|name| OwnServer {
            name,
            transport: ("type", "local".to_owned()),
        })
        .collect())
}

/// The JSON `codex-acp` merges into every session's Codex config: the features above off, web
/// search disabled, and each of `servers` (the MCP servers the user added to Codex) disabled.
/// A server may come from a layer other than the user's `config.toml` (a plugin), where a bare
/// `enabled = false` is an entry with no transport that Codex refuses to load; the command or
/// URL makes it a whole entry, which is never started.
pub fn codex_config(servers: &[OwnServer]) -> String {
    let features: serde_json::Map<String, serde_json::Value> = CODEX_FEATURES_OFF
        .iter()
        .map(|feature| ((*feature).to_owned(), serde_json::Value::Bool(false)))
        .collect();
    let disabled: serde_json::Map<String, serde_json::Value> = servers
        .iter()
        .filter(|server| server.name != SERVER_NAME)
        .map(|server| {
            let (key, value) = &server.transport;
            (
                server.name.clone(),
                serde_json::json!({"enabled": false, *key: value}),
            )
        })
        .collect();
    let mut config = serde_json::json!({"features": features, "web_search": "disabled"});
    if !disabled.is_empty() {
        config["mcp_servers"] = serde_json::Value::Object(disabled);
    }
    config.to_string()
}

/// The enabled servers in `codex mcp list --json`, with the command or URL each runs. One that is
/// already off, or whose transport is neither, is left alone.
pub fn parse_codex_servers(json: &str) -> Result<Vec<OwnServer>, serde_json::Error> {
    #[derive(serde::Deserialize)]
    struct Transport {
        command: Option<String>,
        url: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Server {
        name: String,
        #[serde(default = "enabled")]
        enabled: bool,
        transport: Option<Transport>,
    }
    fn enabled() -> bool {
        true
    }
    let servers: Vec<Server> = serde_json::from_str(json)?;
    Ok(servers
        .into_iter()
        .filter(|server| server.enabled)
        .filter_map(|server| {
            let transport = server.transport?;
            let transport = match (transport.command, transport.url) {
                (Some(command), _) => ("command", command),
                (None, Some(url)) => ("url", url),
                (None, None) => return None,
            };
            Some(OwnServer {
                name: server.name,
                transport,
            })
        })
        .collect())
}

/// The agents in the ACP registry that most users already have. The adapters come from the
/// protocol project's own npm scope.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "opencode",
        label: "OpenCode",
        program: "opencode",
        args: &["acp"],
        env: &[],
        login_hint: "Run `opencode auth login` in a terminal.",
        fence: Fence::OpenCode,
    },
    Preset {
        id: "claude",
        label: "Claude",
        program: "npx",
        args: &["-y", "@agentclientprotocol/claude-agent-acp"],
        env: &[],
        login_hint: "Run `claude` once in a terminal and log in.",
        fence: Fence::ClaudeOptions,
    },
    Preset {
        id: "codex",
        label: "Codex (ChatGPT)",
        program: "npx",
        args: &["-y", "@agentclientprotocol/codex-acp"],
        env: &[],
        login_hint: "Run `codex login` once in a terminal and sign in with ChatGPT.",
        fence: Fence::Codex,
    },
    Preset {
        id: "gemini",
        label: "Gemini (Antigravity)",
        program: "agy",
        // `--sandbox` restricts its terminal; the hook (see `Fence::Antigravity`) keeps it to
        // Scoutr's tools.
        args: &["acp", "--sandbox"],
        env: &[],
        login_hint: "Run `agy` once in a terminal and log in with Google.",
        fence: Fence::Antigravity,
    },
    Preset {
        id: "pi",
        label: "Pi",
        program: "pi",
        args: &[],
        env: &[],
        login_hint: "Set an API key for your Pi model provider in the environment where Scoutr starts. Pi's personal settings and sign-ins are not loaded.",
        fence: Fence::Pi,
    },
];

impl Preset {
    /// How to start the agent, switching off `servers`, the MCP servers the user added to the
    /// agent itself (see [`Preset::list_own_servers`]).
    pub fn launch(&self, servers: &[OwnServer]) -> acp::Launch {
        let mut env: Vec<(String, String)> = self
            .env
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        if self.fence == Fence::Codex {
            env.push(("CODEX_CONFIG".to_owned(), codex_config(servers)));
        }
        acp::Launch {
            program: program_name(self.program),
            args: self.args.iter().map(|arg| (*arg).to_owned()).collect(),
            env,
            unset: Vec::new(),
        }
    }

    /// Prepare the working directory before the agent starts in it, without a separate user MCP
    /// server list (equivalent to [`Preset::prepare_work_dir_with_servers`] with `&[]`).
    pub fn prepare_work_dir(&self, cwd: &Path, exe: &Path) -> std::io::Result<()> {
        self.prepare_work_dir_with_servers(cwd, exe, &[])
    }

    /// Prepare the working directory before the agent starts in it:
    /// - [`Fence::Antigravity`]: installs `.agents/hooks.json` + gate script running `exe`.
    /// - [`Fence::OpenCode`]: writes `<cwd>/opencode.json` with hard policies, tool permissions,
    ///   and explicit `disabled: true` stubs for `servers`.
    pub fn prepare_work_dir_with_servers(
        &self,
        cwd: &Path,
        exe: &Path,
        servers: &[OwnServer],
    ) -> std::io::Result<()> {
        match self.fence {
            Fence::Antigravity => {
                hook::install(cwd, exe, SERVER_NAME)?;
            }
            Fence::OpenCode => {
                std::fs::create_dir_all(cwd)?;
                let config = opencode_config(SERVER_NAME, servers);
                let mut text =
                    serde_json::to_string_pretty(&config).map_err(std::io::Error::other)?;
                text.push('\n');
                std::fs::write(cwd.join("opencode.json"), text)?;
            }
            Fence::ClaudeOptions | Fence::Codex | Fence::None | Fence::Pi => {}
        }
        Ok(())
    }

    /// Whether this preset must list the user's own MCP servers before starting, so they can be
    /// switched off in its launch or working-directory configuration.
    pub fn needs_own_servers(&self) -> bool {
        matches!(self.fence, Fence::Codex | Fence::OpenCode)
    }

    /// The MCP servers the user added to this agent, which [`Preset::launch`] or
    /// [`Preset::prepare_work_dir_with_servers`] switches off. Only server names (and for Codex,
    /// bare command/URL) are read; secrets, headers and environment variables are never inspected.
    pub fn list_own_servers(&self) -> std::io::Result<Vec<OwnServer>> {
        match self.fence {
            Fence::Codex => {
                let output = std::process::Command::new(program_name(self.program))
                    .args(self.args)
                    .args(["cli", "mcp", "list", "--json"])
                    .stdin(std::process::Stdio::null())
                    .output()?;
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let detail = strip_npm_notices(&stderr);
                    return Err(std::io::Error::other(format!(
                        "`codex mcp list` failed: {detail}"
                    )));
                }
                parse_codex_servers(&String::from_utf8_lossy(&output.stdout))
                    .map_err(std::io::Error::other)
            }
            Fence::OpenCode => {
                let output = std::process::Command::new(program_name(self.program))
                    .args(["--standalone", "debug", "config"])
                    .stdin(std::process::Stdio::null())
                    .output()?;
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                    return Err(std::io::Error::other(format!(
                        "`opencode debug config` failed: {stderr}"
                    )));
                }
                parse_opencode_servers(&String::from_utf8_lossy(&output.stdout))
                    .map_err(std::io::Error::other)
            }
            _ => Ok(Vec::new()),
        }
    }

    /// The `session/new` request for this agent: Scoutr's server (see [`scoutr_server`]), and
    /// whatever this agent reads to stay on it.
    pub fn session(
        &self,
        cwd: PathBuf,
        server: acp::McpServerStdio,
        instructions: Option<String>,
    ) -> acp::SessionSetup {
        let allowed_server = server.name.clone();
        let (meta, mode) = match self.fence {
            Fence::OpenCode => (None, Some(OPENCODE_MODE.to_owned())),
            Fence::ClaudeOptions => (
                Some(claude_options(&allowed_server)),
                Some(CLAUDE_ASKING_MODE.to_owned()),
            ),
            Fence::Codex => (None, Some(CODEX_MODE.to_owned())),
            Fence::Antigravity | Fence::None | Fence::Pi => (None, None),
        };
        acp::SessionSetup {
            cwd,
            servers: vec![server],
            instructions,
            meta,
            mode,
            allowed_server,
            stop_unasked: if self.fence == Fence::Antigravity {
                acp::StopUnasked::OnFinish
            } else {
                acp::StopUnasked::OnStart
            },
            resume: None,
        }
    }
}

/// `_meta` for `claude-agent-acp`: no built-in tools, and Scoutr's read-only tools without a
/// prompt. A write tool, offered only when the policy allows writes, still asks every time.
fn claude_options(server: &str) -> acp::Meta {
    let allowed: Vec<String> = fm_mcp::tools::TOOLS
        .iter()
        .filter(|tool| tool.read_only)
        .map(|tool| tool.name)
        .chain([propose::NAME])
        .map(|name| format!("mcp__{server}__{name}"))
        .collect();
    let options = serde_json::json!({
        "claudeCode": {
            "options": {
                "tools": [],
                // Only the servers the session passes; the user's own stay out of the chat.
                "strictMcpConfig": true,
                "allowedTools": allowed,
                "disallowedTools": CLAUDE_BUILT_IN_TOOLS,
            },
        },
        // The adapter's older switch for the same thing.
        "disableBuiltInTools": true,
    });
    match options {
        serde_json::Value::Object(map) => map,
        _ => unreachable!("a JSON object literal"),
    }
}

/// Drop `npm notice` chatter from `npx` stderr so the agent's real error leads.
fn strip_npm_notices(stderr: &str) -> String {
    let useful: Vec<&str> = stderr
        .lines()
        .filter(|line| !line.trim_start().starts_with("npm notice"))
        .collect();
    let joined = useful.join("\n").trim().to_owned();
    if joined.is_empty() {
        stderr.trim().to_owned()
    } else {
        joined
    }
}

/// `npx` is a batch file on Windows, which `Command` finds only by its full name.
pub(crate) fn program_name(program: &str) -> String {
    if cfg!(windows) && program == "npx" {
        "npx.cmd".to_owned()
    } else {
        program.to_owned()
    }
}

/// The preset for a custom ACP command, which has no fence of its own.
pub const CUSTOM: Preset = Preset {
    id: "custom",
    label: "Custom",
    program: "",
    args: &[],
    env: &[],
    login_hint: "Log in with the agent's own command, then try again.",
    fence: Fence::None,
};

/// Split a custom command into its program and arguments, the way a shell would quote them but
/// without a shell: nothing is expanded or run but the program itself.
pub fn custom_launch(command: &str) -> Result<acp::Launch, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next() {
                Some(next) => word.push(next),
                None => return Err("the command ends in a backslash".into()),
            },
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                in_word = true;
            }
            (None, '\\') => match chars.next() {
                Some(next) => {
                    word.push(next);
                    in_word = true;
                }
                None => return Err("the command ends in a backslash".into()),
            },
            (None, c) if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            (None, c) => {
                word.push(c);
                in_word = true;
            }
        }
    }
    if quote.is_some() {
        return Err("a quote is not closed".into());
    }
    if in_word {
        words.push(word);
    }
    let mut words = words.into_iter();
    let program = words.next().ok_or("the command is empty")?;
    Ok(acp::Launch {
        program: program_name(&program),
        args: words.collect(),
        env: Vec::new(),
        unset: Vec::new(),
    })
}

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|preset| preset.id == id)
}

/// The arguments that start this executable as the Chat's MCP server under `policy`.
pub fn mcp_args(policy: Policy) -> Vec<String> {
    let mut args = vec![MCP_COMMAND.to_owned()];
    if policy.read_only {
        args.push(READ_ONLY_FLAG.to_owned());
    }
    if policy.proposals {
        args.push(PROPOSALS_FLAG.to_owned());
    }
    if let Some(mode) = policy.fog_of_war.filter(|mode| *mode != FogOfWar::Unset) {
        args.extend([FOG_FLAG.to_owned(), mode.as_str().to_owned()]);
    }
    args
}

/// Read the policy back from the arguments after [`MCP_COMMAND`]. An unknown argument is an
/// error, so a typo can never quietly lift a limit.
pub fn parse_mcp_args(args: &[String]) -> Result<Policy, String> {
    let mut policy = Policy::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            READ_ONLY_FLAG => policy.read_only = true,
            PROPOSALS_FLAG => policy.proposals = true,
            FOG_FLAG => {
                let value = args.next().ok_or("--fog needs on or off")?;
                policy.fog_of_war = Some(
                    FogOfWar::parse(value).ok_or(format!("--fog {value:?} is not on or off"))?,
                );
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(policy)
}

/// Serve MCP on stdio when the process was started as `fm-scoutr mcp ...`, or answer one
/// Antigravity hook call as `fm-scoutr acp-gate <server>` (see [`hook`]). Returns `None` for a
/// normal window start. Nothing may print to stdout before this runs.
pub fn serve_if_asked() -> Option<std::process::ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (first, rest) = args.split_first()?;
    if first == hook::GATE_COMMAND {
        return Some(match rest {
            [server] => hook::run(server),
            _ => {
                eprintln!("fm-scoutr {}: expected one server name", hook::GATE_COMMAND);
                std::process::ExitCode::FAILURE
            }
        });
    }
    if first == pi::COMMAND {
        return Some(
            match if rest.is_empty() || rest == [pi::local::FLAG] {
                pi::serve(!rest.is_empty())
            } else {
                Err(std::io::Error::other("unexpected Pi adapter argument"))
            } {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("fm-scoutr Pi: {error}");
                    std::process::ExitCode::FAILURE
                }
            },
        );
    }
    if first != MCP_COMMAND {
        return None;
    }
    let policy = match parse_mcp_args(rest) {
        Ok(policy) => policy,
        Err(error) => {
            eprintln!("fm-scoutr mcp: {error}");
            return Some(std::process::ExitCode::FAILURE);
        }
    };
    Some(
        match fm_mcp::serve_with(std::io::stdin().lock(), std::io::stdout().lock(), policy) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("fm-scoutr mcp: {error}");
                std::process::ExitCode::FAILURE
            }
        },
    )
}

/// The settings the window and its MCP child must agree on, passed as the child's environment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostEnv {
    pub saves: Option<String>,
    pub catalog: Option<PathBuf>,
    pub bridge_addr: Option<String>,
}

impl HostEnv {
    fn variables(&self) -> Vec<acp::EnvVariable> {
        let mut env = Vec::new();
        if let Some(saves) = &self.saves {
            env.push(acp::EnvVariable::new("FM_SCOUTR_SAVES", saves.clone()));
        }
        if let Some(catalog) = &self.catalog {
            env.push(acp::EnvVariable::new(
                "FM_SCOUTR_CATALOG",
                catalog.display().to_string(),
            ));
        }
        if let Some(addr) = &self.bridge_addr {
            env.push(acp::EnvVariable::new("FM_BRIDGE_ADDR", addr.clone()));
        }
        env
    }
}

/// The name of the Chat's MCP server. Not `fm-scoutr`, the name users register the unrestricted
/// server under, so the agent shows two sets of tools rather than one silently replacing the
/// other.
pub const SERVER_NAME: &str = "scoutr-chat";

/// The MCP server entry for `session/new`: this executable, as `fm-scoutr mcp`.
pub fn scoutr_server(exe: &Path, policy: Policy, env: &HostEnv) -> acp::McpServerStdio {
    acp::McpServerStdio::new(SERVER_NAME, exe)
        .args(mcp_args(policy))
        .env(env.variables())
}

/// An empty folder the Chat owns, used as the agent's working directory. Chat agents are coding
/// agents with their own file and shell tools; pointing them at a folder with nothing in it keeps
/// those tools away from the user's files.
pub fn work_dir(data_dir: &Path) -> std::io::Result<PathBuf> {
    let dir = data_dir.join("chat");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// What holds for the whole session: the agent hears it once, as its system prompt when it takes
/// one and with the first prompt otherwise.
mod fog_serde {
    use fm_mcp::fog::FogOfWar;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(
        value: &Option<FogOfWar>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(mode) => serializer.serialize_some(mode.as_str()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<FogOfWar>, D::Error> {
        let raw = Option::<String>::deserialize(deserializer)?;
        match raw.as_deref() {
            None => Ok(None),
            Some("unset") => Ok(Some(FogOfWar::Unset)),
            Some(other) => FogOfWar::parse(other)
                .map(Some)
                .ok_or_else(|| serde::de::Error::custom(format!("invalid fog_of_war: {other:?}"))),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    #[serde(default, with = "fog_serde")]
    pub fog_of_war: Option<FogOfWar>,
    pub read_only: bool,
    /// The agent has `chat_propose` (see [`propose`]).
    pub proposals: bool,
    /// The window's language: the answer's fallback when the user's own language is unclear.
    pub language: Option<String>,
}

impl Rules {
    pub fn instructions(&self) -> String {
        let mut lines = vec![
            format!("You are answering inside Scoutr, a Football Manager save browser. Use the {SERVER_NAME} tools to read the save (save_*) or the running game (game_*); do not use file, shell or web tools."),
            "Each user turn starts with a <scoutr-context> block: what the user is looking at in Scoutr when they ask. \"This player\" or \"here\" refers to it.".to_owned(),
        ];
        match self.fog_of_war {
            Some(FogOfWar::On) => lines.push("Fog of war is on: use only what the game shows the manager, never current or potential ability.".to_owned()),
            Some(FogOfWar::Off) => lines.push("Fog of war is off: full save data is allowed.".to_owned()),
            _ => {}
        }
        if self.proposals {
            lines.push(format!("You cannot change the save or the game. To suggest a change, call {} with the write tool and its arguments; the user reviews and applies it in Scoutr.", propose::NAME));
        } else if self.read_only {
            lines.push("This session is read-only. Suggest changes and tell the user to apply them in Scoutr's Manage view.".to_owned());
        }
        if let Some(language) = &self.language {
            lines.push(format!("Answer in the language the user writes in; when it is unclear, answer in {language}."));
        }
        lines.join("\n")
    }
}

/// What the user is looking at when they ask, sent with every prompt so the agent does not have to
/// guess which save or player "this" means.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    pub save: Option<PathBuf>,
    pub managed_club: Option<String>,
    pub in_game_date: Option<String>,
    /// The tab, and the person or club selected in it, as the window names them.
    pub view: Option<String>,
    pub selection: Option<String>,
}

impl Context {
    fn describe(&self) -> String {
        let mut lines = Vec::new();
        if let Some(save) = &self.save {
            lines.push(format!("Active save: {}", save.display()));
        }
        if let Some(club) = &self.managed_club {
            lines.push(format!("Managed club: {club}"));
        }
        if let Some(date) = &self.in_game_date {
            lines.push(format!("In-game date: {date}"));
        }
        if let Some(view) = &self.view {
            lines.push(format!("The user is on: {view}"));
        }
        if let Some(selection) = &self.selection {
            lines.push(format!("Selected: {selection}"));
        }
        lines.join("\n")
    }
}

/// The content blocks of one user turn: the session's instructions when the agent has not had
/// them yet, then the context, then what the user typed.
pub fn prompt_blocks(
    instructions: Option<&str>,
    context: &Context,
    question: &str,
) -> Vec<acp::ContentBlock> {
    let mut blocks = Vec::new();
    if let Some(instructions) = instructions {
        blocks
            .push(format!("<scoutr-instructions>\n{instructions}\n</scoutr-instructions>").into());
    }
    blocks.push(
        format!(
            "<scoutr-context>\n{}\n</scoutr-context>",
            context.describe()
        )
        .into(),
    );
    blocks.push(question.into());
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_arguments_round_trip() {
        for policy in [
            Policy::default(),
            Policy {
                read_only: true,
                fog_of_war: Some(FogOfWar::On),
                ..Policy::default()
            },
            Policy {
                read_only: false,
                fog_of_war: Some(FogOfWar::Off),
                ..Policy::default()
            },
            Policy {
                read_only: true,
                proposals: true,
                fog_of_war: Some(FogOfWar::On),
            },
        ] {
            let args = mcp_args(policy);
            assert_eq!(args[0], MCP_COMMAND);
            assert_eq!(parse_mcp_args(&args[1..]), Ok(policy));
        }
    }

    #[test]
    fn an_unknown_mcp_argument_is_refused() {
        assert!(parse_mcp_args(&["--readonly".to_owned()]).is_err());
        assert!(parse_mcp_args(&["--fog".to_owned(), "maybe".to_owned()]).is_err());
    }

    #[test]
    fn the_server_entry_carries_the_policy_and_environment() {
        let server = scoutr_server(
            Path::new("/opt/fm-scoutr"),
            Policy {
                read_only: true,
                fog_of_war: Some(FogOfWar::On),
                ..Policy::default()
            },
            &HostEnv {
                bridge_addr: Some("127.0.0.1:27127".into()),
                ..HostEnv::default()
            },
        );
        assert_eq!(server.name, SERVER_NAME);
        assert_eq!(server.args, ["mcp", "--read-only", "--fog", "on"]);
        assert_eq!(
            server.env,
            [acp::EnvVariable::new("FM_BRIDGE_ADDR", "127.0.0.1:27127")]
        );
    }

    fn texts(blocks: &[acp::ContentBlock]) -> Vec<&str> {
        blocks
            .iter()
            .map(|block| match block {
                acp::ContentBlock::Text(text) => text.text.as_str(),
                other => panic!("expected text, got {other:?}"),
            })
            .collect()
    }

    #[test]
    fn the_prompt_leads_with_the_context() {
        let context = Context {
            managed_club: Some("Sporting CP".into()),
            ..Context::default()
        };
        let blocks = prompt_blocks(None, &context, "Quem devo contratar?");
        let texts = texts(&blocks);
        assert_eq!(texts.len(), 2);
        assert!(texts[0].contains("Managed club: Sporting CP"));
        assert_eq!(texts[1], "Quem devo contratar?");
    }

    #[test]
    fn instructions_go_first_when_the_agent_has_not_had_them() {
        let rules = Rules {
            fog_of_war: Some(FogOfWar::On),
            read_only: true,
            proposals: false,
            language: Some("Portuguese (Portugal)".into()),
        };
        let instructions = rules.instructions();
        assert!(instructions.contains("Fog of war is on"));
        assert!(instructions.contains("read-only"));
        assert!(instructions.contains("Answer in the language the user writes in"));
        assert!(instructions.contains("answer in Portuguese (Portugal)."));
        let blocks = prompt_blocks(Some(&instructions), &Context::default(), "Olá");
        let texts = texts(&blocks);
        assert!(texts[0].starts_with("<scoutr-instructions>"));
        assert!(texts[1].starts_with("<scoutr-context>"));
    }

    fn setup(id: &str, policy: Policy) -> acp::SessionSetup {
        preset(id).unwrap().session(
            PathBuf::from("/data/chat"),
            scoutr_server(Path::new("/opt/fm-scoutr"), policy, &HostEnv::default()),
            None,
        )
    }

    #[test]
    fn claude_starts_without_its_own_tools() {
        let setup = setup("claude", Policy::default());
        assert_eq!(setup.allowed_server, SERVER_NAME);
        let options = &setup.meta.unwrap()["claudeCode"]["options"];
        assert_eq!(options["tools"], serde_json::json!([]));
        assert_eq!(options["strictMcpConfig"], true);
        let allowed: Vec<&str> = options["allowedTools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool.as_str().unwrap())
            .collect();
        assert!(allowed.contains(&"mcp__scoutr-chat__server_status"));
        // Writes are never pre-approved: each asks, and the user answers in the panel.
        let write = fm_mcp::tools::TOOLS
            .iter()
            .find(|tool| !tool.read_only)
            .unwrap();
        assert!(!allowed.contains(&format!("mcp__scoutr-chat__{}", write.name).as_str()));
        assert!(
            options["disallowedTools"]
                .as_array()
                .unwrap()
                .contains(&"Bash".into())
        );
    }

    #[test]
    fn codex_starts_read_only_without_its_tools_or_the_users_servers() {
        let codex = setup("codex", Policy::default());
        assert_eq!(codex.mode.as_deref(), Some("read-only"));
        assert_eq!(codex.meta, None);
        let servers = parse_codex_servers(
            r#"[{"name":"node_repl","enabled":true,"transport":{"type":"stdio","command":"/bin/node_repl","args":["--secret"],"env":{"TOKEN":"x"}}},
                {"name":"docs","enabled":true,"transport":{"type":"streamable_http","url":"https://example.test/mcp","bearer_token_env_var":"T"}},
                {"name":"scoutr-chat","enabled":true,"transport":{"type":"stdio","command":"fm-scoutr"}},
                {"name":"codex_app","enabled":false,"transport":{"type":"stdio","command":"/x"}}]"#,
        )
        .unwrap();
        let names: Vec<_> = servers.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, ["node_repl", "docs", "scoutr-chat"]);
        let launch = preset("codex").unwrap().launch(&servers);
        let (key, config) = &launch.env[0];
        assert_eq!(key, "CODEX_CONFIG");
        let config: serde_json::Value = serde_json::from_str(config).unwrap();
        assert_eq!(config["features"]["shell_tool"], false);
        assert_eq!(config["features"]["unified_exec"], false);
        // Off, with only what makes the entry whole: no arguments, environment or token.
        assert_eq!(
            config["mcp_servers"]["node_repl"],
            serde_json::json!({"enabled": false, "command": "/bin/node_repl"})
        );
        assert_eq!(
            config["mcp_servers"]["docs"],
            serde_json::json!({"enabled": false, "url": "https://example.test/mcp"})
        );
        assert!(config["mcp_servers"].get("codex_app").is_none());
        // The Chat's own server is the one the session adds, never switched off.
        assert!(config["mcp_servers"].get("scoutr-chat").is_none());
        let bare: serde_json::Value = serde_json::from_str(&codex_config(&[])).unwrap();
        assert!(bare.get("mcp_servers").is_none());
    }

    #[test]
    fn npm_notices_are_stripped_from_codex_stderr() {
        let raw = "npm notice run npx\nnpm notice run 'codex-acp' cli mcp list --json\nError: bad config\n";
        assert_eq!(strip_npm_notices(raw), "Error: bad config");
        assert_eq!(strip_npm_notices("npm notice only\n"), "npm notice only");
    }

    #[test]
    fn gemini_starts_through_agy_in_a_sandbox() {
        let gemini = preset("gemini").unwrap().launch(&[]);
        assert_eq!(gemini.program, "agy");
        assert_eq!(gemini.args, ["acp", "--sandbox"]);
        assert!(gemini.env.is_empty());
        let session = preset("gemini").unwrap().session(
            PathBuf::from("/data/chat"),
            scoutr_server(
                Path::new("/opt/fm-scoutr"),
                Policy::default(),
                &HostEnv::default(),
            ),
            None,
        );
        assert_eq!(session.stop_unasked, acp::StopUnasked::OnFinish);
        let cwd = std::env::temp_dir().join(format!("scoutr-agy-work-{}", std::process::id()));
        let exe = Path::new("/opt/fm-scoutr");
        preset("gemini")
            .unwrap()
            .prepare_work_dir(&cwd, exe)
            .unwrap();
        assert!(cwd.join(".agents/hooks.json").is_file());
        std::fs::remove_dir_all(&cwd).unwrap();
        preset("claude")
            .unwrap()
            .prepare_work_dir(&cwd, exe)
            .unwrap();
        assert!(!cwd.exists());
    }

    #[test]
    fn a_custom_command_is_split_without_a_shell() {
        let launch = custom_launch(r#"my-agent --acp "a b" 'c d' e\ f $HOME;rm"#).unwrap();
        assert_eq!(launch.program, "my-agent");
        assert_eq!(launch.args, ["--acp", "a b", "c d", "e f", "$HOME;rm"]);
        assert!(custom_launch("  ").is_err());
        assert!(custom_launch("agent 'open").is_err());
        let setup = CUSTOM.session(
            PathBuf::from("/tmp"),
            scoutr_server(Path::new("/x"), Policy::default(), &HostEnv::default()),
            None,
        );
        assert_eq!((setup.meta, setup.mode), (None, None));
        assert_eq!(setup.stop_unasked, acp::StopUnasked::OnStart);
    }

    #[test]
    fn opencode_is_first_preset_and_fences_via_opencode_json() {
        assert_eq!(PRESETS[0].id, "opencode");
        assert_eq!(PRESETS[0].label, "OpenCode");
        assert_eq!(PRESETS[0].program, "opencode");
        assert_eq!(PRESETS[0].args, ["acp"]);
        assert_eq!(PRESETS[0].fence, Fence::OpenCode);
        assert!(PRESETS[0].needs_own_servers());

        let launch = PRESETS[0].launch(&[]);
        assert_eq!(launch.program, "opencode");
        assert_eq!(launch.args, ["acp"]);

        let session = setup("opencode", Policy::default());
        assert_eq!(session.mode.as_deref(), Some("build"));
        assert_eq!(session.meta, None);
        assert_eq!(session.allowed_server, SERVER_NAME);
        assert_eq!(session.stop_unasked, acp::StopUnasked::OnStart);

        let servers = parse_opencode_servers(
            r#"[
              {
                "type": "document",
                "path": "/home/user/.config/opencode/opencode.json",
                "info": {
                  "mcp": {
                    "servers": {
                      "browse": {"type": "local", "command": ["/bin/browse"], "environment": {"SECRET": "never-read"}},
                      "fm-mcp": {"type": "local", "command": ["/bin/fm-mcp"]},
                      "rea": {"type": "remote", "url": "https://example.test", "headers": {"Authorization": "Bearer secret"}},
                      "already_off": {"type": "local", "command": ["x"], "disabled": true},
                      "scoutr-chat": {"type": "local", "command": ["fm-scoutr"]}
                    }
                  }
                }
              },
              {"type": "directory", "path": "/home/user/.config/opencode"}
            ]"#,
        )
        .unwrap();
        let names: Vec<_> = servers.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["browse", "fm-mcp", "rea"]);

        let cwd = std::env::temp_dir().join(format!("scoutr-opencode-work-{}", std::process::id()));
        PRESETS[0]
            .prepare_work_dir_with_servers(&cwd, Path::new("/opt/fm-scoutr"), &servers)
            .unwrap();
        let raw = std::fs::read_to_string(cwd.join("opencode.json")).unwrap();
        assert!(!raw.contains("never-read"));
        assert!(!raw.contains("Bearer secret"));
        let cfg: serde_json::Value = serde_json::from_str(&raw).unwrap();
        std::fs::remove_dir_all(&cwd).unwrap();

        let policies = cfg["policies"].as_array().unwrap();
        assert!(policies.contains(
            &serde_json::json!({"action": "mcp.use", "resource": "*", "effect": "deny"})
        ));
        assert!(policies.contains(
            &serde_json::json!({"action": "mcp.use", "resource": "scoutr-chat", "effect": "allow"})
        ));
        assert!(policies.contains(
            &serde_json::json!({"action": "skill.use", "resource": "*", "effect": "deny"})
        ));
        assert!(policies.contains(
            &serde_json::json!({"action": "plugin.use", "resource": "*", "effect": "deny"})
        ));
        assert!(policies.contains(
            &serde_json::json!({"action": "websearch.use", "resource": "*", "effect": "deny"})
        ));
        assert!(policies.contains(
            &serde_json::json!({"action": "tool.use", "resource": "*", "effect": "deny"})
        ));
        assert!(policies.contains(&serde_json::json!({"action": "tool.use", "resource": "scoutr-chat_*", "effect": "allow"})));

        let perms = cfg["permissions"].as_array().unwrap();
        assert_eq!(
            perms[0],
            serde_json::json!({"action": "*", "resource": "*", "effect": "deny"})
        );
        assert_eq!(
            perms[1],
            serde_json::json!({"action": "scoutr-chat_*", "resource": "*", "effect": "ask"})
        );
        assert!(perms.contains(&serde_json::json!({"action": "scoutr-chat_server_status", "resource": "*", "effect": "allow"})));
        assert!(perms.contains(&serde_json::json!({"action": "scoutr-chat_chat_propose", "resource": "*", "effect": "allow"})));
        if let Some(write) = fm_mcp::tools::TOOLS.iter().find(|t| !t.read_only) {
            assert!(!perms.contains(&serde_json::json!({
                "action": format!("scoutr-chat_{}", write.name),
                "resource": "*",
                "effect": "allow"
            })));
        }

        assert_eq!(cfg["mcp"]["servers"]["browse"]["disabled"], true);
        assert_eq!(cfg["mcp"]["servers"]["fm-mcp"]["disabled"], true);
        assert_eq!(cfg["mcp"]["servers"]["rea"]["disabled"], true);
        assert!(cfg["mcp"]["servers"].get("scoutr-chat").is_none());
    }

    #[test]
    fn rules_context_and_host_env_serialize_round_trip() {
        let rules = Rules {
            fog_of_war: Some(FogOfWar::On),
            read_only: true,
            proposals: true,
            language: Some("English".into()),
        };
        let encoded = serde_json::to_string(&rules).unwrap();
        assert_eq!(serde_json::from_str::<Rules>(&encoded).unwrap(), rules);
        let ctx = Context {
            save: Some(PathBuf::from("/saves/demo.fm")),
            managed_club: Some("Sporting CP".into()),
            ..Context::default()
        };
        let encoded = serde_json::to_string(&ctx).unwrap();
        assert_eq!(serde_json::from_str::<Context>(&encoded).unwrap(), ctx);
        let env = HostEnv {
            saves: Some("/saves".into()),
            catalog: Some(PathBuf::from("/data/catalog.sqlite")),
            bridge_addr: Some("localhost:9999".into()),
        };
        let encoded = serde_json::to_string(&env).unwrap();
        assert_eq!(serde_json::from_str::<HostEnv>(&encoded).unwrap(), env);
    }

    #[test]
    fn every_preset_has_a_distinct_id() {
        let mut ids: Vec<_> = PRESETS.iter().map(|preset| preset.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), PRESETS.len());
        assert!(preset("opencode").is_some());
        assert!(preset("codex").is_some());
    }
}
