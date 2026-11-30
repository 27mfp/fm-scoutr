use super::*;

use crate::bridge::tests::{BridgeEnv, TestServer, id_of};

/// Send one line through the server and decode its single response.
fn respond(line: &str) -> Value {
    let response = handle_line(line).expect("a response line");
    serde_json::from_str(&response).expect("the response is JSON")
}

fn tools_call(name: &str) -> Value {
    respond(&format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{{}}}}}}"#
    ))
}

#[test]
fn a_request_line_parses() {
    let request = parse_request(
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"fm_status","arguments":{}}}"#,
    )
    .unwrap();
    assert_eq!(request.id, Some(json!(7)));
    assert_eq!(request.method, "tools/call");
    let params = request.params.unwrap();
    assert_eq!(params["name"], "fm_status");
    assert_eq!(params["arguments"], json!({}));
}

#[test]
fn a_notification_parses_without_an_id() {
    let request =
        parse_request(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).unwrap();
    assert_eq!(request.id, None);
    assert_eq!(request.method, "notifications/initialized");
}

#[test]
fn a_broken_line_is_a_parse_error() {
    let error = parse_request("{not json").unwrap_err();
    assert_eq!(error.code, -32700);
}

#[test]
fn the_handshake_names_this_server_and_revision() {
    let response = respond(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#);
    let result = &response["result"];
    assert_eq!(result["protocolVersion"], PROTOCOL_VERSION);
    assert_eq!(result["serverInfo"]["name"], "fm-mcp");
    assert_eq!(result["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(result["capabilities"]["tools"].is_object());
}

#[test]
fn initialized_is_a_notification_with_no_response() {
    assert!(handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
}

#[test]
fn the_tool_catalog_lists_every_tool_with_a_schema() {
    let response = respond(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
    let tools = response["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "fm_continue",
            "fm_load_career",
            "fm_save",
            "fm_status",
            "game_launch",
            "game_state",
            "game_bridge_ping",
            "game_ui_dump",
            "game_reference_fields",
            "game_events",
            "game_club_values",
            "saves_list",
            "window_list",
            "screen_capture",
            "screen_click",
            "screen_key",
            "screen_type",
            "game_inbox",
            "game_inbox_message",
            "game_inbox_options",
            "game_inbox_respond",
            "game_inbox_fields",
            "next_match",
            "squad_list",
            "squad_analyze",
            "tactics_get",
            "tactics_set",
            "game_open_panel",
            "quick_pick",
            "lineup_read",
            "lineup_set",
            "game_people",
            "transfers_search",
            "transfer_offer_make",
            "transfer_offer_respond",
            "contract_renew",
            "inbox_list",
            "inbox_reply",
            "match_play",
            "board_requests",
            "finances_get",
        ]
    );
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let description = tool["description"].as_str().unwrap();
        assert!(!description.trim().is_empty(), "{name} has no description");
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object", "{name} is not an object schema");
        let properties = schema["properties"].as_object().unwrap();
        for (property, definition) in properties {
            let description = definition["description"].as_str().unwrap_or_default();
            assert!(
                !description.trim().is_empty(),
                "{name}.{property} has no description"
            );
        }
        assert!(schema["required"].is_array(), "{name} has no required list");
    }
}

#[test]
fn ping_answers_with_an_empty_result() {
    let response = respond(r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#);
    assert_eq!(response["id"], json!(9));
    assert_eq!(response["result"], json!({}));
}

#[test]
fn initialize_echoes_a_version_it_supports_and_offers_its_own_otherwise() {
    let supported = respond(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
    );
    assert_eq!(supported["result"]["protocolVersion"], json!("2025-06-18"));

    let other = respond(
        r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
    );
    assert_eq!(
        other["result"]["protocolVersion"],
        json!(crate::PROTOCOL_VERSION)
    );

    let absent = respond(r#"{"jsonrpc":"2.0","id":3,"method":"initialize"}"#);
    assert_eq!(
        absent["result"]["protocolVersion"],
        json!(crate::PROTOCOL_VERSION)
    );
}

#[test]
fn every_tool_carries_a_title_and_read_only_hints() {
    let response = respond(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
    for tool in response["result"]["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        assert!(
            tool["title"]
                .as_str()
                .is_some_and(|title| !title.is_empty()),
            "{name} has no title"
        );
        let hints = tool["annotations"].as_object().unwrap();
        let destructive = name == "game_inbox_respond";
        assert_eq!(hints["destructiveHint"], json!(destructive), "{name}");
        assert_eq!(hints["openWorldHint"], json!(false), "{name}");
        assert!(hints["readOnlyHint"].is_boolean(), "{name}");
    }

    let tools = response["result"]["tools"].as_array().unwrap();
    let capture = tools
        .iter()
        .find(|tool| tool["name"] == json!("screen_capture"))
        .unwrap();
    assert_eq!(capture["annotations"]["readOnlyHint"], json!(true));
    let click = tools
        .iter()
        .find(|tool| tool["name"] == json!("screen_click"))
        .unwrap();
    assert_eq!(click["annotations"]["readOnlyHint"], json!(false));
}

#[test]
fn an_unknown_method_is_method_not_found() {
    let response = respond(r#"{"jsonrpc":"2.0","id":9,"method":"resources/list"}"#);
    assert_eq!(response["id"], json!(9));
    assert_eq!(response["error"]["code"], json!(-32601));
}

#[test]
fn fm_status_returns_parseable_json() {
    let response = tools_call("fm_status");
    assert_eq!(response["result"]["isError"], json!(false));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    let status: Value = serde_json::from_str(text).unwrap();
    assert_eq!(status["version"], env!("CARGO_PKG_VERSION"));
    let backends = status["backends"].as_object().unwrap();
    assert_eq!(backends["save_files"], json!(true));
    assert_eq!(backends["game_bridge"], json!(true));
    assert!(status["saves"].is_u64());
    assert!(status["save_roots"].is_array());
}

#[test]
fn a_stub_tool_is_an_error_naming_itself() {
    let response = tools_call("contract_renew");
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("contract_renew"), "{text}");
    assert!(text.contains("not wired yet"), "{text}");
}

#[test]
fn an_unknown_tool_is_a_tool_error() {
    let response = tools_call("fm_teleport");
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("unknown tool"), "{text}");
    assert!(text.contains("fm_teleport"), "{text}");
}

#[test]
fn the_inbox_options_tool_lists_its_chain_flag() {
    let response = respond(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
    let tools = response["result"]["tools"].as_array().unwrap();
    let options = tools
        .iter()
        .find(|tool| tool["name"] == json!("game_inbox_options"))
        .expect("game_inbox_options is listed");
    let properties = &options["inputSchema"]["properties"];
    assert_eq!(properties["index"]["type"], json!("integer"));
    assert_eq!(properties["index"]["minimum"], json!(0));
    assert_eq!(properties["index"]["default"], json!(0));
    assert_eq!(properties["chain"]["type"], json!("boolean"));
    assert_eq!(properties["chain"]["default"], json!(false));
    assert_eq!(options["annotations"]["readOnlyHint"], json!(true));
}

#[test]
fn inbox_options_forwards_the_index_and_the_chain_flag() {
    let server = TestServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":true,"result":{{"options":[]}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let response = respond(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"game_inbox_options","arguments":{"index":3,"chain":true}}}"#,
    );
    assert_eq!(response["result"]["isError"], json!(false));
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("inbox_options"));
    assert_eq!(request["index"], json!(3));
    assert_eq!(request["chain"], json!(true));
}

#[test]
fn the_inbox_respond_tool_lists_its_write_flags() {
    let response = respond(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
    let tools = response["result"]["tools"].as_array().unwrap();
    let respond_tool = tools
        .iter()
        .find(|tool| tool["name"] == json!("game_inbox_respond"))
        .expect("game_inbox_respond is listed");
    let properties = &respond_tool["inputSchema"]["properties"];
    assert_eq!(properties["index"]["type"], json!("integer"));
    assert_eq!(properties["index"]["minimum"], json!(0));
    assert_eq!(properties["index"]["default"], json!(0));
    assert_eq!(properties["option_index"]["type"], json!("integer"));
    assert_eq!(properties["option_index"]["minimum"], json!(0));
    assert_eq!(properties["option_index"]["default"], json!(0));
    assert_eq!(properties["confirm"]["type"], json!("boolean"));
    assert_eq!(properties["confirm"]["default"], json!(false));
    assert_eq!(properties["accept_confirmation"]["type"], json!("boolean"));
    assert_eq!(properties["accept_confirmation"]["default"], json!(false));
    assert_eq!(respond_tool["annotations"]["readOnlyHint"], json!(false));
    assert_eq!(respond_tool["annotations"]["destructiveHint"], json!(true));
}

#[test]
fn inbox_respond_forwards_every_write_flag() {
    let server = TestServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":true,"result":{{"dispatched":true}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let response = respond(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"game_inbox_respond","arguments":{"index":4,"option_index":2,"confirm":true,"accept_confirmation":true}}}"#,
    );
    assert_eq!(response["result"]["isError"], json!(false));
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("inbox_respond"));
    assert_eq!(request["index"], json!(4));
    assert_eq!(request["option_index"], json!(2));
    assert_eq!(request["confirm"], json!(true));
    assert_eq!(request["accept_confirmation"], json!(true));
}

#[test]
fn inbox_respond_defaults_to_failing_closed() {
    let server = TestServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":false,"error":"inbox_respond needs confirm=true"}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let response = tools_call("game_inbox_respond");
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("confirm=true"), "{text}");
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("inbox_respond"));
    assert_eq!(request["index"], json!(0));
    assert_eq!(request["option_index"], json!(0));
    assert_eq!(request["confirm"], json!(false));
    assert_eq!(request["accept_confirmation"], json!(false));
}

#[test]
fn inbox_options_defaults_to_failing_closed() {
    let server = TestServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":false,"error":"inbox_options needs chain=true"}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let response = tools_call("game_inbox_options");
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("chain=true"), "{text}");
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("inbox_options"));
    assert_eq!(request["index"], json!(0));
    assert_eq!(request["chain"], json!(false));
}

#[test]
fn quick_pick_fails_honestly_without_a_bridge() {
    // Binding and releasing a port leaves a loopback address that refuses connections.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
    let addr = closed.local_addr().expect("the bound address").to_string();
    drop(closed);
    let _env = BridgeEnv::set(&addr);
    let response = tools_call("quick_pick");
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains(&addr), "{text}");
    assert!(text.contains("probably not running"), "{text}");
}

#[test]
fn lineup_set_forwards_the_player_identity() {
    let server = TestServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":true,"result":{{"set":true}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let response = respond(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"lineup_set","arguments":{"player":"825307168:28,1198877028:28268,1685218662:16783888","slot":10}}}"#,
    );
    assert_eq!(response["result"]["isError"], json!(false));
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("lineup_set"));
    assert_eq!(
        request["player"],
        json!("825307168:28,1198877028:28268,1685218662:16783888")
    );
    assert_eq!(request["slot"], json!(10));
}

#[test]
fn game_events_maps_each_action_to_its_op() {
    for (action, op) in [
        ("start", "event_log_start"),
        ("read", "event_log_read"),
        ("stop", "event_log_stop"),
    ] {
        let server = TestServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"recording":true,"entries":[]}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        let response = respond(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"game_events","arguments":{{"action":"{action}"}}}}}}"#
        ));
        assert_eq!(response["result"]["isError"], json!(false), "{action}");
        let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
        assert_eq!(request["op"], json!(op), "{action}");
    }
}

#[test]
fn game_events_refuses_an_unknown_action_without_a_bridge() {
    let response = respond(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"game_events","arguments":{"action":"clear"}}}"#,
    );
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("start, read or stop"), "{text}");
}

#[test]
fn save_game_fails_honestly_without_a_bridge() {
    // Binding and releasing a port leaves a loopback address that refuses connections.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
    let addr = closed.local_addr().expect("the bound address").to_string();
    drop(closed);
    let _env = BridgeEnv::set(&addr);
    let response = tools_call("fm_save");
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains(&addr), "{text}");
    assert!(text.contains("probably not running"), "{text}");
}

#[test]
fn lineup_read_fails_honestly_without_a_bridge() {
    // Binding and releasing a port leaves a loopback address that refuses connections.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
    let addr = closed.local_addr().expect("the bound address").to_string();
    drop(closed);
    let _env = BridgeEnv::set(&addr);
    let response = tools_call("lineup_read");
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains(&addr), "{text}");
    assert!(text.contains("probably not running"), "{text}");
}

#[test]
fn the_inbox_reply_stub_points_at_the_wired_reply() {
    let response = tools_call("inbox_reply");
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("game_inbox_respond"), "{text}");
}

#[test]
fn inbox_list_keeps_only_unread_rows_and_reports_the_counts() {
    let server = TestServer::start(|line| {
        assert!(line.contains(r#""op":"inbox_list""#), "{line}");
        assert!(line.contains(r#""detail":true"#), "{line}");
        assert!(
            !line.contains(r#""sender":true"#),
            "triage skips sender resolution: {line}"
        );
        format!(
            r#"{{"id":{},"ok":true,"result":{{"count":3,"messages":[{{"index":0,"id":"a","read":true}},{{"index":1,"id":"b","read":false}},{{"index":2,"id":"c","read":false}}]}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let response = respond(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"inbox_list","arguments":{"unread_only":true,"limit":1}}}"#,
    );
    assert_eq!(response["result"]["isError"], json!(false));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    let reply: Value = serde_json::from_str(text).unwrap();
    assert_eq!(reply["count"], json!(3));
    assert_eq!(reply["unread"], json!(2));
    assert_eq!(reply["returned"], json!(1));
    assert_eq!(reply["unread_only"], json!(true));
    let messages = reply["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["id"], json!("b"));
}

#[test]
fn inbox_list_without_the_unread_filter_keeps_every_row_up_to_the_limit() {
    let server = TestServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":true,"result":{{"count":2,"messages":[{{"index":0,"id":"a","read":true}},{{"index":1,"id":"b","read":false}}]}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let response = respond(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"inbox_list","arguments":{"unread_only":false}}}"#,
    );
    assert_eq!(response["result"]["isError"], json!(false));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    let reply: Value = serde_json::from_str(text).unwrap();
    assert_eq!(reply["returned"], json!(2));
    assert_eq!(reply["messages"].as_array().unwrap().len(), 2);
}

#[test]
fn inbox_list_refuses_a_category_it_cannot_know() {
    let response = respond(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"inbox_list","arguments":{"category":"transfer"}}}"#,
    );
    assert_eq!(response["result"]["isError"], json!(true));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("game_inbox_fields"), "{text}");
}

#[test]
fn game_launch_does_not_launch_when_the_bridge_already_answers() {
    let server = TestServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":true,"result":{{"agent":"fmagent-bepinex"}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let response = respond(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"game_launch","arguments":{}}}"#,
    );
    assert_eq!(response["result"]["isError"], json!(false));
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    let reply: Value = serde_json::from_str(text).expect("the reply is JSON");
    assert_eq!(reply["launched"], json!(false));
    assert_eq!(reply["already_running"], json!(true));
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("ping"));
}
