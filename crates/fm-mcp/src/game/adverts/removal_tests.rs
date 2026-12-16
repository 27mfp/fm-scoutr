//! Exercise the real tool entry point against a scripted bridge only.
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake::{element, find},
    },
    reply::{Code, ToolResult},
};
use serde_json::{Value, json};

fn remove(case: &'static str) -> (ToolResult, usize, usize) {
    let mut sent = false;
    let mut scans = 0;
    let mut polls = 0;
    let mut resolved = 0;
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec!["RecruitmentScreen", "JobCentreCard"];
                if sent && (case == "modal" || (case == "late modal" && polls >= 2)) {
                    panels.push("GenericModalDialog");
                }
                json!({"is_live_match":false,"open_panels":panels})
            }
            "ui_find" => {
                if q["name"] == "JobCentreCard" {
                    scans += 1;
                }
                if q["name"] == "advert-title" {
                    polls += usize::from(sent);
                }
                let after = |mode: &str| sent && case == mode;
                let owner = if after("other owner") {
                    "ClubScreen"
                } else {
                    "RecruitmentScreen"
                };
                let card = if after("other card") { "9" } else { "0" };
                let list = format!("{card}/{}", if after("moved list") { 2 } else { 1 });
                let wrapper = if after("different list")
                    || (case == "preflight drift" && scans > 1)
                    || (case == "late preflight" && resolved >= 2)
                    || (case == "late list" && polls >= 2)
                {
                    "ActiveJobAdverts"
                } else {
                    "CurrentAdvertsList"
                };
                let mut nodes = vec![element(
                    card,
                    Some("JobCentreCard"),
                    "VisualElement",
                    None,
                    &[owner],
                )];
                let text =
                    |p: &str, name, value| element(p, Some(name), "SIText", Some(value), &[]);
                if after("detached zero") {
                    nodes.push(text("0/8", "AdvertsCount", "0"));
                } else if after("detached empty") {
                    nodes.push(text("0/8", "message", "No active job adverts."));
                } else {
                    let mut root = element(
                        &list,
                        Some(wrapper),
                        "VisualElement",
                        None,
                        &["JobCentreCard"],
                    );
                    root["children"] = json!(if sent { 1 } else { 2 });
                    nodes.push(root);
                    if !sent || (case == "transient zero" && polls > 1) {
                        nodes.extend([
                            text("0/1/0", "AdvertsCount", "1"),
                            element("0/1/1", Some("AdvertRow"), "VisualElement", None, &[]),
                            text("0/1/1/1", "advert-title", "Coach"),
                            element(
                                "0/1/1/2",
                                Some("RemoveJobAdvertButton"),
                                "SIButton",
                                None,
                                &[],
                            ),
                        ]);
                    } else if case == "explicit empty" {
                        nodes.push(text("0/1/3", "EmptyState", "Não existem anúncios ativos."));
                    } else {
                        nodes.push(text(&format!("{list}/0"), "AdvertsCount", "0"));
                    }
                }
                find(&nodes, &q)
            }
            "ui_bindings" => {
                resolved += 1;
                json!({"items":[]})
            }
            "ui_press" => {
                assert!(!sent);
                assert_eq!(q["path"], "0/1/1/2");
                sent = true;
                json!({})
            }
            op => panic!("unexpected operation: {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute(
        "game_staff_adverts_manage",
        &json!({"action":"remove","advert":"Coach","apply":true}),
    );
    let requests = server.requests();
    let presses = requests.iter().filter(|q| q["op"] == "ui_press").count();
    let reads = requests
        .iter()
        .skip_while(|q| q["op"] != "ui_press")
        .filter(|q| q["name"] == "AdvertsCount")
        .count();
    (result, presses, reads)
}

#[test]
fn rejects_a_different_or_transient_removal_receipt_without_dispatching_twice() {
    for case in [
        "detached zero",
        "detached empty",
        "other card",
        "moved list",
        "different list",
        "other owner",
        "modal",
        "late modal",
        "late list",
        "transient zero",
    ] {
        let (result, presses, _) = remove(case);
        assert_eq!(presses, 1, "{case}");
        let e = result.expect_err(case);
        assert_eq!(e.code, Code::NotConfirmed, "{case}");
        assert!(!e.retryable);
        assert!(e.next_step.contains("Do not repeat"));
        assert!(!e.next_step.contains("game_ui_press"));
    }
}

#[test]
fn refuses_a_changed_list_before_press_and_accepts_stable_same_list_empty() {
    for case in ["preflight drift", "late preflight"] {
        let (result, presses, _) = remove(case);
        assert_eq!(presses, 0, "{case}");
        assert_eq!(result.unwrap_err().code, Code::PreconditionFailed);
    }
    for case in ["exact zero", "explicit empty"] {
        let (result, presses, reads) = remove(case);
        assert_eq!(presses, 1);
        assert!(reads >= 2, "{case}");
        assert_eq!(result.unwrap(), json!({"removed":"Coach","verified":true}));
    }
}
