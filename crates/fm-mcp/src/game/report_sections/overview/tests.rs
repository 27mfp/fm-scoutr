use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake,
    },
    reply::Code,
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

const ROOT: &str = "0/7";
const BODY: &str = "0/7/2";
const MATCH: &str = "0/7/2/0/0";
const TEAM: &str = "0/7/2/0/0/1/0";
const TITLE: &str = "0/7/1/0/0";
const FORMATION: &str = "0/7/1/1/0";

fn node(path: &str, name: &str, value: Option<&str>, ancestors: &[&str]) -> Value {
    fake::element(
        path,
        Some(name),
        if value.is_some() {
            "SIText"
        } else {
            "VisualElement"
        },
        value,
        ancestors,
    )
}

fn fixture(portuguese: bool) -> Vec<Value> {
    let (tab, formation, club, standing, summary) = if portuguese {
        (
            "Visão geral",
            "Análise da Formação",
            "San Jose",
            "15º na MLS",
            "Um jogo disputado.",
        )
    } else {
        (
            "Overview",
            "Formation Analysis",
            "Santa Clara",
            "12th in Liga Portugal",
            "A close match.",
        )
    };
    let mut button = node(
        "0/7/1/0",
        "navigation-tab-default-default",
        None,
        &["Overview", "TabButtons", "TeamReport"],
    );
    button["type"] = json!("SIButton");
    button["classes"] = json!([
        "navigation-tab-default-default--active-false",
        "navigation-tab-default-default--active-true",
        "buttongroup__button--active"
    ]);
    let mut nodes = vec![
        node(ROOT, "TeamReportSite", None, &[]),
        button,
        node(
            TITLE,
            "navigation-tab-title-text",
            Some(tab),
            &[
                "navigation-tab-default-default",
                "Overview",
                "TabButtons",
                "TeamReport",
            ],
        ),
        node(
            FORMATION,
            "navigation-tab-title-text",
            Some(formation),
            &[
                "navigation-tab-default-default",
                "FormationAnalysis",
                "TabButtons",
                "TeamReport",
            ],
        ),
        node(
            BODY,
            "Overview-Content",
            None,
            &["content-container", "GridSafeArea", "Card-frame"],
        ),
        node(
            MATCH,
            "MatchInfoFrame",
            None,
            &["UpcommingMatch", "UpcomingMatch", "Overview-Content"],
        ),
        node(
            TEAM,
            "TeamNameContent",
            None,
            &["TeamOverviewBlock", "MatchInfoFrame"],
        ),
        node(
            &format!("{TEAM}/0"),
            "text",
            Some(club),
            &["TeamNameContent", "TeamOverviewBlock", "MatchInfoFrame"],
        ),
        node(
            &format!("{TEAM}/1"),
            "text",
            Some(standing),
            &["TeamNameContent", "TeamOverviewBlock", "MatchInfoFrame"],
        ),
        node(
            "0/7/2/1/0",
            "primary-text",
            Some("Manager Name"),
            &[
                "Frame",
                "data_display-cell-combo_cell-default-type-player-icon",
            ],
        ),
        node(
            "0/7/2/2/0",
            "text",
            Some("Report news"),
            &["Frame", "NewsRow"],
        ),
        node(
            "0/7/2/3/0",
            "text",
            Some(summary),
            &["Frame", "MatchSummaryFrame"],
        ),
        node("0/7/2/4/0", "Value", Some("88%"), &["BindingRoot"]),
        node("0/7/2/4/1", "Label", Some("Short Passes"), &["BindingRoot"]),
        node("0/7/2/4/2", "title-text", Some("Team Metrics"), &["Frame"]),
        node(
            "0/7/2/7/0",
            "text",
            Some("DC"),
            &["Frame", "NotablePlayerProfile"],
        ),
        node(
            "0/7/2/7/1",
            "text",
            Some("Notable Player"),
            &[
                "data_display-cell-standard-small-1",
                "Frame",
                "NotablePlayerProfile",
            ],
        ),
        node(
            "0/7/2/7/2",
            "text",
            Some("Goals"),
            &["Frame", "NotablePlayerProfile"],
        ),
        node(
            "0/7/2/7/3",
            "text",
            Some("5"),
            &["Frame", "NotablePlayerProfile"],
        ),
        node(
            "0/7/2/5/0",
            "text",
            Some("Goal tally"),
            &["ReportHeader", "GoalAnalysisConceding"],
        ),
        node(
            "0/7/9/0",
            "text",
            Some("Modal news"),
            &["NewsRow", "GenericModalDialog"],
        ),
        node(
            "0/7/9/1",
            "text",
            Some("Menu news"),
            &["NewsRow", "FloatingElement"],
        ),
        node(
            "0/8/0",
            "text",
            Some("Foreign report"),
            &["TeamNameContent", "TeamOverviewBlock", "MatchInfoFrame"],
        ),
        node(
            "0/7/8/0",
            "text",
            Some("Entire detached sibling report summary"),
            &["MatchSummaryFrame", "FormationAnalysis-Content"],
        ),
        node(
            "0/7/8/1",
            "text",
            Some("Outgoing set pieces"),
            &["NewsRow", "SetPieceAnalysis-Content"],
        ),
    ];
    nodes
        .iter_mut()
        .filter(|n| n["path"] == "0/7/2/5/0")
        .for_each(|n| n["shown"] = json!(false));
    nodes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Stable,
    MissingClub,
    MovedClub,
    MovedRoot,
    ChangedClub,
    ChangedOptionalField,
    ChangedOwnerLineage,
    ChangedSelection,
    DuplicateMatch,
    ConflictingBody,
    DetachedMatch,
    ConflictingClubOwner,
    MissingBody,
    Incomplete,
    Timeout,
    UnconfirmedMarker,
    ConflictingMarker,
    NotAButton,
    DisabledActive,
}

fn filter_by_path<'a>(nodes: &'a mut [Value], path: &str) -> &'a mut Value {
    nodes.iter_mut().find(|n| n["path"] == path).unwrap()
}

fn replay(portuguese: bool, scenario: Change) -> Result<Value, crate::reply::ToolError> {
    let mut nodes = fixture(portuguese);
    match scenario {
        Change::MissingClub => {
            nodes.retain(|n| n["path"] != format!("{TEAM}/0") && n["path"] != format!("{TEAM}/1"))
        }
        Change::DuplicateMatch => nodes.push(node(
            "0/7/2/6/0",
            "MatchInfoFrame",
            None,
            &["UpcommingMatch", "UpcomingMatch", "Overview-Content"],
        )),
        Change::ConflictingBody => nodes.push(node("0/7/6", "Overview-Content", None, &[])),
        Change::DetachedMatch => {
            filter_by_path(&mut nodes, MATCH)["path"] = json!("0/7/6/0");
        }
        Change::ConflictingClubOwner => nodes.push(node(
            &format!("{MATCH}/2/0"),
            "TeamNameContent",
            None,
            &["TeamOverviewBlock", "MatchInfoFrame"],
        )),
        Change::MissingBody => nodes.retain(|n| n["path"] != BODY),
        Change::UnconfirmedMarker => nodes[1]["classes"] = json!([]),
        Change::NotAButton => nodes[1]["type"] = json!("VisualElement"),
        Change::DisabledActive => nodes[1]["enabled"] = json!(false),
        Change::ConflictingMarker => {
            let mut active = node(
                "0/7/1/1",
                "navigation-tab-default-default",
                None,
                &["FormationAnalysis", "TabButtons", "TeamReport"],
            );
            active["classes"] = json!(["navigation-tab-default-default--active-true"]);
            nodes.push(active);
        }
        _ => {}
    }
    let mut reads = 0;
    let presses = Arc::new(AtomicU8::new(0));
    let observed = presses.clone();
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                if presses.load(Ordering::SeqCst) != 0
                    || (q["under"] == BODY && q["type"] == "SIText" && scenario == Change::Timeout)
                {
                    return json!({"id":id_of(line),"ok":false,"error":"the game did not run the request in time"}).to_string();
                }
                if reads > 0 {
                    match scenario {
                        Change::MovedRoot => nodes[0]["path"] = json!("0/8"),
                        Change::ChangedSelection => nodes[1]["classes"] = json!([]),
                        Change::ChangedOwnerLineage => {
                            filter_by_path(&mut nodes, BODY)["ancestors"] =
                                json!(["new content-container", "GridSafeArea", "Card-frame"]);
                        }
                        _ => {}
                    }
                }
                if q["under"] == BODY && q["type"] == "SIText" {
                    reads += 1;
                    if scenario == Change::Incomplete {
                        return json!({"id":id_of(line),"ok":true,"result":{"matches":[],"complete":false}}).to_string();
                    }
                }
                if reads > 1 {
                    match scenario {
                        Change::ChangedClub => {
                            filter_by_path(&mut nodes, &format!("{TEAM}/0"))["text"] =
                                json!("Changed Club")
                        }
                        Change::ChangedOptionalField => {
                            nodes[10]["text"] = json!("Changed summary")
                        }
                        _ => {}
                    }
                }
                if reads == 1 && scenario == Change::MovedClub && q["name"] == "TeamNameContent" {
                    filter_by_path(&mut nodes, TEAM)["path"] = json!(format!("{MATCH}/2/0"));
                    filter_by_path(&mut nodes, &format!("{TEAM}/0"))["path"] =
                        json!(format!("{MATCH}/2/0/0"));
                    filter_by_path(&mut nodes, &format!("{TEAM}/1"))["path"] =
                        json!(format!("{MATCH}/2/0/1"));
                }
                fake::find(&nodes, &q)
            }
            "ui_press" => {
                assert_eq!(q["path"], FORMATION);
                presses.fetch_add(1, Ordering::SeqCst);
                json!({})
            }
            op => panic!("unexpected bridge op {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute("game_opponent_report_read", &json!({}));
    assert_eq!(
        observed.load(Ordering::SeqCst),
        u8::from(scenario == Change::UnconfirmedMarker),
        "{scenario:?}: {result:?}"
    );
    result
}

#[test]
fn returns_stable_next_opponent_overview_without_optional_navigation_in_both_languages() {
    for (pt, tab, opponent, summary) in [
        (false, "Overview", "Santa Clara", "A close match."),
        (true, "Visão geral", "San Jose", "Um jogo disputado."),
    ] {
        let result = replay(pt, Change::Stable).unwrap();
        assert_eq!(result["scope"], "visible_opponent_overview");
        assert_eq!(result["analysis_tab"], tab);
        assert!(result["analysis_status"].is_null());
        assert_eq!(result["sections"], json!({}));
        assert_eq!(result["not_rendered"].as_array().unwrap().len(), 8);
        assert_eq!(result["overview"]["next_match"]["opponent"], opponent);
        assert_eq!(result["overview"]["manager"]["name"], "Manager Name");
        assert_eq!(result["overview"]["summary"], summary);
        assert_eq!(result["overview"]["news"], json!(["Report news"]));
        assert_eq!(
            result["overview"]["notable_players"],
            json!([
                {"player":"Notable Player","position":"DC","stat":"Goals","value":"5"}
            ])
        );
        assert_eq!(
            result["overview"]["radars"][0]["stats"]["Short Passes"],
            "88%"
        );
        assert!(!result.to_string().contains("Foreign report"));
    }
}

#[test]
fn positively_selected_unbound_ambiguous_or_drifting_overview_cannot_press_or_report() {
    for scenario in [
        Change::MissingBody,
        Change::MissingClub,
        Change::MovedClub,
        Change::MovedRoot,
        Change::ChangedClub,
        Change::ChangedOptionalField,
        Change::ChangedOwnerLineage,
        Change::ChangedSelection,
        Change::DuplicateMatch,
        Change::ConflictingBody,
        Change::DetachedMatch,
        Change::ConflictingClubOwner,
        Change::ConflictingMarker,
        Change::NotAButton,
        Change::DisabledActive,
        Change::Incomplete,
    ] {
        let result = replay(false, scenario).unwrap_err();
        assert_eq!(
            result.code,
            Code::PreconditionFailed,
            "{scenario:?}: {result:?}"
        );
        if scenario == Change::MissingBody {
            assert!(
                result
                    .message
                    .contains("bound content owner in the selected Overview")
            );
        }
    }
}

#[test]
fn genuine_backend_timeout_is_not_relabelled_or_retried() {
    for scenario in [Change::Timeout, Change::UnconfirmedMarker] {
        let error = replay(false, scenario).unwrap_err();
        assert_eq!(error.code, Code::BackendError, "{scenario:?}");
        assert_eq!(error.message, "the game did not run the request in time");
        assert!(!error.retryable);
        assert_eq!(error.details.unwrap()["op"], "ui_find");
    }
}
