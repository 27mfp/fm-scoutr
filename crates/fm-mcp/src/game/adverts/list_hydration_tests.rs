//! #296: after confirmed navigation, wait for the card to bind without navigating again.
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake::{element, find},
    },
    reply::{Code, ToolResult},
};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fixture {
    PublicAfterBlank,
    PublicAfterFilter,
    NamedZeroAfterFilter,
    NamedRowAfterFilter,
    StickyPublicThenDetachedZero,
    NeverBound,
    DetachedZero,
    DetachedEmpty,
    BadCount,
    WrongChrome,
    Incomplete,
    Foreign,
    OtherLineage,
    Modal,
    AlreadyOpen,
    RacedAlreadyOpen,
}

fn list(fixture: Fixture) -> (ToolResult, Vec<&'static str>, usize) {
    use Fixture::*;
    let mut primary = fixture == AlreadyOpen;
    let mut centre = primary;
    let mut states = 0;
    let mut root_reads = 0;
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => {
                states += 1;
                if fixture == RacedAlreadyOpen && states >= 2 {
                    primary = true;
                    centre = true;
                }
                let mut panels = vec![if primary {
                    "RecruitmentScreen"
                } else {
                    "TeamReportSite"
                }];
                if centre {
                    panels.push("JobCentreCard");
                }
                if fixture == Modal && root_reads >= 2 {
                    panels.push("GenericModalDialog");
                }
                json!({"is_live_match":false,"open_panels":panels})
            }
            "open_tab" => {
                assert_eq!(q["panel"], "RecruitmentScreen");
                assert!(!primary);
                primary = true;
                json!({})
            }
            "open_bound_secondary_tab" => {
                assert_eq!(q["panel"], "JobCentreCard");
                assert!(primary);
                assert!(!centre);
                centre = true;
                json!({"dispatched":true})
            }
            "ui_find" => {
                let mut nodes = vec![];
                if centre {
                    if q["name"] == "JobCentreCard" {
                        root_reads += 1;
                    }
                    if q["type"] == "SIText" && q["under"] == "0" && fixture == Incomplete {
                        return json!({"id":id_of(line),"ok":true,"result":{
                            "matches":[],"complete":false
                        }})
                        .to_string();
                    }
                    let owner = if fixture == OtherLineage && root_reads >= 2 {
                        "ClubScreen"
                    } else {
                        "RecruitmentScreen"
                    };
                    nodes.push(element(
                        "0",
                        Some("JobCentreCard"),
                        "VisualElement",
                        None,
                        &[owner],
                    ));
                    if fixture == Foreign {
                        nodes.push(element(
                            "7",
                            Some("NationalPoolButton"),
                            "SIButton",
                            None,
                            &["ManagingNationButtons"],
                        ));
                    }
                    let text = |p, n, s, a| element(p, n, "SIText", Some(s), a);
                    let shell = root_reads < 2
                        || matches!(
                            fixture,
                            NeverBound | AlreadyOpen | RacedAlreadyOpen | OtherLineage | Modal
                        );
                    if shell {
                        if fixture != PublicAfterBlank {
                            let owner = if fixture == WrongChrome {
                                "unrelated-panel"
                            } else {
                                "job-centre-filter"
                            };
                            nodes.push(text("0/2", None, "Filtrar", &[owner]));
                        }
                    } else if matches!(fixture, PublicAfterBlank | PublicAfterFilter)
                        || fixture == StickyPublicThenDetachedZero && root_reads == 2
                    {
                        nodes.extend([
                            text(
                                "0/2",
                                Some("CellText"),
                                "Managerial Vacancies",
                                &["OpenCardButton"],
                            ),
                            text("0/3", Some("text"), "Team", &["TIFO-TableHeaderTemplate"]),
                            text("0/4", Some("primary-text"), "ENG", &["NationLink"]),
                            text("0/5", Some("Position"), "5th", &["PositionValid-Switch"]),
                        ]);
                    } else {
                        match fixture {
                            NamedZeroAfterFilter | NamedRowAfterFilter => {
                                nodes.extend([
                                    element(
                                        "0/1",
                                        Some("CurrentAdvertsList"),
                                        "VisualElement",
                                        None,
                                        &["JobCentreCard"],
                                    ),
                                    text(
                                        "0/1/0",
                                        Some("AdvertsCount"),
                                        if fixture == NamedZeroAfterFilter {
                                            "0"
                                        } else {
                                            "1"
                                        },
                                        &[],
                                    ),
                                ]);
                                if fixture == NamedRowAfterFilter {
                                    nodes.extend([
                                        element(
                                            "0/1/1",
                                            Some("AdvertRow"),
                                            "VisualElement",
                                            None,
                                            &[],
                                        ),
                                        text("0/1/1/0", Some("advert-title"), "Coach", &[]),
                                    ]);
                                }
                            }
                            DetachedZero | StickyPublicThenDetachedZero => {
                                nodes.push(text("0/2", Some("AdvertsCount"), "0", &[]));
                            }
                            DetachedEmpty => {
                                nodes.push(text(
                                    "0/2",
                                    Some("message"),
                                    "No active job adverts.",
                                    &[],
                                ));
                            }
                            BadCount => nodes.push(text("0/2", Some("AdvertsCount"), "…", &[])),
                            _ => {}
                        }
                    }
                }
                find(&nodes, &q)
            }
            "ui_bindings" => json!({"items":[]}),
            "staff_adverts_list" => {
                return json!({
                    "id": id_of(line),
                    "ok": false,
                    "error": "NotSupportedException: unknown op 'staff_adverts_list'"
                })
                .to_string();
            }
            op => panic!("list unexpectedly dispatched {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute("game_staff_adverts_manage", &json!({}));
    let requests = server.requests();
    let navigation = requests
        .iter()
        .filter_map(|q| match q["op"].as_str().unwrap() {
            "open_tab" => Some("primary"),
            "open_bound_secondary_tab" => Some("secondary"),
            _ => None,
        })
        .collect();
    let queries = requests
        .iter()
        .filter(|q| {
            q["op"] == "ui_find"
                && (q["under"] == "0" || q["under"] == "0/1")
                && q["type"] == "SIText"
        })
        .count();
    (result, navigation, queries)
}

#[test]
fn fresh_confirmed_shell_polls_once_per_attempt_without_a_second_navigation() {
    use Fixture::*;
    for fixture in [
        PublicAfterBlank,
        PublicAfterFilter,
        StickyPublicThenDetachedZero,
    ] {
        let (got, navigation, queries) = list(fixture);
        assert_eq!(navigation, ["primary", "secondary"], "{fixture:?}");
        assert_eq!(queries, 4, "{fixture:?}");
        let e = got.unwrap_err();
        assert_eq!(e.code, Code::PreconditionFailed, "{fixture:?}");
        assert_eq!(
            *e.details.unwrap(),
            json!({"scope":"vacancy_board_only","panel":"JobCentreCard","total":null,"verified":false}),
            "{fixture:?}"
        );
    }
    for (fixture, ads, total) in [
        (NamedZeroAfterFilter, json!([]), 0),
        (NamedRowAfterFilter, json!(["Coach"]), 1),
    ] {
        let (got, navigation, queries) = list(fixture);
        assert_eq!(navigation, ["primary", "secondary"], "{fixture:?}");
        assert_eq!(queries, 2, "{fixture:?}");
        assert_eq!(
            got.unwrap(),
            json!({"adverts":ads,"scope":"visible_rows","total":total}),
            "{fixture:?}"
        );
    }
}

#[test]
fn shell_budget_does_not_authorize_detached_ambiguous_or_already_open_evidence() {
    use Fixture::*;
    for (fixture, queries, dispatched, reason) in [
        (NeverBound, 4, true, "no identifiable"),
        (DetachedZero, 2, true, "no identifiable"),
        (DetachedEmpty, 2, true, "no identifiable"),
        (BadCount, 2, true, "unreadable"),
        (WrongChrome, 1, true, "no identifiable"),
        (Incomplete, 1, true, "incomplete"),
        (Foreign, 0, true, "national-team"),
        (OtherLineage, 1, true, "changed while waiting"),
        (Modal, 1, true, "modal obscures"),
        (AlreadyOpen, 1, false, "no identifiable"),
        (RacedAlreadyOpen, 1, false, "no identifiable"),
    ] {
        let (got, navigation, observed) = list(fixture);
        assert_eq!(
            navigation.len(),
            if dispatched { 2 } else { 0 },
            "{fixture:?}"
        );
        assert_eq!(observed, queries, "{fixture:?}");
        let e = got.unwrap_err();
        assert_eq!(e.code, Code::PreconditionFailed, "{fixture:?}");
        assert!(!e.retryable);
        assert!(e.message.contains(reason), "{fixture:?}: {e:?}");
        assert!(e.details.as_ref().is_none_or(|d| d.get("total").is_none()));
    }
}
