use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn request(id: Value, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn modern(id: i32, method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    request(json!(id), method, params)
}

fn call(name: &str, arguments: Value) -> Value {
    json!({"name": name, "arguments": arguments})
}

fn exchange(messages: &[Value]) -> Vec<Value> {
    let absent_save_root =
        std::env::temp_dir().join(format!("fm-mcp-stdio-{}-absent", std::process::id()));
    assert!(!absent_save_root.exists());
    let mut child = Command::new(env!("CARGO_BIN_EXE_fm-mcp"))
        .env("FM_SCOUTR_SAVES", absent_save_root)
        .env(
            "FM_SCOUTR_NAMES",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/league-names.csv"),
        )
        .env("FM_BRIDGE_ADDR", "127.0.0.1:0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut input = child.stdin.take().unwrap();
        for message in messages {
            writeln!(input, "{message}").unwrap();
        }
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn legacy_clients_keep_the_handshake_catalog_and_tool_results() {
    let replies = exchange(&[
        request(
            json!("init"),
            "initialize",
            json!({
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "stdio-test", "version": "0"}
            }),
        ),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        request(json!(2), "tools/list", json!({})),
        request(json!(3), "tools/call", call("save_tables_list", json!({}))),
    ]);

    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["id"], "init");
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    let catalog = replies[1]["result"]["tools"].as_array().unwrap();
    assert!(
        catalog
            .iter()
            .any(|tool| tool["name"] == "server_fog_of_war_set")
    );
    let result = &replies[2]["result"];
    assert!(!result.as_object().unwrap().contains_key("resultType"));
    assert!(result["structuredContent"]["tables"].is_array());
}

#[test]
fn modern_clients_can_call_directly_and_discover_the_same_server() {
    let replies = exchange(&[
        modern(1, "tools/call", call("save_tables_list", json!({}))),
        modern(2, "server/discover", json!({})),
        modern(3, "tools/list", json!({})),
        modern(4, "tools/call", call("save_table_read", json!({}))),
    ]);

    assert_eq!(replies.len(), 4);
    for (index, reply) in replies.iter().enumerate() {
        assert_eq!(reply["id"], index + 1);
        assert_eq!(reply["result"]["resultType"], "complete", "{reply}");
        assert_eq!(
            reply["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
            "fm-mcp"
        );
    }
    assert!(replies[0]["result"]["structuredContent"]["tables"].is_array());
    assert_eq!(
        replies[1]["result"]["supportedVersions"],
        json!(["2026-07-28", "2025-06-18"])
    );
    assert!(replies[1]["result"]["capabilities"]["tools"].is_object());
    let catalog = replies[2]["result"]["tools"].as_array().unwrap();
    assert!(
        !catalog
            .iter()
            .any(|tool| tool["name"] == "server_fog_of_war_set")
    );
    let squad = catalog
        .iter()
        .find(|tool| tool["name"] == "save_squad_list")
        .unwrap();
    assert_eq!(
        squad["inputSchema"]["properties"]["fog_of_war"]["enum"],
        json!(["on", "off"])
    );
    for reply in &replies[1..3] {
        assert_eq!(reply["result"]["cacheScope"], "public");
        assert!(reply["result"]["ttlMs"].as_u64().unwrap() > 0);
    }
    assert_eq!(replies[3]["result"]["isError"], true);
    assert_eq!(
        replies[3]["result"]["structuredContent"]["error"]["code"],
        "invalid_argument"
    );
}

#[test]
fn modern_requests_validate_their_version_metadata_on_each_call() {
    let mut unsupported = modern(2, "tools/list", json!({}));
    unsupported["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2099-01-01");
    let mut missing = modern(3, "tools/list", json!({}));
    missing["params"]["_meta"]
        .as_object_mut()
        .unwrap()
        .remove("io.modelcontextprotocol/clientCapabilities");
    let replies = exchange(&[
        modern(1, "server/discover", json!({})),
        unsupported,
        missing,
        modern(4, "tools/list", json!({"cursor": "no-such-page"})),
        request(json!(5), "tools/list", json!({})),
        request(
            json!(6),
            "initialize",
            json!({"protocolVersion": "2025-06-18"}),
        ),
        request(json!(7), "ping", json!({})),
    ]);

    assert_eq!(
        replies[1]["error"],
        json!({
            "code": -32022,
            "message": "Unsupported protocol version",
            "data": {"supported": ["2026-07-28", "2025-06-18"], "requested": "2099-01-01"}
        })
    );
    assert_eq!(replies[2]["error"]["code"], -32602);
    assert_eq!(replies[3]["error"]["code"], -32602);
    assert_eq!(replies[4]["error"]["code"], -32602);
    assert_eq!(replies[5]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(replies[6]["result"], json!({}));
}

#[test]
fn modern_fog_of_war_is_isolated_from_legacy_clients_and_other_requests() {
    let replies = exchange(&[
        request(
            json!(1),
            "tools/call",
            call(
                "server_fog_of_war_set",
                json!({"mode": "off", "apply": true}),
            ),
        ),
        modern(2, "tools/call", call("save_squad_list", json!({}))),
        modern(
            3,
            "tools/call",
            call("save_squad_list", json!({"fog_of_war": "off"})),
        ),
        modern(
            4,
            "tools/call",
            call("save_squad_list", json!({"fog_of_war": "on"})),
        ),
        request(json!(5), "tools/call", call("save_squad_list", json!({}))),
    ]);

    let data = |index: usize| &replies[index]["result"]["structuredContent"];
    assert_eq!(data(0)["fog_of_war"], "off");
    assert_eq!(data(1)["error"]["code"], "precondition_failed");
    assert_eq!(data(2)["error"]["code"], "not_found");
    assert_eq!(data(3)["error"]["code"], "precondition_failed");
    assert_eq!(data(4)["error"]["code"], "not_found");
}

#[test]
fn request_ids_must_be_strings_or_integers() {
    let replies = exchange(
        &[json!(true), json!({}), json!([1]), json!(1.5), Value::Null]
            .map(|id| request(id, "ping", json!({}))),
    );
    assert_eq!(replies.len(), 5);
    for reply in replies {
        assert_eq!(reply["error"]["code"], -32600);
    }
}

#[test]
fn transfer_league_checks_fog_then_unique_names_before_loading_a_save() {
    let query = |id, league: &str, mode: &str| {
        let mut args = json!({"league":league, "contract_expiry_months":6});
        if !mode.is_empty() {
            args["fog_of_war"] = json!(mode);
        }
        modern(id, "tools/call", call("save_transfers_search", args))
    };
    let replies = exchange(&[
        query(1, "Liga Exemplo", ""),
        query(2, "Liga Exemplo", "on"),
        query(3, "Liga Exemplo", "off"),
        query(4, "Liga", "off"),
        query(5, "  liga única  ", "off"),
        query(6, "  ", "off"),
    ]);
    let error = |index: usize| &replies[index]["result"]["structuredContent"]["error"];
    assert_eq!(error(0)["details"]["fog_of_war"], "unset");
    assert_eq!(error(1)["details"]["fog_of_war"], "on");
    assert_eq!(error(2)["code"], "invalid_argument");
    assert!(
        error(2)["message"]
            .as_str()
            .unwrap()
            .contains("multiple competition")
    );
    assert_eq!(error(3)["code"], "not_found");
    assert!(
        error(3)["message"]
            .as_str()
            .unwrap()
            .contains("competition name map")
    );
    // The full name and expiry window reached the intentionally empty save root.
    assert!(
        error(4)["message"]
            .as_str()
            .unwrap()
            .contains("no save found")
    );
    assert_eq!(error(5)["code"], "invalid_argument");
}
