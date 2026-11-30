//! The tool registry: one entry per tool, and the one place that says what it is, whether it only
//! reads, and how to run it.
//!
//! The schemas are in [`schema`]; the work is in the per-domain modules beside this one. A tool
//! that is advertised but not wired says so instead of pretending to be absent.

use serde_json::{Value, json};

mod bridge;
mod game;
mod saves;
mod schema;
mod screen;
mod squad;
mod status;
pub mod stubs;
mod transfers;

/// What the server says about a tool before it is called.
pub struct Tool {
    pub name: &'static str,
    /// A short display name, because a client shows tools by title when it has one.
    pub title: &'static str,
    /// Whether the tool only reads. A writing tool is never advertised as read-only.
    pub read_only: bool,
    /// Whether the tool changes something a replay cannot undo.
    pub destructive: bool,
    /// Whether this build wires the tool to a backend. An unwired tool stays advertised and
    /// says so when called, rather than disappearing from the registry.
    pub wired: bool,
}

/// Every tool this server advertises, in the order the registry lists them.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "fm_continue",
        title: "Continue game",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "fm_load_career",
        title: "Load career",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "fm_save",
        title: "Save game",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "fm_status",
        title: "Game status",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_launch",
        title: "Launch game",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_state",
        title: "Game state",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_bridge_ping",
        title: "Game bridge ping",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_ui_dump",
        title: "Dump game UI",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_reference_fields",
        title: "Reference fields",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_events",
        title: "Game event log",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_club_values",
        title: "Club values",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "saves_list",
        title: "List saves",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "window_list",
        title: "List windows",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "screen_capture",
        title: "Capture screen",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "screen_click",
        title: "Click",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "screen_key",
        title: "Press key",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "screen_type",
        title: "Type text",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_inbox",
        title: "Read inbox",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_inbox_message",
        title: "Read message",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_inbox_options",
        title: "Message responses",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_inbox_respond",
        title: "Reply to message",
        read_only: false,
        destructive: true,
        wired: true,
    },
    Tool {
        name: "game_inbox_fields",
        title: "Inspect inbox fields",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "next_match",
        title: "Next match",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "squad_list",
        title: "List squad",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "squad_analyze",
        title: "Analyse squad",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "tactics_get",
        title: "Read tactics",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "tactics_set",
        title: "Set tactics",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_open_panel",
        title: "Open game panel",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "quick_pick",
        title: "Quick pick",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "lineup_read",
        title: "Read lineup",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "lineup_set",
        title: "Set lineup",
        read_only: false,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "game_people",
        title: "Read bound people",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "transfers_search",
        title: "Search transfers",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "transfer_offer_make",
        title: "Make offer",
        read_only: false,
        destructive: false,
        wired: false,
    },
    Tool {
        name: "transfer_offer_respond",
        title: "Answer offer",
        read_only: false,
        destructive: false,
        wired: false,
    },
    Tool {
        name: "contract_renew",
        title: "Renew contract",
        read_only: false,
        destructive: false,
        wired: false,
    },
    Tool {
        name: "inbox_list",
        title: "List messages",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "inbox_reply",
        title: "Reply to message",
        read_only: false,
        destructive: false,
        wired: false,
    },
    Tool {
        name: "match_play",
        title: "Play match",
        read_only: false,
        destructive: false,
        wired: false,
    },
    Tool {
        name: "board_requests",
        title: "Board requests",
        read_only: true,
        destructive: false,
        wired: true,
    },
    Tool {
        name: "finances_get",
        title: "Read finances",
        read_only: true,
        destructive: false,
        wired: true,
    },
];

/// The entry for `name`, or `None` when this server does not advertise it.
pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// The registry, each schema stamped with its title and hints.
pub fn describe() -> Vec<Value> {
    let mut tools = schema::list();
    for tool in &mut tools {
        let Some(name) = tool["name"].as_str() else {
            continue;
        };
        let meta = find(name);
        tool["title"] = json!(meta.map_or("Tool", |meta| meta.title));
        let reads = meta.is_some_and(|meta| meta.read_only);
        let destructive = meta.is_some_and(|meta| meta.destructive);
        tool["annotations"] = json!({
            "readOnlyHint": reads,
            "destructiveHint": destructive,
            "idempotentHint": reads,
            "openWorldHint": false,
        });
    }
    tools
}

/// Run one tool call and return the MCP result object.
pub fn call(name: &str, arguments: &Value) -> Value {
    let outcome = match name {
        "fm_status" => Ok(status::text()),
        "game_launch" => bridge::game_launch(arguments),
        "game_state" => bridge::game_state(),
        "game_bridge_ping" => bridge::ping(),
        "game_ui_dump" => bridge::dump_ui(),
        "game_reference_fields" => bridge::reference_fields(arguments),
        "game_events" => bridge::event_log(arguments),
        "game_club_values" => bridge::club_values(arguments),
        "board_requests" => bridge::board_requests(),
        "saves_list" => saves::list(arguments),
        "squad_list" => squad::list(arguments),
        "squad_analyze" => squad::analyze(arguments),
        "window_list" => screen::windows(),
        "screen_capture" => screen::capture(arguments),
        "screen_click" => screen::click(arguments),
        "screen_key" => screen::key(arguments),
        "screen_type" => screen::type_text(arguments),
        "tactics_get" => game::tactics(arguments),
        "tactics_set" => bridge::tactics_set(arguments),
        "game_open_panel" => bridge::open_tab(arguments),
        "quick_pick" => bridge::quick_pick(),
        "lineup_read" => bridge::lineup_read(),
        "lineup_set" => bridge::lineup_set(arguments),
        "game_people" => bridge::people(arguments),
        "transfers_search" => transfers::search(arguments),
        "game_inbox" => bridge::inbox_list(arguments),
        "game_inbox_message" => game::inbox_message(arguments),
        "game_inbox_options" => bridge::inbox_options(arguments),
        "game_inbox_respond" => bridge::inbox_respond(arguments),
        "game_inbox_fields" => bridge::inbox_fields(),
        "inbox_list" => bridge::inbox_triage(arguments),
        "fm_continue" => bridge::fm_continue(arguments),
        "fm_load_career" => bridge::load_career(),
        "fm_save" => bridge::save_game(),
        "next_match" => game::next_match(arguments),
        "finances_get" => game::finances(arguments),
        _ if find(name).is_some_and(|tool| !tool.wired) => Err(stubs::not_wired(name)),
        _ => Err(format!("unknown tool {name:?}")),
    };
    match outcome {
        Ok(text) => result(text, false),
        Err(text) => result(text, true),
    }
}

/// One MCP tool result: a single text block and the error flag.
fn result(text: String, is_error: bool) -> Value {
    json!({
        "content": [{"type": "text", "text": text}],
        "isError": is_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_advertised_tool_has_a_registry_entry_and_a_schema() {
        let schemas = schema::list();
        let names: Vec<&str> = schemas
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        for name in &names {
            assert!(find(name).is_some(), "{name} has no registry entry");
        }
        for tool in TOOLS {
            assert!(
                names.contains(&tool.name),
                "{} has no schema in the registry",
                tool.name
            );
        }
        assert_eq!(
            names.len(),
            TOOLS.len(),
            "the registry and the schemas disagree"
        );
    }
}
