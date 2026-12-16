//! #296: prove that the real list entry reads or navigates only without a known modal.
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
    Clear,
    PollClear,
    NavigateClear,
    Initial,
    VisualOnly,
    DuringRead,
    DuringPoll,
    BeforePrimary,
    BeforeSecondary,
}

fn list(fixture: Fixture) -> (crate::reply::ToolResult, Vec<&'static str>) {
    use Fixture::*;
    let starts_elsewhere = matches!(fixture, NavigateClear | BeforePrimary | BeforeSecondary);
    let mut primary_open = !starts_elsewhere;
    let mut centre_open = !starts_elsewhere;
    let mut modal = matches!(fixture, Initial | VisualOnly);
    let mut scans = 0;
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec![if primary_open {
                    "RecruitmentScreen"
                } else {
                    "PortalScreen"
                }];
                if centre_open {
                    panels.push("JobCentreCard");
                }
                if modal && fixture != VisualOnly {
                    panels.push("GenericModalDialog");
                }
                json!({"is_live_match":false,"open_panels":panels})
            }
            "ui_find" => {
                if q["name"] == "JobCentreCard" {
                    scans += 1;
                }
                if (fixture == DuringRead && q["name"] == "AdvertsCount")
                    || (fixture == DuringPoll && scans >= 2)
                    || (fixture == BeforePrimary && q["name"] == "NationalPoolButton")
                {
                    modal = true;
                }
                let mut nodes = vec![];
                if modal {
                    nodes.push(element(
                        "9",
                        Some("GenericModalDialog"),
                        "VisualElement",
                        None,
                        &[],
                    ));
                }
                if centre_open {
                    nodes.push(element(
                        "0",
                        Some("JobCentreCard"),
                        "VisualElement",
                        None,
                        &["RecruitmentScreen"],
                    ));
                    let text = |p, n, s, a| element(p, Some(n), "SIText", Some(s), a);
                    if matches!(fixture, PollClear | DuringPoll) && scans < 2 {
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
                        nodes.extend([
                            element(
                                "0/1",
                                Some("CurrentAdvertsList"),
                                "VisualElement",
                                None,
                                &[],
                            ),
                            text("0/1/0", "AdvertsCount", "1", &[]),
                            element("0/1/1", Some("AdvertRow"), "VisualElement", None, &[]),
                            text("0/1/1/0", "advert-title", "Coach", &[]),
                        ]);
                    }
                }
                find(&nodes, &q)
            }
            "open_tab" => {
                assert_eq!(q["panel"], "RecruitmentScreen");
                primary_open = true;
                if fixture == BeforeSecondary {
                    modal = true;
                }
                json!({})
            }
            "open_bound_secondary_tab" => {
                assert_eq!(q["panel"], "JobCentreCard");
                centre_open = true;
                json!({"dispatched":true})
            }
            op => panic!("list unexpectedly dispatched {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute("game_staff_adverts_manage", &json!({"action":"list"}));
    let navigation = server
        .requests()
        .iter()
        .filter_map(|q| match q["op"].as_str().unwrap() {
            "open_tab" => Some("primary"),
            "open_bound_secondary_tab" => Some("secondary"),
            _ => None,
        })
        .collect();
    (result, navigation)
}

#[test]
fn rejects_a_modal_at_entry_readback_or_navigation_without_a_dispatch_behind_it() {
    use Fixture::*;
    for (fixture, expected_navigation) in [
        (Initial, &[][..]),
        (VisualOnly, &[]),
        (DuringRead, &[]),
        (DuringPoll, &[]),
        (BeforePrimary, &[]),
        (BeforeSecondary, &["primary"]),
    ] {
        let (got, navigation) = list(fixture);
        assert_eq!(navigation, expected_navigation, "{fixture:?}");
        let e = got.expect_err("an obscured list must not return adverts or totals");
        assert_eq!(e.code, Code::PreconditionFailed, "{fixture:?}");
        assert!(!e.retryable);
        assert_eq!(e.details.unwrap()["blocking_dialog"], "GenericModalDialog");
    }
}

#[test]
fn preserves_unobscured_lists_late_real_evidence_and_existing_navigation() {
    use Fixture::*;
    for (fixture, expected_navigation) in [
        (Clear, &[][..]),
        (PollClear, &[]),
        (NavigateClear, &["primary", "secondary"]),
    ] {
        let (got, navigation) = list(fixture);
        assert_eq!(navigation, expected_navigation, "{fixture:?}");
        assert_eq!(
            got.unwrap(),
            json!({"adverts":["Coach"],"scope":"visible_rows","total":1}),
            "{fixture:?}"
        );
    }
}
