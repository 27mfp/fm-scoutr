//! #296: a recycled Job Centre UI path cannot change host during one list read.
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake::{element, find},
    },
    reply::Code,
};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fixture {
    Direct,
    PollZero,
    PollRows,
    PollOtherLineageZero,
    PollOtherLineageRows,
    PollOtherPath,
    DirectReceiptOtherLineage,
    PollReceiptOtherLineage,
}

fn list(fixture: Fixture) -> crate::reply::ToolResult {
    use Fixture::*;
    let poll = !matches!(fixture, Direct | DirectReceiptOtherLineage);
    let zero = matches!(fixture, PollZero | PollOtherLineageZero);
    let mut scans = 0;
    let mut received = false;
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({
                "open_panels":["RecruitmentScreen","JobCentreCard"],
                "is_live_match":false
            }),
            "ui_find" => {
                if q["name"] == "JobCentreCard" {
                    scans += 1;
                }
                let public_board = poll && scans < 2;
                let other_lineage =
                    (matches!(fixture, PollOtherLineageZero | PollOtherLineageRows) && scans >= 2)
                        || (matches!(fixture, DirectReceiptOtherLineage | PollReceiptOtherLineage)
                            && received);
                let owners: &[&str] = if other_lineage {
                    &["ClubScreen", "MainUIDocument-container"]
                } else {
                    &["RecruitmentScreen", "MainUIDocument-container"]
                };
                let card = if fixture == PollOtherPath && scans >= 2 {
                    "8"
                } else {
                    "0"
                };
                let mut centre =
                    element(card, Some("JobCentreCard"), "VisualElement", None, owners);
                // Ordinary hydration may change children; only the UI lineage is pinned.
                centre["children"] = json!(scans);
                let mut nodes = vec![centre];
                let text = |p: &str, n: &str, s: &str, a: &[&str]| {
                    element(p, Some(n), "SIText", Some(s), a)
                };
                if public_board {
                    nodes.extend([
                        text(
                            "0/2",
                            "CellText",
                            "Managerial Vacancies",
                            &["OpenCardButton"],
                        ),
                        text("0/3", "text", "Team", &["TIFO-TableHeaderTemplate"]),
                        text("0/4", "primary-text", "ENG", &["NationLink"]),
                        text("0/5", "Position", "5th", &["PositionValid-Switch"]),
                    ]);
                } else {
                    let list = format!("{card}/1");
                    let count = format!("{list}/0");
                    let row = format!("{list}/1");
                    let title = format!("{row}/0");
                    nodes.extend([
                        element(
                            &list,
                            Some("CurrentAdvertsList"),
                            "VisualElement",
                            None,
                            &["JobCentreCard"],
                        ),
                        text(&count, "AdvertsCount", if zero { "0" } else { "1" }, &[]),
                    ]);
                    if !zero {
                        nodes.extend([
                            element(&row, Some("AdvertRow"), "VisualElement", None, &[]),
                            text(&title, "advert-title", "Coach", &[]),
                        ]);
                    }
                    if q["under"] == list.as_str() && q["name"] == "AdvertsCount" {
                        // This root switches only after the actual advert receipt has started.
                        received = true;
                    }
                }
                find(&nodes, &q)
            }
            "ui_bindings" => json!({"items":[]}),
            op => panic!("list unexpectedly dispatched {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute("game_staff_adverts_manage", &json!({"action":"list"}));
    assert!(
        server.requests().iter().all(|q| matches!(
            q["op"].as_str(),
            Some("game_state" | "ui_find" | "ui_bindings")
        )),
        "{fixture:?}"
    );
    result
}

#[test]
fn rejects_a_different_job_centre_lineage_during_wait_or_successful_readback() {
    use Fixture::*;
    for (fixture, reason) in [
        (PollOtherLineageZero, "waiting for adverts"),
        (PollOtherLineageRows, "waiting for adverts"),
        (PollOtherPath, "waiting for adverts"),
        (DirectReceiptOtherLineage, "reading adverts"),
        (PollReceiptOtherLineage, "reading adverts"),
    ] {
        let err =
            list(fixture).expect_err("a changed Job Centre must not return adverts or totals");
        assert_eq!(err.code, Code::PreconditionFailed, "{fixture:?}");
        assert!(!err.retryable);
        assert!(err.message.contains(reason), "{fixture:?}: {err:?}");
    }
}

#[test]
fn same_job_centre_lineage_allows_existing_reads_and_named_list_hydration() {
    use Fixture::*;
    for (fixture, count, names) in [
        (Direct, 1, json!(["Coach"])),
        (PollZero, 0, json!([])),
        (PollRows, 1, json!(["Coach"])),
    ] {
        assert_eq!(
            list(fixture).unwrap(),
            json!({"adverts": names, "total": count, "scope":"visible_rows"}),
            "{fixture:?}"
        );
    }
}
