//! Automatic NewGen classification (#313): reads the NewGen flags the game binds on
//! `FM.UI.PersonReference` records. `save_newgen_roster` turns these rows into the trusted
//! roster.
use super::{bridge, scouting};
use crate::reply::{Backend, Code, ToolError, ToolResult};
use serde_json::{Value, json};

const SCREENS: [&str; 3] = ["current", "player_database", "squad"];

/// `game_newgen_flags`: read `UniqueId`, `Regenerated` and `IsPersonFemale` from the person
/// references the active screen binds. Read-only; nothing is clicked, sent or written.
pub fn newgen_flags(arguments: &Value) -> ToolResult {
    let screen = arguments
        .get("screen")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("current");
    if !SCREENS.contains(&screen) {
        return Err(ToolError::invalid(
            format!("unknown screen {screen:?}"),
            "Pass screen as current, player_database or squad.",
        ));
    }
    if screen == "player_database" {
        scouting::open_player_search_report()?;
    } else if screen == "squad" {
        const SQUAD: &str = "SquadScreen";
        bridge::open_tab(Some(SQUAD))?;
        super::ui::wait_for_panel(SQUAD, SQUAD)?;
        super::ui::pause();
    }
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| n.clamp(1, 64))
        .unwrap_or(24);
    let reply = bridge::newgen_flags(limit)?;
    if reply["complete"].as_bool() != Some(true) {
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            "the game did not finish reading the bound NewGen flags",
            "Open the screen with the players visible and retry; nothing was written.",
        )
        .with_details(reply));
    }
    let rows = reply["rows"].as_array().cloned().unwrap_or_default();
    let classified = rows
        .iter()
        .filter(|row| row["is_newgen"].is_boolean())
        .count();
    let mut out = json!({
        "tool": "game_newgen_flags",
        "screen": screen,
        "scope": reply["scope"],
        "persons": reply["persons"],
        "limit": limit,
        "truncated": reply["truncated"],
        "rows": rows,
        "rows_count": reply["rows"].as_array().map_or(0, Vec::len),
        "classified": classified,
    });
    if reply["persons"].as_u64().unwrap_or(0) == 0 {
        out["note"] = json!(
            "No FM.UI.PersonReference is bound on this screen, so nothing was classified; open a screen that lists people (squad or player_database)."
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn refuses_an_unknown_screen_without_calling_the_bridge() {
        let err = engine::execute("game_newgen_flags", &json!({"screen": "nowhere"})).unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
    }

    #[test]
    fn reads_rows_and_reports_how_many_carry_the_flag() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let srv = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "newgen_flags" => {
                    counter.fetch_add(1, Ordering::SeqCst);
                    json!({
                        "scope": "bound_person_references",
                        "persons": 3,
                        "truncated": false,
                        "complete": true,
                        "rows": [
                            {"unique_id": 2002082000, "is_newgen": true, "is_person_female": false},
                            {"unique_id": 28103590, "is_newgen": false, "is_person_female": false},
                            {"unique_id": null, "is_newgen": null, "is_person_female": null}
                        ]
                    })
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        let out = engine::execute("game_newgen_flags", &json!({})).unwrap();
        crate::tools::assert_reply_declared("game_newgen_flags", &out);
        assert_eq!(out["rows_count"], 3);
        assert_eq!(out["classified"], 2);
        assert_eq!(out["truncated"], false);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn an_incomplete_read_is_refused_rather_than_reported_as_a_classification() {
        let srv = ScriptedServer::start(|line| {
            json!({"id": id_of(line), "ok": true, "result": {"complete": false, "rows": []}})
                .to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        let err = engine::execute("game_newgen_flags", &json!({})).unwrap_err();
        assert_eq!(err.code, Code::NotConfirmed);
    }

    #[test]
    fn the_squad_screen_opens_the_squad_before_reading() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        let srv = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            seen.lock()
                .unwrap()
                .push(q["op"].as_str().unwrap().to_string());
            let result = match q["op"].as_str().unwrap() {
                "open_tab" => json!({"opened": true}),
                "game_state" => {
                    json!({"phase": "in_game", "is_live_match": false, "open_panels": ["SquadScreen"]})
                }
                "newgen_flags" => {
                    json!({"complete": true, "rows": [], "persons": 0, "truncated": false})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        let out = engine::execute("game_newgen_flags", &json!({"screen": "squad"})).unwrap();
        assert_eq!(out["screen"], "squad");
        assert!(out["note"].as_str().is_some());
        let seen = log.lock().unwrap();
        assert_eq!(seen.first().map(String::as_str), Some("open_tab"));
        assert_eq!(seen.last().map(String::as_str), Some("newgen_flags"));
        assert!(
            seen[1..seen.len() - 1].iter().any(|op| op == "game_state"),
            "the squad screen is waited for before the read: {seen:?}"
        );
    }
}
