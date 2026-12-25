use super::*;

use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, TestServer, id_of};

/// Send one line through the server and decode its single response.
fn respond(line: &str) -> Value {
    let response = handle_line(line).expect("a response line");
    serde_json::from_str(&response).expect("the response is JSON")
}

/// Call `name` with `arguments` and return the whole JSON-RPC response.
fn call(name: &str, arguments: Value) -> Value {
    respond(
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        })
        .to_string(),
    )
}

fn tools_call(name: &str) -> Value {
    call(name, json!({}))
}

/// The `structuredContent` of a call, after checking that the text block mirrors it.
fn structured(response: &Value) -> Value {
    let result = &response["result"];
    let text = result["content"][0]["text"].as_str().expect("a text block");
    let mirrored: Value = serde_json::from_str(text).expect("the text block is JSON");
    assert_eq!(
        mirrored, result["structuredContent"],
        "text and structuredContent differ"
    );
    result["structuredContent"].clone()
}

/// The error object of a failed call.
fn error_of(response: &Value) -> Value {
    assert_eq!(response["result"]["isError"], json!(true), "{response}");
    structured(response)["error"].clone()
}

/// A loopback address that refuses connections: bound, then released.
fn closed_addr() -> String {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
    let addr = closed.local_addr().expect("the bound address").to_string();
    drop(closed);
    addr
}

fn tool_list() -> Vec<Value> {
    let response = respond(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
    response["result"]["tools"].as_array().unwrap().clone()
}

#[test]
fn a_request_line_parses() {
    let request = parse_request(
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"server_status","arguments":{}}}"#,
    )
    .unwrap();
    assert_eq!(request.id, Some(json!(7)));
    assert_eq!(request.method, "tools/call");
    let params = request.params.unwrap();
    assert_eq!(params["name"], "server_status");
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
    let tools = tool_list();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "server_status",
            "server_fog_of_war_set",
            "game_launch",
            "game_state",
            "game_load_career",
            "game_manager_profile_create",
            "game_new_career",
            "game_new_career_advanced",
            "game_new_career_club",
            "game_new_career_begin",
            "game_continue",
            "game_advance",
            "game_inbox_open_action",
            "game_inbox_view",
            "game_advice_apply",
            "game_recruitment_read",
            "game_scouting_read",
            "game_scouting_focus_manage",
            "game_scouting_manage",
            "game_shortlist_read",
            "game_shortlist_manage",
            "game_agent_offers_read",
            "game_agent_offers_manage",
            "game_player_search",
            "game_player_search_filter",
            "game_transferroom_read",
            "game_dof_target_manage",
            "game_intermediary_manage",
            "game_transferroom_manage",
            "game_scout_reports_read",
            "game_loans_read",
            "game_feedback_read",
            "game_squad_planner_read",
            "game_squad_planner_edit",
            "game_player_read",
            "game_transfer_offer",
            "game_transfer_offer_withdraw",
            "game_loan_recall",
            "game_player_release",
            "game_clause_activate",
            "game_player_offer_to_clubs",
            "game_contract_negotiate",
            "game_transfer_status",
            "game_trade_offer",
            "game_meeting",
            "game_job_interview",
            "game_tactics_advice_read",
            "game_tactics_advice_apply",
            "game_match_rules_read",
            "game_tactic_create",
            "game_tactic_choose",
            "game_team_instructions_read",
            "game_team_instructions_set",
            "game_opposition_instructions_read",
            "game_opposition_instructions_set",
            "game_set_pieces_setup",
            "game_set_pieces_manage",
            "game_penalties_manage",
            "game_set_piece_takers_manage",
            "game_match_play",
            "game_team_talk",
            "game_match_sub",
            "game_match_tactics",
            "game_press_conference",
            "game_save",
            "game_save_as",
            "game_load_save",
            "game_open_panel",
            "game_inbox_list",
            "game_inbox_read",
            "game_inbox_options",
            "game_inbox_respond",
            "game_lineup_read",
            "game_lineup_set",
            "game_lineup_clear",
            "game_quick_pick",
            "game_roles_read",
            "game_tactic_effectiveness_read",
            "game_role_set",
            "game_player_instructions_read",
            "game_player_instructions_set",
            "game_team_sheet",
            "game_squad_register",
            "game_squad_numbers_set",
            "game_tactics_set",
            "game_people",
            "game_club_values",
            "game_board_requests",
            "game_club_vision_read",
            "game_club_vision_negotiate",
            "game_season_expectations_set",
            "game_squad_bonuses_set",
            "game_finances_read",
            "game_club_facilities_read",
            "game_board_request_make",
            "game_budget_adjust",
            "game_mls_read",
            "game_mls_salary_cap_adjust",
            "game_mls_draft",
            "game_mls_contract_budget",
            "game_mls_waiver_claim",
            "game_newgen_flags",
            "game_work_permit_read",
            "game_trial_read",
            "game_trial_manage",
            "game_expiring_contracts_read",
            "game_shortlists_list",
            "game_shortlist_select",
            "game_shortlists_manage",
            "game_opponent_report_read",
            "game_finances_projection_read",
            "game_affiliates_manage",
            "game_playable_leagues_manage",
            "game_player_follow",
            "game_national_pool_read",
            "game_national_squad_manage",
            "game_inbox_mark",
            "game_tactic_slot_manage",
            "game_team_selection_preset",
            "game_staff_adverts_manage",
            "game_cup_draw",
            "game_staff_read",
            "game_staff_search",
            "game_preferences_read",
            "game_preferences_set",
            "game_staff_responsibilities_read",
            "game_staff_responsibilities_set",
            "game_staff_responsibility_assign",
            "game_staff_advert_place",
            "game_staff_advert_applicants",
            "game_staff_dismiss",
            "game_staff_hire",
            "game_squad_dynamics_read",
            "game_player_talk",
            "game_agent_interact",
            "game_player_action",
            "game_scout_team",
            "game_scout_fixture",
            "game_youth_candidates_read",
            "game_reserve_teams_list",
            "game_reserve_team_read",
            "game_opposition_report_read",
            "game_data_hub_read",
            "game_set_piece_routine",
            "game_set_piece_priorities",
            "game_squad_move_player",
            "game_match_report_read",
            "game_match_stats_read",
            "game_match_shout",
            "game_captains_manage",
            "game_medical_read",
            "game_medical_manage",
            "game_standings_read",
            "game_competitions_list",
            "game_competition_read",
            "game_supporters_read",
            "game_promises_read",
            "game_internationals_read",
            "game_internationals_manage",
            "game_discipline_read",
            "game_discipline_manage",
            "game_holiday_go",
            "game_job_market_read",
            "game_job_apply",
            "game_career_manage",
            "game_transfer_activity_read",
            "game_transfer_clauses_read",
            "game_transfer_history_read",
            "game_friendly_arrange",
            "game_friendly_cancel",
            "game_training_intensity_read",
            "game_training_intensity_set",
            "game_training_schedule_set",
            "game_training_schedule_manage",
            "game_mentoring_manage",
            "game_mentoring_group_set",
            "game_individual_training_read",
            "game_individual_training_set",
            "game_training_coaches_manage",
            "game_player_training_manage",
            "game_event_log",
            "game_ui_tree",
            "game_ui_find",
            "game_ui_press",
            "game_ui_hover",
            "game_ui_pointer",
            "game_ui_set_value",
            "game_debug_reference_fields",
            "game_debug_inbox_fields",
            "save_list",
            "save_squad_list",
            "save_squad_analyze",
            "save_tactics_read",
            "save_next_match",
            "save_finances_read",
            "save_transfers_search",
            "save_squad_planner_read",
            "save_training_read",
            "save_facilities_read",
            "save_staff_list",
            "save_youth_and_loans_list",
            "save_staff_search",
            "save_competition_rankings",
            "save_match_depth_read",
            "save_tables_list",
            "save_table_read",
            "save_catalog_list",
            "save_catalog_import",
            "save_catalog_tables",
            "save_catalog_table_read",
            "save_catalog_compare",
            "save_backup_list",
            "save_backup_create",
            "save_backup_restore",
            "save_presets_list",
            "save_patch",
            "save_bulk",
            "save_undo",
            "save_newgen_scan",
            "save_newgen_roster",
            "save_newgen_list",
            "save_newgen_facepack_import",
            "save_newgen_facepack_status",
            "save_newgen_assign",
            "save_newgen_assign_all",
            "save_newgen_sync",
            "save_newgen_preview",
            "save_newgen_restore",
            "desktop_window_list",
            "desktop_capture",
            "desktop_click",
            "desktop_key",
            "desktop_type",
        ]
    );
    for tool in &tools {
        let name = tool["name"].as_str().unwrap();
        let description = tool["description"].as_str().unwrap();
        assert!(!description.trim().is_empty(), "{name} has no description");
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object", "{name} is not an object schema");
        assert_eq!(schema["additionalProperties"], json!(false), "{name}");
        let properties = schema["properties"].as_object().unwrap();
        for (property, definition) in properties {
            let description = definition["description"].as_str().unwrap_or_default();
            assert!(
                !description.trim().is_empty(),
                "{name}.{property} has no description"
            );
        }
        assert!(schema["required"].is_array(), "{name} has no required list");
        assert_eq!(tool["outputSchema"]["type"], json!("object"), "{name}");
        assert!(
            tool["outputSchema"]["properties"]["error"].is_object(),
            "{name}"
        );
        assert!(tool["_meta"]["backend"].is_string(), "{name}");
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
    let tools = tool_list();
    for tool in &tools {
        let name = tool["name"].as_str().unwrap();
        assert!(
            tool["title"]
                .as_str()
                .is_some_and(|title| !title.is_empty()),
            "{name} has no title"
        );
        let hints = tool["annotations"].as_object().unwrap();
        // Tools whose effect a later call cannot undo: an answer, a bid, a contract, a
        // registration sent, the calendar moved on, a save file overwritten.
        let destructive = [
            "game_affiliates_manage",
            "game_shortlists_manage",
            "game_national_squad_manage",
            "game_tactic_slot_manage",
            "game_staff_adverts_manage",
            "game_cup_draw",
            "game_inbox_respond",
            "game_transfer_offer",
            "game_transfer_offer_withdraw",
            "game_loan_recall",
            "game_player_release",
            "game_clause_activate",
            "game_player_offer_to_clubs",
            "game_contract_negotiate",
            "game_trade_offer",
            "game_squad_register",
            "game_advance",
            "game_save",
            "game_load_save",
            "game_staff_dismiss",
            "game_player_action",
            "game_scout_team",
            "game_set_piece_routine",
            "game_job_apply",
            "game_career_manage",
            "game_discipline_manage",
            "game_friendly_cancel",
            "save_backup_create",
            "save_backup_restore",
            "save_newgen_assign",
            "save_newgen_sync",
            "save_newgen_restore",
        ]
        .contains(&name);
        assert_eq!(hints["destructiveHint"], json!(destructive), "{name}");
        assert_eq!(hints["openWorldHint"], json!(false), "{name}");
        assert!(hints["readOnlyHint"].is_boolean(), "{name}");
    }

    let hint = |name: &str| {
        tools
            .iter()
            .find(|tool| tool["name"] == json!(name))
            .unwrap()["annotations"]["readOnlyHint"]
            .clone()
    };
    assert_eq!(hint("desktop_capture"), json!(true));
    assert_eq!(hint("desktop_click"), json!(false));
}

#[test]
fn an_unknown_method_is_method_not_found() {
    let response = respond(r#"{"jsonrpc":"2.0","id":9,"method":"resources/list"}"#);
    assert_eq!(response["id"], json!(9));
    assert_eq!(response["error"]["code"], json!(-32601));
}

#[test]
fn an_unknown_tool_is_invalid_params() {
    let response = tools_call("fm_teleport");
    assert_eq!(response["error"]["code"], json!(-32602));
    let message = response["error"]["message"].as_str().unwrap();
    assert!(message.contains("fm_teleport"), "{message}");
    assert!(message.contains("tools/list"), "{message}");
}

#[test]
fn an_old_name_is_not_kept_as_an_alias() {
    for old in [
        "fm_status",
        "quick_pick",
        "lineup_set",
        "squad_list",
        "screen_capture",
    ] {
        assert_eq!(tools_call(old)["error"]["code"], json!(-32602), "{old}");
    }
}

#[test]
fn server_status_reports_each_backend() {
    let _env = BridgeEnv::set(&closed_addr());
    let response = tools_call("server_status");
    assert_eq!(response["result"]["isError"], json!(false));
    let status = structured(&response);
    assert_eq!(status["version"], env!("CARGO_PKG_VERSION"));
    let backends = status["backends"].as_object().unwrap();
    assert_eq!(backends["save_reader"], json!(true));
    assert_eq!(backends["game_bridge"]["answering"], json!(false));
    assert!(backends["game_bridge"]["error"].is_object(), "{status}");
    assert!(status["saves"].is_u64());
    assert!(status["save_roots"].is_array());
}

/// Every schema is closed, so an unknown argument is refused before any backend runs: this
/// reaches every tool, including the ones that would launch the game or click the desktop.
#[test]
fn invalid_arguments_never_reach_a_backend() {
    let _env = BridgeEnv::set(&closed_addr());
    for tool in tool_list() {
        let name = tool["name"].as_str().unwrap();
        let error = error_of(&call(name, json!({"no_such_argument": true})));
        assert_eq!(error["code"], json!("invalid_argument"), "{name}");
        assert_eq!(error["backend"], json!("none"), "{name}");
        assert_eq!(error["retryable"], json!(false), "{name}");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("no_such_argument"), "{name}: {message}");
        let next = error["next_step"].as_str().unwrap();
        assert!(next.contains(name), "{name}: {next}");
    }
}

#[test]
fn a_missing_or_mistyped_argument_names_itself() {
    let error = error_of(&tools_call("game_inbox_respond"));
    assert_eq!(error["code"], json!("invalid_argument"));
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("index is required")
    );

    let error = error_of(&call("game_inbox_read", json!({"index": "3"})));
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("must be integer")
    );

    let error = error_of(&call("game_inbox_list", json!({"limit": 0})));
    assert!(error["message"].as_str().unwrap().contains("at least 1"));
}

#[test]
fn the_inbox_options_tool_lists_its_chain_flag() {
    let tools = tool_list();
    let options = tools
        .iter()
        .find(|tool| tool["name"] == json!("game_inbox_options"))
        .expect("game_inbox_options is listed");
    let schema = &options["inputSchema"];
    let properties = &schema["properties"];
    assert_eq!(properties["index"]["type"], json!("integer"));
    assert_eq!(properties["index"]["minimum"], json!(0));
    assert_eq!(schema["required"], json!(["index"]));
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
    let response = call("game_inbox_options", json!({"index": 3, "chain": true}));
    assert_eq!(response["result"]["isError"], json!(false));
    assert_eq!(structured(&response), json!({"options": []}));
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("inbox_options"));
    assert_eq!(request["index"], json!(3));
    assert_eq!(request["chain"], json!(true));
}

#[test]
fn the_inbox_respond_tool_lists_its_write_flags() {
    let tools = tool_list();
    let respond_tool = tools
        .iter()
        .find(|tool| tool["name"] == json!("game_inbox_respond"))
        .expect("game_inbox_respond is listed");
    let schema = &respond_tool["inputSchema"];
    let properties = &schema["properties"];
    assert_eq!(properties["index"]["type"], json!("integer"));
    assert_eq!(properties["index"]["minimum"], json!(0));
    assert_eq!(properties["option_index"]["type"], json!("integer"));
    assert_eq!(properties["option_index"]["minimum"], json!(0));
    assert_eq!(schema["required"], json!(["index", "option_index"]));
    assert_eq!(properties["apply"]["type"], json!("boolean"));
    assert_eq!(properties["apply"]["default"], json!(false));
    assert!(properties.get("confirm").is_none());
    assert_eq!(properties["accept_confirmation"]["type"], json!("boolean"));
    assert_eq!(properties["accept_confirmation"]["default"], json!(false));
    assert_eq!(respond_tool["annotations"]["readOnlyHint"], json!(false));
    assert_eq!(respond_tool["annotations"]["destructiveHint"], json!(true));
}

#[test]
fn inbox_respond_forwards_every_write_flag() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let seen_clone = seen.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let op = request["op"].as_str().unwrap().to_string();
        seen_clone.lock().unwrap().push(request);
        let result = match op.as_str() {
            "game_state" => json!({"phase": "in_game", "is_live_match": false}),
            "inbox_respond" => json!({"dispatched": true}),
            other => panic!("unexpected op {other}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let response = call(
        "game_inbox_respond",
        json!({"index": 4, "option_index": 2, "apply": true, "accept_confirmation": true}),
    );
    assert_eq!(response["result"]["isError"], json!(false));
    let requests = seen.lock().unwrap();
    let request = requests
        .iter()
        .find(|req| req["op"] == json!("inbox_respond"))
        .expect("inbox_respond sent");
    assert_eq!(request["index"], json!(4));
    assert_eq!(request["option_index"], json!(2));
    assert_eq!(request["confirm"], json!(true));
    assert_eq!(request["accept_confirmation"], json!(true));
}

#[test]
fn inbox_respond_defaults_to_dry_run_without_touching_bridge() {
    let _env = BridgeEnv::set(&closed_addr());
    let response = call("game_inbox_respond", json!({"index": 0, "option_index": 0}));
    assert_eq!(response["result"]["isError"], json!(false), "{response}");
    let reply = structured(&response);
    assert_eq!(reply["applied"], json!(false));
    assert_eq!(reply["dry_run"], json!(true));
    assert_eq!(reply["tool"], json!("game_inbox_respond"));
    assert_eq!(reply["planned"]["index"], json!(0));
    assert_eq!(reply["planned"]["option_index"], json!(0));
}

#[test]
fn write_tools_refuse_fail_closed_during_live_match_or_unknown_state() {
    for state in [
        json!({"phase": "in_match", "is_live_match": true}),
        json!({"phase": "in_game"}),
        json!({"phase": "main_menu", "is_live_match": null}),
    ] {
        let state_reply = state.clone();
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            assert_eq!(
                request["op"],
                json!("game_state"),
                "write must be blocked before dispatching to the game"
            );
            json!({"id": id_of(line), "ok": true, "result": state_reply}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let error = error_of(&call("game_save", json!({"apply": true})));
        assert_eq!(
            error["code"],
            json!("precondition_failed"),
            "{state}: {error}"
        );
    }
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
    let error = error_of(&call("game_inbox_options", json!({"index": 0})));
    assert_eq!(error["code"], json!("backend_error"));
    assert!(
        error["message"].as_str().unwrap().contains("chain=true"),
        "{error}"
    );
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("inbox_options"));
    assert_eq!(request["chain"], json!(false));
}

/// With the team selection screen closed the bridge reads no slot, so the tool refuses unsent.
#[test]
fn lineup_read_refuses_without_the_team_selection_screen() {
    let server = ScriptedServer::start(|line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({"phase": "in_game", "open_panels": ["PortalScreen"]}),
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let error = error_of(&tools_call("game_lineup_read"));
    assert_eq!(error["code"], json!("precondition_failed"));
    assert!(
        error["next_step"]
            .as_str()
            .unwrap()
            .contains("FullScreenTeamSelection")
    );
}

/// Script `game_state`, `lineup_read` and `squad_read` for the team selection screen.
fn lineup_server(pitch: Value, people: Value) -> ScriptedServer {
    ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({"phase": "in_game", "open_panels": ["FullScreenTeamSelection"]}),
            "lineup_read" => {
                json!({"total": null, "filled": null, "verified": false, "pitch": pitch})
            }
            "squad_read" => json!({"people": people}),
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    })
}

fn person(slot: i64) -> Value {
    json!({"person": format!("p{slot}"), "player_index": 100 + slot, "selection_index": slot})
}

/// The first open after a tactic change publishes no pitch record: the pitch then comes from the
/// selection `squad_read` lists.
#[test]
fn lineup_read_falls_back_to_the_selection_when_the_pitch_records_are_absent() {
    let pitch = json!({"source": "tactic-positions2", "total": null, "filled": null,
        "verified": false, "slots": [], "note": "no pitch position records were found"});
    let people: Vec<Value> = (-1..14).map(person).collect();
    let server = lineup_server(pitch, json!(people));
    let _env = BridgeEnv::set(server.addr());
    let reply = structured(&tools_call("game_lineup_read"));
    let pitch = &reply["pitch"];
    assert_eq!(pitch["source"], json!("squad_read"));
    assert_eq!(pitch["total"], json!(11));
    assert_eq!(pitch["filled"], json!(11));
    assert_eq!(pitch["verified"], json!(true));
    assert_eq!(pitch["slots"].as_array().unwrap().len(), 11);
    assert_eq!(pitch["slots"][3]["player"], json!("p3"));
    assert_eq!(
        pitch["bridge_note"],
        json!("no pitch position records were found")
    );
}

/// A missing holder leaves the count unknown rather than claiming a full lineup.
#[test]
fn lineup_read_fallback_does_not_claim_a_full_pitch() {
    let pitch = json!({"source": "tactic-positions2", "total": null, "slots": []});
    let people: Vec<Value> = (0..14).filter(|slot| *slot != 4).map(person).collect();
    let server = lineup_server(pitch, json!(people));
    let _env = BridgeEnv::set(server.addr());
    let reply = structured(&tools_call("game_lineup_read"));
    assert_eq!(reply["pitch"]["verified"], json!(false));
    assert_eq!(reply["pitch"]["filled"], json!(null));
    assert_eq!(reply["pitch"]["slots"][4]["empty"], json!(null));
}

/// A pitch the plugin did read is returned as it is, with no `squad_read` round trip.
#[test]
fn lineup_read_keeps_the_pitch_the_plugin_read() {
    let pitch = json!({"source": "tactic-positions2", "total": 11, "filled": 11,
        "verified": true, "slots": [{"slot": "16"}], "note": null});
    let server = lineup_server(pitch.clone(), json!([]));
    let _env = BridgeEnv::set(server.addr());
    let reply = structured(&tools_call("game_lineup_read"));
    assert_eq!(reply["pitch"], pitch);
}

/// A game tool with no bridge answering fails as `backend_unavailable`, retryable, naming the
/// address it tried and `game_launch` as the next step.
#[test]
fn game_tools_fail_honestly_without_a_bridge() {
    for (name, args) in [
        ("game_quick_pick", json!({"apply": true})),
        ("game_save", json!({"apply": true})),
        ("game_lineup_read", json!({})),
        ("game_state", json!({})),
    ] {
        let addr = closed_addr();
        let _env = BridgeEnv::set(&addr);
        let error = error_of(&call(name, args));
        assert_eq!(error["code"], json!("backend_unavailable"), "{name}");
        assert_eq!(error["backend"], json!("game_bridge"), "{name}");
        assert_eq!(error["retryable"], json!(true), "{name}");
        assert!(
            error["message"].as_str().unwrap().contains(&addr),
            "{name}: {error}"
        );
        assert!(
            error["next_step"].as_str().unwrap().contains("game_launch"),
            "{name}: {error}"
        );
    }
}

#[test]
fn an_experiment_load_never_uses_the_most_recent_save_op() {
    let server = TestServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":true,"result":{{"dispatched":true}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let name = "scoutr-experiment-012345abcdef";
    let response = call(
        "game_load_career",
        json!({"experiment": name, "apply": true}),
    );
    assert_eq!(response["result"]["isError"], json!(false));
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("load_experiment_save"));
    assert_eq!(request["experiment"], json!(name));
}

#[test]
fn game_event_log_maps_each_action_to_its_op() {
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
        let response = call("game_event_log", json!({"action": action, "apply": true}));
        assert_eq!(response["result"]["isError"], json!(false), "{action}");
        let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
        assert_eq!(request["op"], json!(op), "{action}");
    }
}

#[test]
fn game_event_log_start_asks_only_for_the_streams_named() {
    let (on, off) = (json!(true), Value::Null);
    for (arguments, ui, writes, contexts) in [
        (json!({"action": "start", "apply": true}), &off, &off, &off),
        (
            json!({"action": "start", "ui": true, "apply": true}),
            &on,
            &off,
            &off,
        ),
        (
            json!({"action": "start", "ui": true, "writes": true, "apply": true}),
            &on,
            &on,
            &off,
        ),
        (
            json!({"action": "start", "contexts": true, "apply": true}),
            &off,
            &off,
            &on,
        ),
        (
            json!({"action": "read", "writes": true, "contexts": true}),
            &off,
            &off,
            &off,
        ),
    ] {
        let server = TestServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"recording":true,"entries":[]}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(server.addr());
        let response = call("game_event_log", arguments.clone());
        assert_eq!(response["result"]["isError"], json!(false), "{arguments}");
        let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
        assert_eq!(&request["ui"], ui, "{arguments}");
        assert_eq!(&request["writes"], writes, "{arguments}");
        assert_eq!(&request["contexts"], contexts, "{arguments}");
    }
}

#[test]
fn game_event_log_refuses_an_unknown_action_without_a_bridge() {
    let error = error_of(&call("game_event_log", json!({"action": "clear"})));
    assert_eq!(error["code"], json!("invalid_argument"));
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("\"start\""), "{message}");
    assert!(message.contains("\"clear\""), "{message}");
}

#[test]
fn inbox_list_keeps_only_unread_rows_and_reports_the_counts() {
    let server = TestServer::start(|line| {
        assert!(line.contains(r#""op":"inbox_list""#), "{line}");
        assert!(line.contains(r#""detail":true"#), "{line}");
        format!(
            r#"{{"id":{},"ok":true,"result":{{"count":3,"messages":[{{"index":0,"id":"a","read":true}},{{"index":1,"id":"b","read":false}},{{"index":2,"id":"c","read":false}}]}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let response = call("game_inbox_list", json!({"unread_only": true, "limit": 1}));
    assert_eq!(response["result"]["isError"], json!(false));
    let reply = structured(&response);
    assert_eq!(reply["count"], json!(3));
    assert_eq!(reply["unread"], json!(2));
    assert_eq!(reply["returned"], json!(1));
    let messages = reply["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["id"], json!("b"));
}

#[test]
fn inbox_list_without_the_unread_filter_keeps_every_row() {
    let server = TestServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":true,"result":{{"count":2,"messages":[{{"index":0,"id":"a","read":true}},{{"index":1,"id":"b","read":false}}]}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = structured(&tools_call("game_inbox_list"));
    assert_eq!(reply["unread"], json!(1));
    assert_eq!(reply["returned"], json!(2));
    assert_eq!(reply["messages"].as_array().unwrap().len(), 2);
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
    let response = call("game_launch", json!({"apply": true}));
    assert_eq!(response["result"]["isError"], json!(false));
    let reply = structured(&response);
    assert_eq!(reply["launched"], json!(false));
    assert_eq!(reply["already_running"], json!(true));
    assert!(reply["next_step"].as_str().unwrap().contains("game_state"));
    let request: Value = serde_json::from_str(&server.request()).expect("the request is JSON");
    assert_eq!(request["op"], json!("ping"));
}

#[test]
fn full_truth_tools_enforce_fog_of_war_in_every_mode() {
    use crate::fog::{self, FogOfWar};
    use crate::instructions::FULL_TRUTH_TOOLS;

    let _env = BridgeEnv::set(&closed_addr());
    fog::set(FogOfWar::Unset);
    let status = structured(&tools_call("server_status"));
    assert_eq!(status["fog_of_war"], json!("unset"));

    let args_for = |tool_name: &str| {
        if tool_name == "save_transfers_search" {
            json!({ "name": "___fm_scoutr_fog_test_nonexistent___", "limit": 1, "contract_expiry_months": 6 })
        } else {
            json!({ "save": "/nonexistent/fm-scoutr-fog-test.fm" })
        }
    };

    // Unset: every full-truth tool is refused and names server_fog_of_war_set.
    for tool_name in FULL_TRUTH_TOOLS {
        let response = call(tool_name, args_for(tool_name));
        assert_eq!(response["result"]["isError"], json!(true), "{tool_name}");
        let err = &structured(&response)["error"];
        assert_eq!(err["code"], json!("precondition_failed"), "{tool_name}");
        assert!(
            err["next_step"]
                .as_str()
                .unwrap()
                .contains("server_fog_of_war_set"),
            "{tool_name}: {err}"
        );
    }

    // Mode "on": every full-truth tool is blocked; no ability fields are ever returned.
    let set_on = call(
        "server_fog_of_war_set",
        json!({ "mode": "on", "apply": true }),
    );
    assert_eq!(set_on["result"]["isError"], json!(false));
    assert_eq!(structured(&set_on)["fog_of_war"], json!("on"));
    assert_eq!(
        structured(&tools_call("server_status"))["fog_of_war"],
        json!("on")
    );
    for tool_name in FULL_TRUTH_TOOLS {
        let response = call(tool_name, args_for(tool_name));
        assert_eq!(response["result"]["isError"], json!(true), "{tool_name}");
        let body = structured(&response);
        assert_eq!(
            body["error"]["code"],
            json!("precondition_failed"),
            "{tool_name}"
        );
        assert_eq!(
            body["error"]["details"]["fog_of_war"],
            json!("on"),
            "{tool_name}"
        );
    }

    // Mode "off": every full-truth tool passes the fog guard and reaches the save reader.
    let set_off = call(
        "server_fog_of_war_set",
        json!({ "mode": "off", "apply": true }),
    );
    assert_eq!(set_off["result"]["isError"], json!(false));
    assert_eq!(structured(&set_off)["fog_of_war"], json!("off"));
    for tool_name in FULL_TRUTH_TOOLS {
        if tool_name == "save_transfers_search" {
            // Avoid decoding a large local save file in a unit test; assert fog::enforce allows it.
            assert!(fog::enforce(tool_name, &args_for(tool_name)).is_ok());
            continue;
        }
        let response = call(tool_name, args_for(tool_name));
        let err = &structured(&response)["error"];
        assert_ne!(
            err["code"],
            json!("precondition_failed"),
            "{tool_name} should pass fog guard when mode is off: {err}"
        );
    }
    fog::set(FogOfWar::Unset);
}

#[test]
fn managed_club_only_save_tools_block_other_clubs_when_fog_is_on_or_unset() {
    use crate::fog::{self, FogOfWar, MANAGED_CLUB_ONLY_WITH_FOG};

    let own_club = json!({ "save": "/nonexistent/fm-scoutr-fog-test.fm" });
    let other_club = json!({
        "save": "/nonexistent/fm-scoutr-fog-test.fm",
        "club": "Sporting CP"
    });

    for mode in [FogOfWar::Unset, FogOfWar::On] {
        fog::set(mode);
        for tool_name in MANAGED_CLUB_ONLY_WITH_FOG {
            let blocked = call(tool_name, other_club.clone());
            assert_eq!(
                structured(&blocked)["error"]["code"],
                json!("precondition_failed"),
                "{tool_name} in mode {mode:?} with explicit club"
            );
            let allowed = call(tool_name, own_club.clone());
            assert_ne!(
                structured(&allowed)["error"]["code"],
                json!("precondition_failed"),
                "{tool_name} in mode {mode:?} without club"
            );
        }
    }

    fog::set(FogOfWar::Off);
    for tool_name in MANAGED_CLUB_ONLY_WITH_FOG {
        let allowed = call(tool_name, other_club.clone());
        assert_ne!(
            structured(&allowed)["error"]["code"],
            json!("precondition_failed"),
            "{tool_name} with fog off and explicit club"
        );
    }
    fog::set(FogOfWar::Unset);
}

#[test]
fn analysis_tools_are_fog_on_safe() {
    use crate::fog::{self, FogOfWar};

    fog::set(FogOfWar::On);
    for tool_name in [
        "save_competition_rankings",
        "save_match_depth_read",
        "game_tactic_effectiveness_read",
    ] {
        assert!(
            fog::enforce(tool_name, &json!({})).is_ok(),
            "{tool_name} must be allowed when fog_of_war is on"
        );
    }
    fog::set(FogOfWar::Unset);
}

mod host_policy {
    use super::*;
    use crate::tools::TOOLS;

    fn modern_line(method: &str, mut params: Value) -> String {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": MODERN_PROTOCOL_VERSION,
            "io.modelcontextprotocol/clientCapabilities": {}
        });
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string()
    }

    fn respond_with(policy: Policy, line: &str) -> Value {
        let response = handle_stdio_line(line, &mut None, &policy).expect("a response line");
        serde_json::from_str(&response).expect("the response is JSON")
    }

    fn listed(policy: Policy) -> Vec<Value> {
        let response = respond_with(policy, &modern_line("tools/list", json!({})));
        response["result"]["tools"]
            .as_array()
            .expect("tools")
            .clone()
    }

    #[test]
    fn read_only_lists_and_runs_only_read_only_tools() {
        let policy = Policy {
            read_only: true,
            ..Policy::default()
        };
        let tools = listed(policy);
        assert!(!tools.is_empty());
        for tool in &tools {
            assert_eq!(
                tool["annotations"]["readOnlyHint"], true,
                "{}",
                tool["name"]
            );
        }
        let write = TOOLS
            .iter()
            .find(|tool| !tool.read_only)
            .expect("a write tool");
        let response = respond_with(
            policy,
            &modern_line("tools/call", json!({"name": write.name, "arguments": {}})),
        );
        assert_eq!(response["result"]["isError"], true);
        assert_eq!(
            response["result"]["structuredContent"]["error"]["code"],
            "precondition_failed"
        );
    }

    #[test]
    fn a_pinned_fog_ignores_the_callers_choice() {
        let policy = Policy {
            fog_of_war: Some(fog::FogOfWar::On),
            ..Policy::default()
        };
        for tool in listed(policy) {
            assert!(
                tool["inputSchema"]["properties"]
                    .get("fog_of_war")
                    .is_none(),
                "{} still offers fog_of_war",
                tool["name"]
            );
        }
        let response = respond_with(
            policy,
            &modern_line(
                "tools/call",
                json!({"name": "save_squad_list", "arguments": {"fog_of_war": "off"}}),
            ),
        );
        assert_eq!(response["result"]["isError"], true);
        assert_eq!(
            response["result"]["structuredContent"]["error"]["details"]["fog_of_war"],
            "on"
        );
    }

    #[test]
    fn a_pinned_fog_holds_for_legacy_calls_without_changing_their_arguments() {
        let policy = Policy {
            fog_of_war: Some(fog::FogOfWar::Off),
            ..Policy::default()
        };
        let arguments = json!({"save": "/nowhere.fm"});
        assert_eq!(
            policy
                .prepare(WireProtocol::Legacy, "save_squad_list", &arguments)
                .unwrap(),
            arguments
        );
        assert_eq!(
            policy
                .prepare(WireProtocol::Modern, "save_squad_list", &arguments)
                .unwrap()["fog_of_war"],
            "off"
        );
    }

    #[test]
    fn fog_on_hides_raw_row_reads() {
        let on = Policy {
            fog_of_war: Some(fog::FogOfWar::On),
            ..Policy::default()
        };
        let names: Vec<Value> = listed(on).iter().map(|tool| tool["name"].clone()).collect();
        for name in RAW_ROW_TOOLS {
            assert!(
                !names.contains(&json!(name)),
                "{name} is listed with the fog on"
            );
        }
        let off = Policy {
            fog_of_war: Some(fog::FogOfWar::Off),
            ..Policy::default()
        };
        let names: Vec<Value> = listed(off)
            .iter()
            .map(|tool| tool["name"].clone())
            .collect();
        assert!(names.contains(&json!("save_table_read")));
    }

    #[test]
    fn the_instructions_and_status_report_the_pinned_fog() {
        let _env = BridgeEnv::set("127.0.0.1:1");
        let policy = Policy {
            fog_of_war: Some(fog::FogOfWar::On),
            read_only: true,
            ..Policy::default()
        };
        let text = policy.instructions();
        assert!(text.starts_with(instructions::INSTRUCTIONS));
        assert!(text.contains("fog of war to \"on\""));
        assert!(text.contains("read-only"));
        assert_eq!(Policy::default().instructions(), instructions::INSTRUCTIONS);
        let response = respond_with(
            policy,
            &modern_line(
                "tools/call",
                json!({"name": "server_status", "arguments": {}}),
            ),
        );
        assert_eq!(response["result"]["structuredContent"]["fog_of_war"], "on");
    }

    #[test]
    fn the_default_policy_lists_every_tool() {
        assert_eq!(
            listed(Policy::default()).len(),
            tools::describe_for(WireProtocol::Modern).len()
        );
    }
}

#[test]
fn national_and_career_writes_preview_without_a_game_and_validate_mode() {
    let _env = BridgeEnv::set(&closed_addr());
    for (name, args) in [
        (
            "game_national_squad_manage",
            json!({"action":"call_up","player":"João Neves"}),
        ),
        (
            "game_inbox_mark",
            json!({"action":"unread","message_id":"news:27"}),
        ),
        (
            "game_tactic_slot_manage",
            json!({"action":"rename","slot":1,"new_name":"Attack"}),
        ),
        (
            "game_team_selection_preset",
            json!({"action":"save","name":"Titulares"}),
        ),
        (
            "game_staff_adverts_manage",
            json!({"action":"remove","advert":"Coach"}),
        ),
        ("game_cup_draw", json!({"action":"draw_all"})),
    ] {
        let response = call(name, args);
        assert_eq!(response["result"]["isError"], false, "{response}");
        let preview = structured(&response);
        assert_eq!(preview["dry_run"], true, "{name}");
        assert_eq!(preview["applied"], false);
    }
    for (name, args) in [
        (
            "game_tactic_slot_manage",
            json!({"action":"rename","slot":2}),
        ),
        (
            "game_staff_adverts_manage",
            json!({"action":"list","advert":"Coach"}),
        ),
        (
            "game_team_selection_preset",
            json!({"action":"load","name":"XI","new_name":"Y"}),
        ),
    ] {
        assert_eq!(call(name, args)["result"]["isError"], true);
    }
    assert!(!crate::engine::requires_apply(
        "game_staff_adverts_manage",
        &json!({})
    ));
    assert!(crate::engine::requires_apply(
        "game_staff_adverts_manage",
        &json!({"action":"remove","advert":"Coach"})
    ));
}

#[test]
fn game_ui_tree_forwards_optional_under_and_budget_and_keeps_default_empty() {
    let server = ScriptedServer::start(|line| {
        format!(
            r#"{{"id":{},"ok":true,"result":{{"documents":[],"nodes":0,"found":0,"truncated":false,"errors":[]}}}}"#,
            id_of(line)
        )
    });
    let _env = BridgeEnv::set(server.addr());

    let default_resp = call("game_ui_tree", json!({}));
    assert_eq!(default_resp["result"]["isError"], false, "{default_resp}");

    let scoped_resp = call(
        "game_ui_tree",
        json!({"under": "0/1/2", "max_depth": 24, "max_nodes": 5000}),
    );
    assert_eq!(scoped_resp["result"]["isError"], false, "{scoped_resp}");

    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["op"], "dump_ui");
    assert!(requests[0].get("under").is_none());
    assert!(requests[0].get("max_depth").is_none());
    assert!(requests[0].get("max_nodes").is_none());

    assert_eq!(requests[1]["op"], "dump_ui");
    assert_eq!(requests[1]["under"], "0/1/2");
    assert_eq!(requests[1]["max_depth"], 24);
    assert_eq!(requests[1]["max_nodes"], 5000);

    // Schema rejects out-of-range budget arguments before touching the bridge.
    let too_deep = call("game_ui_tree", json!({"max_depth": 33}));
    assert_eq!(error_of(&too_deep)["code"], "invalid_argument");
    let too_small = call("game_ui_tree", json!({"max_nodes": 50}));
    assert_eq!(error_of(&too_small)["code"], "invalid_argument");
}

#[test]
fn game_debug_reference_fields_supports_bound_mode_and_instance_fallback() {
    // 1. Static GetInstance() hit stays on reference_fields without calling bound_reference_fields.
    {
        let static_server = ScriptedServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"type":"FM.UI.BoardRequestReference","count":1,"properties":["Foo"],"values":false}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(static_server.addr());
        let static_resp = call(
            "game_debug_reference_fields",
            json!({"type": "BoardRequestReference"}),
        );
        assert_eq!(static_resp["result"]["isError"], false, "{static_resp}");
        let static_reqs = static_server.requests();
        assert_eq!(static_reqs.len(), 1);
        assert_eq!(static_reqs[0]["op"], "reference_fields");
    }

    // 2. Instance-shaped reference failing static GetInstance() falls back to bound_reference_fields.
    {
        let fallback_server = ScriptedServer::start(|line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let id = req["id"].as_i64().unwrap();
            match req["op"].as_str() {
                Some("reference_fields") => json!({
                    "id": id,
                    "ok": false,
                    "error": "InvalidOperationException: no static GetInstance()",
                })
                .to_string(),
                Some("bound_reference_fields") => json!({
                    "id": id,
                    "ok": true,
                    "result": {
                        "types": [{
                            "type": "FM.UI.PlayerReportReference",
                            "count": 1,
                            "properties": [{"name": "Person"}],
                            "contexts": ["PlayerContext"],
                        }],
                        "type_count": 1,
                        "complete": true,
                        "values": false,
                    },
                })
                .to_string(),
                other => panic!("unexpected op {other:?}"),
            }
        });
        let _env = BridgeEnv::set(fallback_server.addr());
        let fallback_resp = call(
            "game_debug_reference_fields",
            json!({"type": "PlayerReportReference"}),
        );
        assert_eq!(fallback_resp["result"]["isError"], false, "{fallback_resp}");
        assert_eq!(structured(&fallback_resp)["type_count"], 1);
        let reqs = fallback_server.requests();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0]["op"], "reference_fields");
        assert_eq!(reqs[1]["op"], "bound_reference_fields");
        assert_eq!(reqs[1]["type"], "PlayerReportReference");
    }

    // 3. Explicit bound: true works without type and forwards under/limit.
    {
        let bound_server = ScriptedServer::start(|line| {
            format!(
                r#"{{"id":{},"ok":true,"result":{{"types":[],"type_count":0,"complete":true,"values":false}}}}"#,
                id_of(line)
            )
        });
        let _env = BridgeEnv::set(bound_server.addr());
        let bound_resp = call(
            "game_debug_reference_fields",
            json!({"bound": true, "under": "TacticsPanel", "limit": 250}),
        );
        assert_eq!(bound_resp["result"]["isError"], false, "{bound_resp}");
        let bound_reqs = bound_server.requests();
        assert_eq!(bound_reqs.len(), 1);
        assert_eq!(bound_reqs[0]["op"], "bound_reference_fields");
        assert!(bound_reqs[0].get("type").is_none());
        assert_eq!(bound_reqs[0]["under"], "TacticsPanel");
        assert_eq!(bound_reqs[0]["limit"], 250);
    }

    // 4. Empty call without type or bound: true fails cleanly with invalid_argument.
    let empty_resp = call("game_debug_reference_fields", json!({}));
    assert_eq!(error_of(&empty_resp)["code"], "invalid_argument");

    // 5. Explicit bound: true against an older plugin returns precondition_failed.
    {
        let old_server = TestServer::start(|line| {
            json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'bound_reference_fields'",
            })
            .to_string()
        });
        let _env = BridgeEnv::set(old_server.addr());
        let old_resp = call("game_debug_reference_fields", json!({"bound": true}));
        assert_eq!(error_of(&old_resp)["code"], "precondition_failed");
    }
}
