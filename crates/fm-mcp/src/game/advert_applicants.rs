//! Staff advert applicants (#164): review the applicants a club's job advert produced and
//! dispatch the game's own interview, selection and contract-decision events.
//!
//! Fail-closed by construction: the applicant list is read from the club's
//! `DebugJobCandidatesInfo` property. Live on FM27 build `27314995` the property channel did not
//! open, so no event is dispatched on a bare index: an index without a verified candidate list
//! would be a guess about who is being interviewed.
use super::bridge;
use super::ui::pause;
use crate::reply::{Backend, Code, ToolError, ToolResult};
use serde_json::{Value, json};

const EVENT_OFFER_INTERVIEW: (u32, &str) = (893_546_033, "EventFmxOfferJobInterview");
const EVENT_CONTRACT_DECISION: (u32, &str) = (1_113_151_354, "EventFmxMakeContractDecision");
const EVENT_SELECT_STAFF: (u32, &str) = (
    2_051_367_284,
    "EventFmxTransferActivityPersonSelectionStaff",
);
const CANDIDATES_PROPERTY: &str = "DebugJobCandidatesInfo";
const HUMAN_PATH: [&str; 1] = ["Human"];
const CLUB_PATH: [&str; 2] = ["Human", "Club"];

fn path_vec(path: &[&str]) -> Vec<String> {
    path.iter().map(|s| (*s).to_string()).collect()
}

/// The applicant channel as the game delivered it. `count` is only set when the value is a list
/// this build can count; `delivered` says whether the property carried anything at all.
struct Candidates {
    delivered: bool,
    count: Option<usize>,
    raw: Value,
    note: Option<String>,
}

fn read_candidates() -> Result<Candidates, ToolError> {
    let reply = bridge::club_values(&[CANDIDATES_PROPERTY.to_string()])?;
    let entry = reply["values"]
        .as_array()
        .and_then(|values| {
            values
                .iter()
                .find(|value| value["name"] == json!(CANDIDATES_PROPERTY))
        })
        .cloned()
        .unwrap_or(Value::Null);
    let value = entry["value"].clone();
    let note = entry["note"].as_str().map(str::to_string);
    if value.is_null() {
        return Ok(Candidates {
            delivered: false,
            count: None,
            raw: entry,
            note: note.or_else(|| Some("the property delivered no value".to_string())),
        });
    }
    let items = match &value {
        Value::Array(items) => Some(items),
        Value::Object(fields) => fields.get("items").and_then(Value::as_array),
        _ => None,
    };
    let reported = value
        .as_object()
        .and_then(|fields| fields.get("count"))
        .and_then(Value::as_u64)
        .and_then(|count| usize::try_from(count).ok());
    // A list and its reported count must agree: the guard bounds an index on this number, so a
    // stale count could pass an index the delivered items never proved.
    let (count, note) = match (items.map(Vec::len), reported) {
        (Some(len), Some(reported)) if len != reported => (
            None,
            Some(format!(
                "the delivered {len} items and the reported count {reported} disagree"
            )),
        ),
        (Some(len), _) => (Some(len), note),
        (None, Some(reported)) => (
            None,
            Some(format!(
                "the property reported {reported} applicants but delivered no items"
            )),
        ),
        (None, None) => (None, note),
    };
    Ok(Candidates {
        delivered: true,
        count,
        raw: entry,
        note,
    })
}

fn candidates_reply(candidates: &Candidates) -> Value {
    json!({
        "property": CANDIDATES_PROPERTY,
        "delivered": candidates.delivered,
        "count": candidates.count,
        "raw": candidates.raw,
        "note": candidates.note,
    })
}

fn plan(action: &str) -> Result<(u32, &'static str, &'static [&'static str]), ToolError> {
    match action {
        "offer_interview" => Ok((
            EVENT_OFFER_INTERVIEW.0,
            EVENT_OFFER_INTERVIEW.1,
            &HUMAN_PATH,
        )),
        "contract_decision" => Ok((
            EVENT_CONTRACT_DECISION.0,
            EVENT_CONTRACT_DECISION.1,
            &HUMAN_PATH,
        )),
        "select" => Ok((EVENT_SELECT_STAFF.0, EVENT_SELECT_STAFF.1, &CLUB_PATH)),
        other => Err(ToolError::invalid(
            format!("unknown action {other:?}"),
            "Pass action as review, offer_interview, contract_decision or select.",
        )),
    }
}

/// `game_staff_advert_applicants`: review the club advert applicants, or dispatch one interview,
/// selection or contract-decision event against a verified candidate index.
pub fn run(arguments: &Value) -> ToolResult {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("review");
    if action == "review" {
        let candidates = read_candidates()?;
        let mut reply = json!({
            "tool": "game_staff_advert_applicants",
            "action": "review",
            "dry_run": true,
            "applied": false,
            "dispatched": false,
            "verified": false,
            "candidates": candidates_reply(&candidates),
        });
        if !candidates.delivered {
            reply["note"] = json!(
                "The game delivered no applicant list (DebugJobCandidatesInfo is null), so no candidate can be named or acted on. Advertise in the Job Centre and review applicants in the game."
            );
        }
        return Ok(reply);
    }
    let (event_id, event_name, target_path) = plan(action)?;
    let index = arguments
        .get("candidate_index")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| {
            ToolError::invalid(
                "candidate_index is required for this action",
                "Pass the 0-based index of an applicant from action review.",
            )
        })?;
    let apply = arguments
        .get("apply")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let before = read_candidates()?;
    let observed = before.count.ok_or_else(|| {
        ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!(
                "no verifiable staff applicant list: {CANDIDATES_PROPERTY} delivered {}",
                if before.delivered {
                    "a value this build cannot count"
                } else {
                    "no value"
                }
            ),
            "Open the Job Centre with an active club advert and read the applicants (action review) before dispatching; nothing was sent.",
        )
        .with_details(json!({ "candidates": candidates_reply(&before) }))
    })?;
    if let Some(expect) = arguments.get("expect_candidates").and_then(Value::as_u64)
        && usize::try_from(expect).ok() != Some(observed)
    {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("expected {expect} applicants but the game lists {observed}"),
            "Read the applicants again (action review) and pass expect_candidates matching them; nothing was sent.",
        )
        .with_details(json!({ "candidates": candidates_reply(&before) })));
    }
    if index >= observed {
        return Err(ToolError::new(
            Code::PreconditionFailed,
            Backend::GameBridge,
            format!("applicant index {index} is outside the {observed} listed applicants"),
            "Pass a candidate_index from action review; nothing was sent.",
        )
        .with_details(json!({ "candidates": candidates_reply(&before) })));
    }
    let target = path_vec(target_path);
    if !apply {
        return Ok(json!({
            "tool": "game_staff_advert_applicants",
            "action": action,
            "dry_run": true,
            "applied": false,
            "dispatched": false,
            "verified": false,
            "candidate_index": index,
            "candidates": candidates_reply(&before),
            "event_id": event_id,
            "event_name": event_name,
            "target": target,
            "next_step": "Dry run: the applicant list is readable. Call again with apply: true to dispatch the event. The game's payload grammar for this event is unverified: dispatch confirms delivery, not correctness.",
        }));
    }
    let sent = bridge::send_event_to_path(event_id, &target, json!({ "int": index }))?;
    if sent["dispatched"].as_bool() != Some(true) {
        return Err(ToolError::new(
            Code::NotConfirmed,
            Backend::GameBridge,
            format!("the game did not confirm {event_name} dispatch"),
            "Inspect the game state and retry; the event may or may not have been sent.",
        )
        .with_details(json!({ "dispatch": sent })));
    }
    pause();
    let after = read_candidates()?;
    let changed = candidates_reply(&before) != candidates_reply(&after);
    let mut reply = json!({
        "tool": "game_staff_advert_applicants",
        "action": action,
        "dry_run": false,
        "applied": true,
        "dispatched": true,
        "verified": changed,
        "candidate_index": index,
        "event_id": event_id,
        "event_name": event_name,
        "target": target,
        "dispatch": sent,
        "candidates_before": candidates_reply(&before),
        "candidates_after": candidates_reply(&after),
    });
    if !changed {
        reply["note"] = json!(
            "The game accepted the event; the applicant channel read the same before and after, so the effect is not independently confirmed."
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
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    fn server(delivered: bool, sent: Arc<Mutex<Vec<Value>>>) -> ScriptedServer {
        ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"phase": "in_game", "is_live_match": false}),
                "club_values" => {
                    let value = if delivered {
                        json!([{ "name": "A. Candidate" }, { "name": "B. Candidate" }])
                    } else {
                        Value::Null
                    };
                    json!({"club": "c", "note": null, "values": [{"name": CANDIDATES_PROPERTY, "type": null, "value": value, "note": null}]})
                }
                "send_event" => {
                    sent.lock().unwrap().push(q.clone());
                    json!({"dispatched": true, "event_id": q["event_id"], "target": {"type": "Human", "candidates": 1}})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        })
    }

    #[test]
    fn review_reports_a_missing_applicant_list_without_dispatch() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let srv = server(false, sent.clone());
        let _env = BridgeEnv::set(srv.addr());
        let reply = engine::execute("game_staff_advert_applicants", &json!({})).unwrap();
        crate::tools::assert_reply_declared("game_staff_advert_applicants", &reply);
        assert_eq!(reply["dispatched"], false);
        assert_eq!(reply["candidates"]["delivered"], false);
        assert!(reply["note"].as_str().is_some());
        assert!(sent.lock().unwrap().is_empty());
    }

    #[test]
    fn write_actions_refuse_an_unverified_list_and_bad_indexes() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        {
            let srv = server(false, sent.clone());
            let _env = BridgeEnv::set(srv.addr());
            for arguments in [
                json!({"action": "offer_interview", "candidate_index": 0, "apply": true}),
                json!({"action": "contract_decision", "candidate_index": 0}),
                json!({"action": "select", "candidate_index": 0, "apply": true}),
            ] {
                let err = engine::execute("game_staff_advert_applicants", &arguments).unwrap_err();
                assert_eq!(err.code, Code::PreconditionFailed, "case: {arguments}");
            }
            assert!(sent.lock().unwrap().is_empty());
        }
        {
            let srv = server(true, sent.clone());
            let _env = BridgeEnv::set(srv.addr());
            let err = engine::execute(
                "game_staff_advert_applicants",
                &json!({"action": "offer_interview", "candidate_index": 2, "apply": true}),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::PreconditionFailed);
            let err = engine::execute(
                "game_staff_advert_applicants",
                &json!({"action": "offer_interview", "candidate_index": 0, "expect_candidates": 3, "apply": true}),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::PreconditionFailed);
            let err = engine::execute(
                "game_staff_advert_applicants",
                &json!({"action": "offer_interview"}),
            )
            .unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument);
            assert!(sent.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn preview_and_apply_dispatch_the_verified_index() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let srv = server(true, sent.clone());
        let _env = BridgeEnv::set(srv.addr());
        let preview = engine::execute(
            "game_staff_advert_applicants",
            &json!({"action": "select", "candidate_index": 1}),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_staff_advert_applicants", &preview);
        assert_eq!(preview["dry_run"], true);
        assert_eq!(preview["candidates"]["count"], 2);
        assert!(
            preview["next_step"]
                .as_str()
                .unwrap()
                .contains("unverified")
        );
        assert!(sent.lock().unwrap().is_empty());
        let applied = engine::execute(
            "game_staff_advert_applicants",
            &json!({"action": "select", "candidate_index": 1, "apply": true}),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_staff_advert_applicants", &applied);
        assert_eq!(applied["dispatched"], true);
        assert_eq!(applied["verified"], false);
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["event_id"], EVENT_SELECT_STAFF.0);
        assert_eq!(sent[0]["target"]["path"], json!(CLUB_PATH));
        assert_eq!(sent[0]["value"]["int"], 1);
    }

    #[test]
    fn a_reported_count_that_disagrees_with_the_items_fails_closed() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let log = sent.clone();
        let srv = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"phase": "in_game", "is_live_match": false}),
                "club_values" => json!({"club": "c", "note": null, "values": [{
                    "name": CANDIDATES_PROPERTY,
                    "type": "List",
                    "value": {"count": 5, "items": [{"name": "A"}, {"name": "B"}]},
                    "note": "expanded list"
                }]}),
                "send_event" => {
                    log.lock().unwrap().push(q.clone());
                    json!({"dispatched": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        let review = engine::execute("game_staff_advert_applicants", &json!({})).unwrap();
        assert_eq!(review["candidates"]["delivered"], true);
        assert_eq!(review["candidates"]["count"], Value::Null);
        assert!(
            review["candidates"]["note"]
                .as_str()
                .unwrap()
                .contains("disagree")
        );
        let err = engine::execute(
            "game_staff_advert_applicants",
            &json!({"action": "offer_interview", "candidate_index": 0, "apply": true}),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::PreconditionFailed);
        assert!(sent.lock().unwrap().is_empty());
    }

    #[test]
    fn review_and_apply_never_dispatch_without_the_property_channel() {
        let dispatched = Arc::new(AtomicBool::new(false));
        let flag = dispatched.clone();
        let srv = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"phase": "in_game", "is_live_match": false}),
                "club_values" => json!({"club": null, "note": "not delivered", "values": []}),
                "send_event" => {
                    flag.store(true, Ordering::SeqCst);
                    json!({"dispatched": true})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        let review = engine::execute("game_staff_advert_applicants", &json!({})).unwrap();
        assert_eq!(review["candidates"]["delivered"], false);
        let err = engine::execute(
            "game_staff_advert_applicants",
            &json!({"action": "contract_decision", "candidate_index": 0, "apply": true}),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::PreconditionFailed);
        assert!(!dispatched.load(Ordering::SeqCst));
    }
}
