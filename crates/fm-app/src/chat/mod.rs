//! The Chat: a conversation with a chat agent (Claude, Codex, Gemini or any other ACP agent the
//! user already has installed and logged in), which reads the save and the game through Scoutr's
//! own tool registry.
//!
//! The window starts the agent over ACP ([`acp`]) and hands it one MCP server: this same
//! executable run as `fm-scoutr mcp`, under a [`fm_mcp::Policy`] that pins the user's fog of war
//! and, unless the user allows it, hides every write tool. Login and billing stay with the
//! agent's own CLI.

// The window's Chat panel is the next slice; until then only `fm-scoutr mcp` and the tests use
// this module.
#![allow(dead_code)]

pub mod acp;

use std::path::{Path, PathBuf};

use fm_mcp::Policy;
use fm_mcp::fog::FogOfWar;
use serde_json::{Value, json};

/// The first argument that makes `fm-scoutr` serve MCP on stdio instead of opening a window.
pub const MCP_COMMAND: &str = "mcp";
const READ_ONLY_FLAG: &str = "--read-only";
const FOG_FLAG: &str = "--fog";

/// A chat agent Scoutr knows how to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// How the user logs in when the agent reports that a login is required.
    pub login_hint: &'static str,
}

/// The agents in the ACP registry that most users already have. The adapters come from the
/// protocol project's own npm scope.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "claude",
        label: "Claude",
        program: "npx",
        args: &["-y", "@agentclientprotocol/claude-agent-acp"],
        login_hint: "Run `claude` once in a terminal and log in.",
    },
    Preset {
        id: "codex",
        label: "Codex (ChatGPT)",
        program: "npx",
        args: &["-y", "@agentclientprotocol/codex-acp"],
        login_hint: "Run `codex login` once in a terminal and sign in with ChatGPT.",
    },
    Preset {
        id: "gemini",
        label: "Gemini",
        program: "gemini",
        args: &["--acp"],
        login_hint: "Run `gemini` once in a terminal and log in.",
    },
];

impl Preset {
    pub fn launch(&self) -> acp::Launch {
        acp::Launch {
            program: self.program.to_owned(),
            args: self.args.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }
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

/// Serve MCP on stdio when the process was started as `fm-scoutr mcp ...`. Returns `None` for a
/// normal window start. Nothing may print to stdout before this runs.
pub fn serve_if_asked() -> Option<std::process::ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (first, rest) = args.split_first()?;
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostEnv {
    pub saves: Option<String>,
    pub catalog: Option<PathBuf>,
    pub bridge_addr: Option<String>,
}

impl HostEnv {
    fn pairs(&self) -> Vec<(String, String)> {
        let mut env = Vec::new();
        if let Some(saves) = &self.saves {
            env.push(("FM_SCOUTR_SAVES".to_owned(), saves.clone()));
        }
        if let Some(catalog) = &self.catalog {
            env.push((
                "FM_SCOUTR_CATALOG".to_owned(),
                catalog.display().to_string(),
            ));
        }
        if let Some(addr) = &self.bridge_addr {
            env.push(("FM_BRIDGE_ADDR".to_owned(), addr.clone()));
        }
        env
    }
}

/// The MCP server entry for `session/new`: this executable, as `fm-scoutr mcp`.
pub fn scoutr_server(exe: &Path, policy: Policy, env: &HostEnv) -> acp::McpServer {
    acp::McpServer {
        // Not `fm-scoutr`, the name users register the unrestricted server under, so the
        // agent shows two sets of tools rather than one silently replacing the other.
        name: "scoutr-chat".to_owned(),
        command: exe.to_path_buf(),
        args: mcp_args(policy),
        env: env.pairs(),
    }
}

/// An empty folder the Chat owns, used as the agent's working directory. Chat agents are coding
/// agents with their own file and shell tools; pointing them at a folder with nothing in it keeps
/// those tools away from the user's files.
pub fn work_dir(data_dir: &Path) -> std::io::Result<PathBuf> {
    let dir = data_dir.join("chat");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// What the user is looking at when they ask, sent with every prompt so the agent does not have to
/// guess which save or player "this" means.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub save: Option<PathBuf>,
    pub managed_club: Option<String>,
    pub in_game_date: Option<String>,
    /// The tab, and the person or club selected in it, as the window names them.
    pub view: Option<String>,
    pub selection: Option<String>,
    pub fog_of_war: Option<FogOfWar>,
    pub read_only: bool,
    /// The language the window is shown in, so answers come back in it.
    pub language: Option<String>,
}

impl Context {
    fn describe(&self) -> String {
        let mut lines = vec![
            "You are answering inside Scoutr, a Football Manager save browser. Use the scoutr-chat tools to read the save (save_*) or the running game (game_*); do not use file or shell tools.".to_owned(),
        ];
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
        match self.fog_of_war {
            Some(FogOfWar::On) => lines.push("Fog of war is on: use only what the game shows the manager, never current or potential ability.".to_owned()),
            Some(FogOfWar::Off) => lines.push("Fog of war is off: full save data is allowed.".to_owned()),
            _ => {}
        }
        if self.read_only {
            lines.push("This session is read-only. Suggest changes and tell the user to apply them in Scoutr's Manage view.".to_owned());
        }
        if let Some(language) = &self.language {
            lines.push(format!("Answer in {language}."));
        }
        lines.join("\n")
    }
}

/// The content blocks of one user turn: the context first, then what the user typed.
pub fn prompt_blocks(context: &Context, question: &str) -> Vec<Value> {
    vec![
        json!({"type": "text", "text": format!("<scoutr-context>\n{}\n</scoutr-context>", context.describe())}),
        json!({"type": "text", "text": question}),
    ]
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
            },
            Policy {
                read_only: false,
                fog_of_war: Some(FogOfWar::Off),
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
            },
            &HostEnv {
                bridge_addr: Some("127.0.0.1:27127".into()),
                ..HostEnv::default()
            },
        );
        assert_eq!(server.args, ["mcp", "--read-only", "--fog", "on"]);
        assert_eq!(
            server.env,
            [("FM_BRIDGE_ADDR".to_owned(), "127.0.0.1:27127".to_owned())]
        );
    }

    #[test]
    fn the_prompt_leads_with_the_context() {
        let context = Context {
            managed_club: Some("Sporting CP".into()),
            fog_of_war: Some(FogOfWar::On),
            read_only: true,
            ..Context::default()
        };
        let blocks = prompt_blocks(&context, "Quem devo contratar?");
        let head = blocks[0]["text"].as_str().unwrap();
        assert!(head.contains("Managed club: Sporting CP"));
        assert!(head.contains("Fog of war is on"));
        assert!(head.contains("read-only"));
        assert_eq!(blocks[1]["text"], "Quem devo contratar?");
    }

    #[test]
    fn every_preset_has_a_distinct_id() {
        let mut ids: Vec<_> = PRESETS.iter().map(|preset| preset.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), PRESETS.len());
        assert!(preset("codex").is_some());
    }
}
