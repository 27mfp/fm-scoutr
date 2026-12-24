//! Scout the manager's next fixture through the game's native event (ADR 0011).
use super::{bridge, ui::pause};
use crate::reply::{Backend, Code, ToolError, ToolResult};
use serde_json::{Value, json};

const EVENT_HUMAN_SCOUT_FIXTURE: u32 = 1_714_449_993;
const EVENT_NAME: &str = "EventFmxHumanScoutFixture";
const TARGET_PATH: [&str; 1] = ["Human"];
const FIXTURE_PATH: [&str; 3] = ["Human", "Team", "NextFixture"];
const SCOUTED_REPORTS_PROPERTY: &str = "MainTeam.ScoutedTeamReports";

fn path_vec(path: &[&str]) -> Vec<String> {
    path.iter().map(|s| (*s).to_string()).collect()
}

fn resolve_reference(path: &[&str], expected_type: &str) -> Result<Value, ToolError> {
    let resolved = bridge::binding_value(&path_vec(path))?;
    let found = resolved["found"].as_bool() == Some(true);
    let kind = resolved["kind"].as_str().unwrap_or_default();
    let actual_type = resolved["type"].as_str().unwrap_or_default();
    let candidates = resolved["candidates"].as_u64().unwrap_or(0);
    if !found || kind != "reference" || actual_type != expected_type || candidates != 1 {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "no unique bound {expected_type} at {} (found={found}, kind={kind}, type={actual_type}, candidates={candidates})",
                path.join(".")
            ),
            "Open the manager overview so the next fixture is bound, then retry.",
        ));
    }
    Ok(json!({
        "path": path,
        "type": actual_type,
        "kind": kind,
        "candidates": candidates,
    }))
}

fn scouted_reports() -> Option<Value> {
    let reply = bridge::club_values(&[SCOUTED_REPORTS_PROPERTY.to_string()]).ok()?;
    reply["values"]
        .as_array()?
        .iter()
        .find(|value| value["name"] == json!(SCOUTED_REPORTS_PROPERTY))
        .map(|value| value["value"].clone())
}

/// `game_scout_fixture`: preview or dispatch `EventFmxHumanScoutFixture` for the bound next
/// fixture. Preview verifies the human target and fixture references; apply dispatches and
/// compares the scouted-team-reports list before and after when it is readable.
pub fn scout_fixture(arguments: &Value) -> ToolResult {
    if let Some(fixture) = arguments.get("fixture").and_then(Value::as_str)
        && fixture != "next"
    {
        return Err(ToolError::invalid(
            format!("unknown fixture {fixture:?}"),
            "Pass fixture as \"next\" or omit it.",
        ));
    }
    let target = resolve_reference(&TARGET_PATH, "FM.UI.PersonReference")?;
    let fixture_binding = resolve_reference(&FIXTURE_PATH, "FM.UI.FixtureReference")?;
    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !apply {
        return Ok(json!({
            "dry_run": true,
            "applied": false,
            "tool": "game_scout_fixture",
            "fixture": "next",
            "event_id": EVENT_HUMAN_SCOUT_FIXTURE,
            "event_name": EVENT_NAME,
            "target": target,
            "fixture_binding": fixture_binding,
            "next_step": "Dry run: the next fixture binding is unique. Call again with apply: true to dispatch the scouting event.",
        }));
    }
    let before = scouted_reports();
    let sent = bridge::send_event_to_path(
        EVENT_HUMAN_SCOUT_FIXTURE,
        &path_vec(&TARGET_PATH),
        json!({ "node": path_vec(&FIXTURE_PATH) }),
    )?;
    if sent["dispatched"].as_bool() != Some(true) {
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            format!("the game did not confirm {EVENT_NAME} dispatch"),
            "Inspect the game state and retry; the event may or may not have been sent.",
        )
        .with_details(json!({ "dispatch": sent })));
    }
    pause();
    let after = scouted_reports();
    let readable = before.is_some() && after.is_some();
    let verified = readable && before != after;
    let mut reply = json!({
        "applied": true,
        "dry_run": false,
        "tool": "game_scout_fixture",
        "fixture": "next",
        "event_id": EVENT_HUMAN_SCOUT_FIXTURE,
        "event_name": EVENT_NAME,
        "target": target,
        "fixture_binding": fixture_binding,
        "dispatched": true,
        "dispatch": sent,
        "readback_available": readable,
        "verified": verified,
    });
    if before.is_some() || after.is_some() {
        reply["scouted_team_reports_before"] = json!(before);
        reply["scouted_team_reports_after"] = json!(after);
    }
    if !readable {
        reply["note"] = json!(
            "The game accepted EventFmxHumanScoutFixture; the scouted team reports list could not be read back, so only dispatch is confirmed."
        );
    } else if !verified {
        reply["note"] = json!(
            "The game accepted EventFmxHumanScoutFixture; the scouted team reports list was unchanged (the next opponent may already be scouted or the list may not refresh immediately)."
        );
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    fn server(
        sent: Arc<AtomicBool>,
        changed: Arc<AtomicBool>,
        mark_changed: bool,
    ) -> ScriptedServer {
        ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"phase": "in_game", "is_live_match": false}),
                "binding_value" => {
                    let path = q["path"].as_array().unwrap();
                    let expected = if path.len() == 1 {
                        "FM.UI.PersonReference"
                    } else {
                        "FM.UI.FixtureReference"
                    };
                    json!({"found": true, "type": expected, "kind": "reference", "candidates": 1})
                }
                "club_values" => {
                    let count = if changed.load(Ordering::SeqCst) { 2 } else { 1 };
                    json!({"club": "c", "values": [{"name": SCOUTED_REPORTS_PROPERTY, "value": {"count": count, "items": [], "truncated": false}}], "note": null})
                }
                "send_event" => {
                    assert_eq!(q["event_id"], json!(EVENT_HUMAN_SCOUT_FIXTURE));
                    assert_eq!(q["target"]["path"], json!(TARGET_PATH));
                    assert_eq!(q["value"]["node"], json!(FIXTURE_PATH));
                    sent.store(true, Ordering::SeqCst);
                    if mark_changed {
                        changed.store(true, Ordering::SeqCst);
                    }
                    json!({"dispatched": true, "event_id": EVENT_HUMAN_SCOUT_FIXTURE, "target": {"type": "Human", "candidates": 1}})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        })
    }

    #[test]
    fn preview_and_apply_verify_bindings_and_report_dispatch() {
        let sent = Arc::new(AtomicBool::new(false));
        let changed = Arc::new(AtomicBool::new(false));
        let srv = server(sent.clone(), changed, true);
        let _env = BridgeEnv::set(srv.addr());
        let preview = engine::execute("game_scout_fixture", &json!({})).unwrap();
        crate::tools::assert_reply_declared("game_scout_fixture", &preview);
        assert_eq!(preview["dry_run"], true);
        assert_eq!(preview["applied"], false);
        assert!(!sent.load(Ordering::SeqCst));
        let applied = engine::execute("game_scout_fixture", &json!({"apply": true})).unwrap();
        crate::tools::assert_reply_declared("game_scout_fixture", &applied);
        assert_eq!(applied["applied"], true);
        assert_eq!(applied["dispatched"], true);
        assert_eq!(applied["verified"], true);
        assert!(sent.load(Ordering::SeqCst));
    }

    #[test]
    fn apply_reports_unverified_when_scouted_reports_are_unchanged() {
        let sent = Arc::new(AtomicBool::new(false));
        let changed = Arc::new(AtomicBool::new(false));
        let srv = server(sent.clone(), changed, false);
        let _env = BridgeEnv::set(srv.addr());
        let applied = engine::execute("game_scout_fixture", &json!({"apply": true})).unwrap();
        crate::tools::assert_reply_declared("game_scout_fixture", &applied);
        assert_eq!(applied["dispatched"], true);
        assert_eq!(applied["verified"], false);
        assert!(applied["note"].as_str().is_some());
        assert!(sent.load(Ordering::SeqCst));
    }

    #[test]
    fn rejects_ambiguous_person_or_fixture_bindings_before_dispatch() {
        for ambiguous_len in [1usize, 3] {
            let srv = ScriptedServer::start(move |line| {
                let q: Value = serde_json::from_str(line).unwrap();
                let result = match q["op"].as_str().unwrap() {
                    "binding_value" => {
                        let path = q["path"].as_array().unwrap();
                        let expected = if path.len() == 1 {
                            "FM.UI.PersonReference"
                        } else {
                            "FM.UI.FixtureReference"
                        };
                        let candidates = if path.len() == ambiguous_len { 2 } else { 1 };
                        json!({"found": true, "type": expected, "kind": "reference", "candidates": candidates})
                    }
                    op => panic!("unexpected op {op}"),
                };
                json!({"id": id_of(line), "ok": true, "result": result}).to_string()
            });
            let _env = BridgeEnv::set(srv.addr());
            let err = engine::execute("game_scout_fixture", &json!({})).unwrap_err();
            assert_eq!(err.code, Code::PreconditionFailed);
            assert!(err.message.contains("candidates=2"));
        }
    }
}
