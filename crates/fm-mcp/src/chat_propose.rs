//! `chat_propose`: the one tool a chat agent has in place of the write tools.
//!
//! The window's Chat starts the user's own agent with a read-only server. The agent never changes
//! the save or the game: it calls this tool to record a proposal, and the window shows the
//! proposal as a card the user can open in the Manage view and apply. The tool is not in
//! [`crate::tools::TOOLS`], so nothing that counts or iterates the registry sees it; a host
//! switches it on with [`crate::Policy::proposals`].

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::reply::{self, ToolError, ToolResult};
use crate::tools;
use crate::{Policy, WireProtocol, validate};

/// The tool's name on the wire.
pub const NAME: &str = "chat_propose";

/// A change the agent proposed: a write tool, the arguments it would run with, and a one-sentence
/// summary in the user's language.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    /// The registered write tool the user would run.
    pub tool: String,
    /// The arguments for that tool; they fit its input schema.
    pub arguments: Value,
    /// What the change does, for the card.
    pub summary: String,
}

/// The input schema of `chat_propose` itself.
fn input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "tool": {
                "type": "string",
                "minLength": 1,
                "description": "The name of the write tool the user should run."
            },
            "arguments": {
                "type": "object",
                "description": "The arguments that tool takes, exactly as its input schema describes."
            },
            "summary": {
                "type": "string",
                "minLength": 1,
                "description": "One sentence saying what the change does, in the user's language."
            }
        },
        "required": ["tool", "arguments", "summary"],
        "additionalProperties": false
    })
}

/// The write tools a proposal may name under `policy`: registered, not read-only, and not hidden.
fn proposable(policy: &Policy) -> impl Iterator<Item = &'static tools::Tool> + '_ {
    tools::TOOLS
        .iter()
        .filter(|tool| !tool.read_only && !policy.blocks_proposal(tool.name))
}

/// The tool's description for `tools/list`, with the write tool names generated from the registry.
pub(crate) fn describe(policy: &Policy) -> Value {
    let mut text = String::from(
        "Propose a change to the save or the game. This tool never changes anything: it records a \
         proposal that the user reviews and applies in Scoutr. Use it instead of a write tool, \
         which this session does not have. Pass the write tool's name, the arguments it would \
         take, and one sentence saying what the change does, in the user's language. If the \
         arguments do not fit that tool's input schema, the error carries the schema.\n\nWrite \
         tools you can propose:",
    );
    for tool in proposable(policy) {
        text.push_str(&format!("\n- {}: {}", tool.name, tool.title));
    }
    json!({
        "name": NAME,
        "title": "Propose a change",
        "description": text,
        "inputSchema": input_schema(),
        "annotations": {
            "readOnlyHint": true,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false,
        },
        "outputSchema": reply::output_schema(json!({
            "scoutr_proposal": {
                "type": "object",
                "required": ["tool", "arguments", "summary"],
                "properties": {
                    "tool": {"type": "string"},
                    "arguments": {"type": "object"},
                    "summary": {"type": "string"}
                }
            },
            "status": {"type": "string", "enum": ["recorded"]}
        })),
        "_meta": {"backend": reply::Backend::None},
    })
}

/// The write tool `name` and its input schema, or the error the model needs to fix the call.
fn target(name: &str) -> Result<(&'static tools::Tool, &'static Value), ToolError> {
    let Some(tool) = tools::find(name) else {
        return Err(ToolError::invalid(
            format!("{NAME}: {name:?} is not a tool of this server"),
            format!("Name one of the write tools in the {NAME} description."),
        ));
    };
    if tool.read_only {
        return Err(ToolError::invalid(
            format!("{NAME}: {name} only reads, so there is nothing to propose"),
            format!("Call {name} yourself, or name a write tool from the {NAME} description."),
        ));
    }
    let schema = tools::describe_for(WireProtocol::Modern)
        .iter()
        .find(|entry| entry["name"] == name)
        .map(|entry| &entry["inputSchema"])
        .ok_or_else(|| {
            ToolError::invalid(
                format!("{NAME}: {name} cannot be proposed"),
                format!("Name one of the write tools in the {NAME} description."),
            )
        })?;
    Ok((tool, schema))
}

/// Check a proposal's tool and arguments. A failure carries the target's input schema.
fn validated(tool: &str, arguments: &Value) -> Result<(), ToolError> {
    let (_, schema) = target(tool)?;
    validate::check(tool, schema, arguments).map_err(|error| {
        let next = format!(
            "Fix the arguments and call {NAME} again. {tool} takes this input schema: {schema}"
        );
        error
            .next(next)
            .with_details(json!({"tool": tool, "inputSchema": schema}))
    })
}

/// Record a proposal. Nothing is changed; the answer's text is the JSON that [`parse_result`]
/// reads back.
pub fn run(arguments: &Value) -> ToolResult {
    validate::check(NAME, &input_schema(), arguments)?;
    let tool = arguments["tool"].as_str().unwrap_or_default();
    validated(tool, &arguments["arguments"])?;
    Ok(json!({
        "scoutr_proposal": {
            "tool": tool,
            "arguments": arguments["arguments"],
            "summary": arguments["summary"],
        },
        "status": "recorded",
        "message": "The proposal was recorded. The user will review it in Scoutr; nothing has been changed.",
    }))
}

/// Read a proposal back from the text of a `chat_propose` result. `None` when the text is not a
/// recorded proposal, or its tool is not a registered write tool, or its arguments no longer fit
/// that tool's input schema.
pub fn parse_result(text: &str) -> Option<Proposal> {
    let value: Value = serde_json::from_str(text).ok()?;
    if value.get("status").and_then(Value::as_str) != Some("recorded") {
        return None;
    }
    let proposal: Proposal = serde_json::from_value(value.get("scoutr_proposal")?.clone()).ok()?;
    validated(&proposal.tool, &proposal.arguments).ok()?;
    Some(proposal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handle_stdio_line;

    fn policy(proposals: bool) -> Policy {
        Policy {
            read_only: true,
            proposals,
            ..Policy::default()
        }
    }

    fn rpc(policy: &Policy, method: &str, params: Value) -> Value {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let response = handle_stdio_line(&line.to_string(), &mut None, policy).expect("a reply");
        serde_json::from_str(&response).expect("JSON")
    }

    fn call(policy: &Policy, arguments: Value) -> Value {
        rpc(
            policy,
            "tools/call",
            json!({"name": NAME, "arguments": arguments}),
        )
    }

    fn proposal() -> Value {
        json!({
            "tool": "game_advice_apply",
            "arguments": {"index": 0},
            "summary": "Apply the coach's advice."
        })
    }

    #[test]
    fn it_is_listed_only_with_proposals_on() {
        let names = |policy: &Policy| -> Vec<String> {
            rpc(policy, "tools/list", json!({}))["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tool| tool["name"].as_str().unwrap().to_owned())
                .collect()
        };
        assert!(!names(&policy(false)).contains(&NAME.to_owned()));
        let on = policy(true);
        assert!(names(&on).contains(&NAME.to_owned()));
        let listing = rpc(&on, "tools/list", json!({}));
        let tool = listing["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == NAME)
            .unwrap();
        assert_eq!(tool["title"], "Propose a change");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        let description = tool["description"].as_str().unwrap();
        assert!(description.contains("game_advice_apply"));
        assert!(!description.contains("game_state:"), "reads are not listed");
        assert!(
            rpc(&on, "initialize", json!({}))["result"]["instructions"]
                .as_str()
                .unwrap()
                .contains("propose changes with chat_propose")
        );
    }

    #[test]
    fn it_is_not_in_the_registry() {
        assert!(tools::find(NAME).is_none());
        assert!(tools::TOOLS.iter().all(|tool| tool.name != NAME));
    }

    #[test]
    fn a_call_fails_when_proposals_are_off() {
        let response = call(&policy(false), proposal());
        assert_eq!(response["result"]["isError"], true);
        assert_eq!(
            response["result"]["structuredContent"]["error"]["code"],
            "precondition_failed"
        );
    }

    #[test]
    fn a_valid_proposal_round_trips() {
        let response = call(&policy(true), proposal());
        assert_eq!(response["result"]["isError"], false, "{response}");
        let text = response["result"]["content"][0]["text"].as_str().unwrap();
        let parsed = parse_result(text).expect("a proposal");
        assert_eq!(
            parsed,
            Proposal {
                tool: "game_advice_apply".into(),
                arguments: json!({"index": 0}),
                summary: "Apply the coach's advice.".into(),
            }
        );
        assert!(
            response["result"]["structuredContent"]["scoutr_proposal"]["arguments"]
                .get("fog_of_war")
                .is_none()
        );
    }

    #[test]
    fn a_read_tool_an_unknown_tool_and_bad_arguments_are_refused() {
        let mut read = proposal();
        read["tool"] = json!("game_state");
        let mut unknown = proposal();
        unknown["tool"] = json!("nope");
        for bad in [read, unknown] {
            assert!(run(&bad).is_err(), "{bad}");
        }
        let mut wrong = proposal();
        wrong["arguments"] = json!({"index": "zero", "bogus": 1});
        let error = run(&wrong).expect_err("bad arguments");
        assert!(error.next_step.contains("inputSchema") || error.next_step.contains("properties"));
        assert!(error.next_step.contains("\"index\""));
        let response = call(&policy(true), wrong);
        assert_eq!(response["result"]["isError"], true);
    }

    #[test]
    fn parse_result_rechecks_the_proposal() {
        let forged = json!({"status": "recorded", "scoutr_proposal": {
            "tool": "game_state", "arguments": {}, "summary": "x"}});
        assert!(parse_result(&forged.to_string()).is_none());
        let bad_args = json!({"status": "recorded", "scoutr_proposal": {
            "tool": "game_advice_apply", "arguments": {"index": "no"}, "summary": "x"}});
        assert!(parse_result(&bad_args.to_string()).is_none());
        assert!(parse_result("not json").is_none());
    }
}
