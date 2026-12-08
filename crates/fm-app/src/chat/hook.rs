//! The gate Antigravity (`agy acp`) runs before every tool call.
//!
//! `agy` takes no tool options over ACP, and with the user's own settings it may run shell, file,
//! web and MCP tools without a permission request (`toolPermission: "always-proceed"`). It does
//! run the `PreToolUse` hooks of `<workspace>/.agents/hooks.json` before each call, whatever those
//! settings say, and a hook that answers `deny` stops the call before it runs. The Chat's working
//! directory is its own (`super::work_dir`), so it installs a hook there that runs this executable
//! as `fm-scoutr acp-gate <server>`: Scoutr's read-only tools are allowed, its write tools always
//! ask the user, and everything else is denied.
//!
//! A hook that fails to load or crashes may let a call through; the client's own stop on a call
//! that runs unasked (see `super::acp`) stays as the backstop.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::guard::Seen;

/// The first argument that starts this executable as the gate.
pub const GATE_COMMAND: &str = "acp-gate";
/// When set, the gate appends each call it sees and its answer to this file.
pub const GATE_TRACE_ENV: &str = "FM_SCOUTR_ACP_GATE_TRACE";

const HOOK_NAME: &str = "scoutr-chat-gate";
#[cfg(unix)]
const SCRIPT: &str = "scoutr-gate";
#[cfg(windows)]
const SCRIPT: &str = "scoutr-gate.cmd";

/// What the gate answers for one `PreToolUse` payload.
pub fn decide(payload: &Value, server: &str) -> Value {
    let name = payload
        .pointer("/toolCall/name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let seen = Seen {
        name: Some(name.to_owned()),
        ..Seen::default()
    };
    match seen.registered_tool_on(server) {
        Some(tool) if super::guard::is_read_only(&tool) => json!({"decision": "allow"}),
        Some(_) => json!({
            "decision": "force_ask",
            "reason": "Scoutr asks before every change to your save or game.",
        }),
        None => json!({
            "decision": "deny",
            "reason": format!("Scoutr's chat allows only the {server} tools."),
        }),
    }
}

/// Run the gate on stdin and stdout. An unreadable payload is denied.
pub fn run(server: &str) -> std::process::ExitCode {
    let mut input = String::new();
    let payload = io::stdin()
        .read_to_string(&mut input)
        .ok()
        .and_then(|_| serde_json::from_str::<Value>(&input).ok())
        .unwrap_or(Value::Null);
    let answer = decide(&payload, server);
    if let Some(path) = std::env::var_os(GATE_TRACE_ENV)
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let line = json!({"toolCall": payload.get("toolCall"), "answer": answer});
        let _ = writeln!(file, "{line}");
    }
    match writeln!(io::stdout().lock(), "{answer}") {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => std::process::ExitCode::FAILURE,
    }
}

/// Install the gate in `cwd/.agents`: `hooks.json`, and the script it runs, which starts `exe`.
/// `agy` runs a hook command only as a bare name or a `./` path, from the folder of `hooks.json`.
pub fn install(cwd: &Path, exe: &Path, server: &str) -> io::Result<PathBuf> {
    let dir = cwd.join(".agents");
    std::fs::create_dir_all(&dir)?;
    let hooks = json!({
        HOOK_NAME: {
            "PreToolUse": [{
                "matcher": "*",
                "hooks": [{"type": "command", "command": format!("./{SCRIPT}"), "timeout": 10}],
            }],
        },
    });
    std::fs::write(dir.join("hooks.json"), format!("{hooks:#}\n"))?;
    let script = dir.join(SCRIPT);
    std::fs::write(&script, script_text(exe, server))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(dir)
}

#[cfg(unix)]
fn script_text(exe: &Path, server: &str) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
    format!(
        "#!/bin/sh\nexec {} {GATE_COMMAND} {}\n",
        quote(&exe.to_string_lossy()),
        quote(server)
    )
}

#[cfg(windows)]
fn script_text(exe: &Path, server: &str) -> String {
    format!(
        "@\"{}\" {GATE_COMMAND} \"{server}\"\r\n",
        exe.to_string_lossy()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str) -> Value {
        json!({"hookEventName": "PreToolUse", "toolCall": {"id": "c", "name": name, "args": {}}})
    }

    #[test]
    fn only_scoutrs_tools_pass_the_gate() {
        let read = fm_mcp::tools::TOOLS.iter().find(|t| t.read_only).unwrap();
        let answer = decide(
            &call(&format!("mcp_scoutr-chat_{}", read.name)),
            "scoutr-chat",
        );
        assert_eq!(answer["decision"], "allow");
        let propose = decide(&call("mcp_scoutr-chat_chat_propose"), "scoutr-chat");
        assert_eq!(propose["decision"], "allow");
        if let Some(write) = fm_mcp::tools::TOOLS.iter().find(|t| !t.read_only) {
            let answer = decide(
                &call(&format!("mcp_scoutr-chat_{}", write.name)),
                "scoutr-chat",
            );
            assert_eq!(answer["decision"], "force_ask");
        }
        for name in [
            "read_file",
            "run_command",
            "search_web",
            "mcp_playwright_browser_navigate",
            "mcp_scoutr-chat_shell",
            "scoutr-chat: server_status",
            "",
        ] {
            assert_eq!(
                decide(&call(name), "scoutr-chat")["decision"],
                "deny",
                "{name}"
            );
        }
        assert_eq!(decide(&Value::Null, "scoutr-chat")["decision"], "deny");
    }

    #[cfg(unix)]
    #[test]
    fn the_install_writes_a_hook_that_runs_this_executable() {
        let cwd = std::env::temp_dir().join(format!("scoutr-gate-test-{}", std::process::id()));
        let dir = install(&cwd, Path::new("/opt/it's/fm-scoutr"), "scoutr-chat").unwrap();
        let hooks: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("hooks.json")).unwrap())
                .unwrap();
        let handler = &hooks[HOOK_NAME]["PreToolUse"][0];
        assert_eq!(handler["matcher"], "*");
        assert_eq!(handler["hooks"][0]["command"], "./scoutr-gate");
        let script = std::fs::read_to_string(dir.join(SCRIPT)).unwrap();
        assert_eq!(
            script,
            "#!/bin/sh\nexec '/opt/it'\\''s/fm-scoutr' acp-gate 'scoutr-chat'\n"
        );
        std::fs::remove_dir_all(cwd).unwrap();
    }
}
