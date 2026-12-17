//! Synthetic contract cards through the tool registry, including the write guard.
//! No fixture here represents an independently read signed contract.
use super::*;
use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
use crate::game::ui::fake::{element, find};

const TOOL: &str = "game_contract_negotiate";

fn call(args: Value) -> ToolResult {
    let result = crate::tools::execute(TOOL, &args).unwrap();
    if let Ok(reply) = &result {
        crate::tools::assert_reply_declared(TOOL, reply);
    }
    result
}

fn label(path: &str, name: &str, text: &str, ancestors: &[&str]) -> Value {
    element(path, Some(name), "SIText", Some(text), ancestors)
}

fn card() -> Vec<Value> {
    vec![
        element("0/card", Some(CONTRACT_TOOL), "Panel", None, &[]),
        label("0/card/name", SENDER_NAME, "Test Person", &[]),
        label(
            "0/card/offer",
            "text",
            "Finalise Deal",
            &[ACTION_FRAME, ACTION_BUTTON],
        ),
        label(
            "0/card/leave",
            "text",
            "Walk Away",
            &[ACTION_FRAME, ACTION_BUTTON],
        ),
    ]
}

fn staff_card(role: &str, length: &str, years: &str) -> Vec<Value> {
    let mut screen = card();
    screen.extend([
        label("0/card/job", SENDER_JOB, role, &[]),
        label("0/card/num", "RecruitmentStaffCount", "2", &[]),
        label("0/card/max", "RecruitmentStaffMax", "5", &[]),
        element(
            "0/card/length",
            Some("contract-length-term"),
            "VisualElement",
            None,
            &[],
        ),
        label(
            "0/card/length/label",
            TERM_LABEL,
            length,
            &[TERM_LABEL_FRAME, "contract-length-term"],
        ),
        element(
            "0/card/length/choice",
            Some("inputs-combobox-default-default"),
            "SIDropdown",
            None,
            &[],
        ),
        label(
            "0/card/length/choice/text",
            "text",
            years,
            &["SelectionField"],
        ),
        // A background player list must not turn a staff card into a player card.
        element(
            "0/card2/list",
            Some("add-on-list"),
            "VisualElement",
            None,
            &[],
        ),
        element(
            "0/card2/menu",
            Some("add-bonus-dropdown"),
            "SIDropdown",
            None,
            &[],
        ),
        label("0/card2/menu/text", "text", "Add", &[]),
    ]);
    screen
}

fn player_card() -> Vec<Value> {
    let mut screen = card();
    screen.push(element(
        "0/card/list",
        Some("add-on-list"),
        "VisualElement",
        None,
        &[],
    ));
    for n in 0..18 {
        let path = format!("0/card/list/{n}");
        let mut amount = label(
            &format!("{path}/amount"),
            "preview",
            &format!("€{}", 100 + n),
            &["combobox"],
        );
        amount["classes"] = json!(["si-combobox__preview-element"]);
        let mut input = element(&format!("{path}/field"), None, MONEY_FIELD, None, &[]);
        input["shown"] = json!(false);
        screen.extend([
            label(
                &format!("{path}/label"),
                TERM_LABEL,
                "Appearance Fee",
                &[TERM_LABEL_FRAME, "add-on-list"],
            ),
            element(
                &format!("{path}/delete"),
                Some("buttons-controls-pc-default"),
                "SIButton",
                None,
                &[],
            ),
            amount,
            input,
        ]);
    }
    screen.push(label(
        "0/card/list/17/note",
        "warning",
        "Exceeds the maximum",
        &[],
    ));
    screen
}

#[derive(Clone, Copy)]
enum Response {
    ReadOnly,
    Truncated,
    Edit,
    Close,
    Reply,
    Propose,
    IncompleteStage,
}

fn server(mut screen: Vec<Value>, mode: Response) -> ScriptedServer {
    let mut open = true;
    let mut pressed = false;
    ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let result = match q["op"].as_str().unwrap() {
            "game_state" => json!({"phase":"in_game", "is_live_match":false,
                "open_panels": if open { vec![CONTRACT_TOOL] } else { vec![PLAYER_REPORT] }}),
            "ui_find" => {
                let mut found = find(&screen, &q);
                if matches!(mode, Response::Truncated) && q["name"] == TERM_LABEL {
                    found["matches"].as_array_mut().unwrap().truncate(15);
                    found["complete"] = json!(false);
                }
                if matches!(mode, Response::IncompleteStage)
                    && pressed
                    && q["name"] == "add-on-list"
                {
                    found["complete"] = json!(false);
                }
                found
            }
            "ui_set_value" if matches!(mode, Response::Edit) => {
                assert_eq!(q["path"], "0/card/list/17/field");
                assert_eq!(q["value"], 555);
                screen
                    .iter_mut()
                    .find(|el| el["path"] == "0/card/list/17/amount")
                    .unwrap()["text"] = json!("€555");
                json!({"value":555})
            }
            "ui_press" => {
                pressed = true;
                match (mode, q["path"].as_str().unwrap()) {
                    (Response::Close, "0/card/offer") | (Response::Reply, "0/card/exit") => {
                        open = false
                    }
                    (Response::Reply, "0/card/offer") => {
                        screen.push(label("0/card/reply", "text", "I accept.", &[BUBBLE]));
                        screen.push(label(
                            "0/card/exit",
                            "text",
                            "Exit",
                            &[RESPONSE_BUTTONS, ACTION_BUTTON],
                        ));
                    }
                    (Response::Propose | Response::IncompleteStage, "0/card/offer") => {
                        screen.push(label("0/card/reply", "text", "Try these terms.", &[BUBBLE]));
                        screen
                            .iter_mut()
                            .find(|el| el["path"] == "0/card/offer")
                            .unwrap()["text"] = json!("Suggest Terms");
                    }
                    _ => panic!("unexpected press: {q}"),
                }
                json!({"pressed":true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":result}).to_string()
    })
}

#[test]
fn staff_without_add_ons_does_not_probe_player_menus_or_accept_promises() {
    for (role, length, years) in [
        ("Scout", "Contract Length", "2 years"),
        ("Olheiro", "Duração do Contrato", "2 anos"),
    ] {
        let server = server(staff_card(role, length, years), Response::ReadOnly);
        let _env = BridgeEnv::set(server.addr());
        let reply = call(json!({})).unwrap();
        assert_eq!(reply["person"], "Test Person");
        assert_eq!(reply["job"], role);
        assert_eq!(reply["staff"]["recruitment"], "2/5");
        assert_eq!(
            reply["term_rows"],
            json!([{"term":length,"section":"main","value":years,"euros":null,
            "choice":true,"removable":false,"notes":[],"index":0,"occurrence":0}])
        );
        for key in ["promise_types", "bonus_types", "clause_types"] {
            assert!(reply.get(key).is_none());
        }
        let err = call(json!({"apply":true,"promises":[{"type":"Bonus"}]})).unwrap_err();
        assert_eq!(err.code, Code::PreconditionFailed);
        assert!(
            server
                .requests()
                .iter()
                .all(|q| matches!(q["op"].as_str(), Some("ui_find" | "game_state")))
        );
    }
}

#[test]
fn eighteen_rendered_add_ons_keep_distinct_amounts_occurrences_and_caps_through_a_tail_edit() {
    let server = server(player_card(), Response::Edit);
    let _env = BridgeEnv::set(server.addr());
    let reply = call(json!({})).unwrap();
    let rows = reply["term_rows"].as_array().unwrap();
    assert_eq!(rows.len(), 18);
    for (n, row) in rows.iter().enumerate() {
        assert_eq!(row["index"], n);
        assert_eq!(row["occurrence"], n);
        assert_eq!(row["section"], "add_on");
        assert_eq!(row["euros"], 100 + n);
        assert_eq!(row["removable"], true);
    }
    assert_eq!(reply["capped_terms"].as_array().unwrap().len(), 1);
    assert_eq!(reply["capped_terms"][0]["index"], 17);
    let err = call(json!({"apply":true,"set_terms":[{"term":"Appearance Fee","amount":555}]}))
        .unwrap_err();
    assert_eq!(err.code, Code::PreconditionFailed);
    let changed = call(
        json!({"apply":true,"set_terms":[{"term":"Appearance Fee","occurrence":17,"amount":555}]}),
    )
    .unwrap();
    assert_eq!(changed["terms_set"][0]["index"], 17);
    assert_eq!(changed["terms_set"][0]["euros"], 555);
    assert_eq!(changed["term_rows"][17]["euros"], 555);
    assert_eq!(changed["term_rows"][16]["euros"], 116);
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|q| q["op"] == "ui_set_value")
            .count(),
        1
    );
}

#[test]
fn a_partial_or_rebinding_list_neither_renumbers_the_tail_nor_signs() {
    for mode in [Response::Truncated, Response::ReadOnly] {
        let mut screen = player_card();
        if matches!(mode, Response::ReadOnly) {
            screen
                .iter_mut()
                .find(|el| el["path"] == "0/card/list/14/label")
                .unwrap()["text"] = json!("");
        }
        let server = server(screen, mode);
        let _env = BridgeEnv::set(server.addr());
        let reply = call(json!({})).unwrap();
        assert!(reply["term_rows"].is_null());
        assert!(reply["term_rows_error"].is_string());
        for args in [
            json!({"apply":true,"remove_terms":[14]}),
            json!({"apply":true,"action":"sign"}),
        ] {
            assert_eq!(call(args).unwrap_err().code, Code::NotConfirmed);
        }
        assert!(
            server
                .requests()
                .iter()
                .all(|q| matches!(q["op"].as_str(), Some("ui_find" | "game_state")))
        );
    }
}

#[test]
fn card_closure_even_after_an_affirmative_reply_is_not_signed_contract_evidence() {
    for (mode, closed, answer) in [
        (Response::Close, true, json!([])),
        (Response::Reply, true, json!(["I accept."])),
        (Response::Propose, false, json!(["Try these terms."])),
    ] {
        let server = server(staff_card("Scout", "Length", "2 years"), mode);
        let _env = BridgeEnv::set(server.addr());
        let reply = call(json!({"action":"sign","apply":true})).unwrap();
        let outcome = &reply["outcome"];
        assert_eq!(outcome["closed"], closed);
        assert_eq!(outcome["response"], answer);
        assert_eq!(outcome["verification_scope"], "negotiation_card_only");
        assert_eq!(outcome["contract_verified"], false);
        if closed {
            assert!(
                reply["next_step"]
                    .as_str()
                    .unwrap()
                    .contains("No signed contract was read back")
            );
        } else {
            assert_eq!(outcome["proposed"], true);
            assert_eq!(outcome["stage_agreed"], false);
        }
        assert_eq!(
            server
                .requests()
                .iter()
                .filter(|q| q["op"] == "ui_press" && q["path"] == "0/card/offer")
                .count(),
            1
        );
    }
}

#[test]
fn an_incomplete_stage_check_after_sign_must_not_invite_a_second_submission() {
    let server = server(player_card(), Response::IncompleteStage);
    let _env = BridgeEnv::set(server.addr());
    let error = call(json!({"action":"sign","apply":true})).unwrap_err();
    assert_eq!(error.code, Code::NotConfirmed);
    assert!(!error.retryable);
    let details = error.details.as_deref().unwrap();
    assert_eq!(details["submitted"], true);
    assert_eq!(details["contract_verified"], false);
    assert!(error.next_step.contains("Do not resubmit"));
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|q| q["op"] == "ui_press")
            .count(),
        1
    );
}
