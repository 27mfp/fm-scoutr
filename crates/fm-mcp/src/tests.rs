use super::*;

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
            "fm_status",
            "game_bridge_ping",
            "game_ui_dump",
            "saves_list",
            "window_list",
            "screen_capture",
            "screen_click",
            "screen_key",
            "screen_type",
            "game_inbox",
            "game_inbox_message",
            "game_inbox_options",
            "game_inbox_fields",
            "next_match",
            "squad_list",
            "squad_analyze",
            "tactics_get",
            "tactics_set",
            "lineup_set",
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
        assert_eq!(hints["destructiveHint"], json!(false), "{name}");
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
    assert_eq!(backends["game_bridge"], json!(false));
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
