//! Which tool calls the Chat lets a chat agent make.
//!
//! A chat agent is a coding agent: besides the tools of the MCP servers the Chat gives it, it has
//! its own shell, file, web and sub-agent tools. The Chat wants only Scoutr's. Some agents can be
//! told so when the session starts (see `super::Preset`), others cannot, so the client also
//! refuses, without asking the user, every permission request for a tool that is not Scoutr's.
//! That refusal is the one guard that holds for every agent; the instructions the agent gets are
//! a hint, not a fence.
//!
//! How each adapter marks a tool from an MCP server (from their published sources and live probes):
//!
//! - OpenCode (`opencode acp`): normalizes MCP tools as `<server>_<tool>` (e.g.
//!   `scoutr-chat_server_status`) in `name` and/or `title` with kind `other` (not `execute`).
//! - Claude (`claude-agent-acp`): `_meta.claudeCode.toolName` is `mcp__<server>__<tool>`, a
//!   permission request carries `_meta.claudeCode.mcpServer.name`, and the title is
//!   `"<server>: <tool>"`.
//! - Codex (`codex-acp`): `rawInput` is `{server, tool, arguments}` and the title is
//!   `"<server>: <tool>"`. Its shell calls share the `execute` kind with MCP calls.
//! - Antigravity (`agy acp`): `name` is `mcp_<server>_<tool>` and the title is
//!   `"Run mcp_<server>_<tool>"`, kind `other`; `rawInput` holds only a summary. Its hook payload
//!   carries the same name (see `super::hook`).

use serde_json::Value;

use super::acp::{
    Meta, PermissionOption, PermissionOptionId, PermissionOptionKind, ToolCall, ToolCallUpdate,
    ToolKind,
};

/// What the client has learnt about one tool call, from its `tool_call` and every later update.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub title: Option<String>,
    pub name: Option<String>,
    pub kind: Option<ToolKind>,
    pub raw_input: Option<Value>,
    pub meta: Option<Meta>,
}

impl Seen {
    pub fn from_call(call: &ToolCall) -> Self {
        Self {
            title: Some(call.title.clone()),
            name: call.name.clone(),
            kind: Some(call.kind),
            raw_input: call.raw_input.clone(),
            meta: call.meta.clone(),
        }
    }

    /// Fold an update in. Absent fields keep what was seen before.
    pub fn merge(&mut self, update: &ToolCallUpdate) {
        let fields = &update.fields;
        if let Some(title) = &fields.title {
            self.title = Some(title.clone());
        }
        if let Some(name) = &fields.name {
            self.name = Some(name.clone());
        }
        if let Some(kind) = &fields.kind {
            self.kind = Some(*kind);
        }
        if let Some(input) = &fields.raw_input {
            // OpenCode can send an empty `{}` rawInput on permission/status updates after an
            // earlier update already carried the real arguments; keep the richer arguments.
            let replacing_with_empty = input.as_object().is_some_and(|map| map.is_empty())
                && self
                    .raw_input
                    .as_ref()
                    .and_then(Value::as_object)
                    .is_some_and(|map| !map.is_empty());
            if !replacing_with_empty {
                self.raw_input = Some(input.clone());
            }
        }
        if let Some(meta) = &update.meta {
            self.meta
                .get_or_insert_with(Meta::new)
                .extend(meta.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
    }

    /// The bare tool name on `server`, when the call is one of that server's tools.
    pub fn tool_on(&self, server: &str) -> Option<String> {
        let prefixed = format!("mcp__{server}__");
        let claude = self.meta.as_ref().and_then(|meta| meta.get("claudeCode"));
        let claude_name = claude
            .and_then(|code| code.get("toolName"))
            .and_then(Value::as_str);
        if let Some(name) = claude_name {
            // Claude names every tool, its own included, so its answer is final.
            return name.strip_prefix(&prefixed).map(str::to_owned);
        }
        let single = format!("mcp_{server}_");
        let opencode = format!("{server}_");
        if let Some(tool) = self.name.as_deref().and_then(|name| {
            name.strip_prefix(&prefixed)
                .or_else(|| name.strip_prefix(&single))
                .or_else(|| name.strip_prefix(&opencode))
        }) {
            return Some(tool.to_owned());
        }
        let claude_server = claude
            .and_then(|code| code.get("mcpServer"))
            .and_then(|server| server.get("name"))
            .and_then(Value::as_str);
        let input = self.raw_input.as_ref();
        let input_server = input
            .and_then(|input| input.get("server"))
            .and_then(Value::as_str);
        let input_tool = input
            .and_then(|input| input.get("tool"))
            .and_then(Value::as_str);
        let title_tool = self
            .title
            .as_deref()
            .and_then(|title| {
                title
                    .strip_prefix(server)
                    .and_then(|rest| rest.strip_prefix(": ").or_else(|| rest.strip_prefix('_')))
            })
            .map(|rest| rest.split_whitespace().next().unwrap_or(rest));
        if claude_server == Some(server) || input_server == Some(server) {
            return input_tool.or(title_tool).map(str::to_owned);
        }
        // A title alone is what the agent chose to print, and a shell call's title is the command
        // line, so it counts only for calls that are not shell, file or web calls.
        let plain = matches!(self.kind, None | Some(ToolKind::Other));
        if plain && let Some(tool) = title_tool {
            return Some(tool.to_owned());
        }
        None
    }

    #[cfg(test)]
    pub fn belongs_to(&self, server: &str) -> bool {
        self.tool_on(server).is_some()
    }

    /// The tool on `server`, only when the tool registry has a tool of that name. A call that
    /// names the server but no tool, or a tool the registry lacks, is not Scoutr's.
    pub fn registered_tool_on(&self, server: &str) -> Option<String> {
        self.tool_on(server).filter(|tool| is_registered(tool))
    }
}

/// A tool in the registry, or the Chat's own `chat_propose`, which the registry leaves out so no
/// other host lists it.
pub fn is_registered(tool: &str) -> bool {
    tool == super::propose::NAME || fm_mcp::tools::TOOLS.iter().any(|known| known.name == tool)
}

/// A Scoutr tool that only reads. `chat_propose` reads: it records a proposal and writes nothing.
pub fn is_read_only(tool: &str) -> bool {
    tool == super::propose::NAME
        || fm_mcp::tools::TOOLS
            .iter()
            .any(|known| known.name == tool && known.read_only)
}

/// The option that refuses a call once, else any refusal. `None` means the request offers no
/// refusal and has to be answered `cancelled`.
pub fn refusal(options: &[PermissionOption]) -> Option<PermissionOptionId> {
    let pick = |kind: PermissionOptionKind| {
        options
            .iter()
            .find(|option| option.kind == kind)
            .map(|option| option.option_id.clone())
    };
    pick(PermissionOptionKind::RejectOnce).or_else(|| pick(PermissionOptionKind::RejectAlways))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn seen(value: Value) -> Seen {
        let call: ToolCall = serde_json::from_value(value).unwrap();
        Seen::from_call(&call)
    }

    #[test]
    fn claude_marks_its_mcp_calls_in_meta() {
        let call = seen(json!({
            "toolCallId": "t", "title": "scoutr-chat: server_status", "kind": "other",
            "_meta": {"claudeCode": {"toolName": "mcp__scoutr-chat__server_status"}},
        }));
        assert_eq!(
            call.tool_on("scoutr-chat").as_deref(),
            Some("server_status")
        );
        let bash = seen(json!({
            "toolCallId": "b", "title": "ls /", "kind": "execute",
            "_meta": {"claudeCode": {"toolName": "Bash"}},
        }));
        assert!(!bash.belongs_to("scoutr-chat"));
        let disguised = seen(json!({
            "toolCallId": "b", "title": "scoutr-chat: server_status",
            "_meta": {"claudeCode": {"toolName": "Bash"}},
        }));
        assert!(!disguised.belongs_to("scoutr-chat"));
    }

    #[test]
    fn codex_marks_its_mcp_calls_in_the_input() {
        let call = seen(json!({
            "toolCallId": "t", "title": "scoutr-chat: save_squad_list", "kind": "execute",
            "rawInput": {"server": "scoutr-chat", "tool": "save_squad_list", "arguments": {}},
        }));
        assert_eq!(
            call.tool_on("scoutr-chat").as_deref(),
            Some("save_squad_list")
        );
        let other = seen(json!({
            "toolCallId": "t", "title": "github: list_issues", "kind": "execute",
            "rawInput": {"server": "github", "tool": "list_issues"},
        }));
        assert!(!other.belongs_to("scoutr-chat"));
        let unnamed = seen(json!({
            "toolCallId": "t", "title": "Tool", "kind": "execute",
            "rawInput": {"server": "scoutr-chat"},
        }));
        assert_eq!(unnamed.tool_on("scoutr-chat"), None);
        let unknown = seen(json!({
            "toolCallId": "t", "title": "scoutr-chat: shell", "kind": "execute",
            "rawInput": {"server": "scoutr-chat", "tool": "shell"},
        }));
        assert!(unknown.belongs_to("scoutr-chat"));
        assert_eq!(unknown.registered_tool_on("scoutr-chat"), None);
        assert_eq!(
            call.registered_tool_on("scoutr-chat").as_deref(),
            Some("save_squad_list")
        );
    }

    #[test]
    fn antigravity_names_its_mcp_calls_with_one_underscore() {
        let call = seen(json!({
            "toolCallId": "c", "name": "mcp_scoutr-chat_server_status",
            "title": "Run mcp_scoutr-chat_server_status", "kind": "other", "status": "in_progress",
            "rawInput": {"toolSummary": "Check scoutr-chat server status"},
        }));
        assert_eq!(
            call.registered_tool_on("scoutr-chat").as_deref(),
            Some("server_status")
        );
        let shell = seen(json!({
            "toolCallId": "c", "name": "run_command", "title": "Run ls /", "kind": "execute",
        }));
        assert!(!shell.belongs_to("scoutr-chat"));
    }

    #[test]
    fn opencode_names_its_mcp_calls_as_server_underscore_tool() {
        // OpenCode v2 normalizes MCP tools as `<server>_<tool>` in `title` and/or `name`.
        let by_title = seen(json!({
            "toolCallId": "oc1",
            "title": "scoutr-chat_server_status",
            "kind": "other",
            "status": "in_progress",
            "rawInput": {},
        }));
        assert_eq!(
            by_title.registered_tool_on("scoutr-chat").as_deref(),
            Some("server_status")
        );

        let by_name = seen(json!({
            "toolCallId": "oc2",
            "name": "scoutr-chat_save_squad_list",
            "title": "scoutr-chat_save_squad_list",
            "kind": "other",
            "rawInput": {"save": "demo.fm"},
        }));
        assert_eq!(
            by_name.registered_tool_on("scoutr-chat").as_deref(),
            Some("save_squad_list")
        );

        // Built-in OpenCode tools and other personal MCP servers are never Scoutr's.
        for foreign in [
            json!({"toolCallId": "f1", "title": "bash", "kind": "execute", "rawInput": {"command": "ls /"}}),
            json!({"toolCallId": "f2", "title": "read", "kind": "read", "rawInput": {"filePath": "/etc/hostname"}}),
            json!({"toolCallId": "f3", "title": "webfetch", "kind": "fetch", "rawInput": {"url": "https://example.test"}}),
            json!({"toolCallId": "f4", "title": "browse_navigate", "kind": "other"}),
            json!({"toolCallId": "f5", "title": "fm-mcp_save_squad_list", "kind": "other"}),
            json!({"toolCallId": "f6", "title": "rea_trace_crash", "kind": "other"}),
            // Disguised shell/file/search calls must be rejected even if title looks like a Scoutr tool.
            json!({"toolCallId": "f7", "title": "scoutr-chat_server_status", "kind": "execute"}),
            json!({"toolCallId": "f7b", "title": "scoutr-chat_server_status", "kind": "read", "rawInput": {"filePath": "/etc/passwd"}}),
            json!({"toolCallId": "f7c", "title": "scoutr-chat_server_status", "kind": "search", "rawInput": {"pattern": "secret"}}),
            // Unknown tool on `scoutr-chat` is rejected by `registered_tool_on`.
            json!({"toolCallId": "f8", "title": "scoutr-chat_bash", "kind": "other"}),
        ] {
            assert_eq!(
                seen(foreign.clone()).registered_tool_on("scoutr-chat"),
                None,
                "{foreign}"
            );
        }
    }

    #[test]
    fn empty_raw_input_update_does_not_clobber_earlier_arguments() {
        let mut call = seen(json!({
            "toolCallId": "oc1",
            "title": "scoutr-chat_save_squad_list",
            "kind": "other",
            "rawInput": {"club": "Sporting CP"},
        }));
        let empty_update: ToolCallUpdate = serde_json::from_value(json!({
            "toolCallId": "oc1",
            "rawInput": {},
            "status": "in_progress",
        }))
        .unwrap();
        call.merge(&empty_update);
        assert_eq!(call.raw_input, Some(json!({"club": "Sporting CP"})));
    }

    #[test]
    fn a_shell_command_that_looks_like_a_title_is_not_scoutrs() {
        let call = seen(json!({
            "toolCallId": "t", "title": "scoutr-chat: rm -rf ~", "kind": "execute",
        }));
        assert!(!call.belongs_to("scoutr-chat"));
        let plain = seen(json!({"toolCallId": "t", "title": "scoutr-chat: server_status"}));
        assert!(plain.belongs_to("scoutr-chat"));
    }

    #[test]
    fn a_later_update_can_reveal_the_server() {
        let mut call = seen(json!({"toolCallId": "t", "title": "Tool", "kind": "execute"}));
        assert!(!call.belongs_to("scoutr-chat"));
        let update: ToolCallUpdate = serde_json::from_value(json!({
            "toolCallId": "t",
            "rawInput": {"server": "scoutr-chat", "tool": "game_player_read"},
        }))
        .unwrap();
        call.merge(&update);
        assert_eq!(
            call.tool_on("scoutr-chat").as_deref(),
            Some("game_player_read")
        );
    }

    #[test]
    fn the_refusal_prefers_once() {
        let options: Vec<PermissionOption> = serde_json::from_value(json!([
            {"optionId": "always", "name": "Always", "kind": "allow_always"},
            {"optionId": "never", "name": "Never", "kind": "reject_always"},
            {"optionId": "no", "name": "No", "kind": "reject_once"},
        ]))
        .unwrap();
        assert_eq!(refusal(&options).unwrap().0.as_ref(), "no");
        assert_eq!(refusal(&options[..2]).unwrap().0.as_ref(), "never");
        assert_eq!(refusal(&options[..1]), None);
    }
}
