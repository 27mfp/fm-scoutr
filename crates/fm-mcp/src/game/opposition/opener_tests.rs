//! Registry replays: a reported open panel is not proof of a unique rendered card.
use super::{TAB_TITLE, TEAM_REPORT};
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake::{element, find},
    },
    reply::{Code, ToolResult},
};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Case {
    Ready,
    HiddenFirst,
    HiddenOnly,
    Duplicate,
    Nested,
    Disabled,
    Malformed,
    NoEnabled,
    BadAncestors,
    ReusedPath,
    Truncated,
    IncompleteTabs,
    IncompleteBody,
    IncompleteAfterPress,
    DuplicateTab,
    ChangedTab,
    OldRoot,
    NewRoot,
    Blank,
    StaleOverview,
    ChangedOverview,
    NoOwner,
    MissingOverview,
    Mixed,
    Unstable,
    Switched,
    DataHub,
}

fn request(case: Case, args: Value) -> (ToolResult, Vec<Value>) {
    use Case::*;
    let mut pressed = false;
    let mut reads = 0u32;
    let mut captured = false;
    let panel = if case == DataHub {
        "Data Hub"
    } else {
        TEAM_REPORT
    };
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false,"open_panels":[panel]}),
            "ui_find" => {
                let owner = if (case == OldRoot && captured) || (case == NewRoot && pressed) {
                    "Other"
                } else {
                    "Main"
                };
                let root = |path| element(path, Some(panel), "VisualElement", None, &[owner]);
                let mut site = root("0/7");
                site["shown"] = json!(case != HiddenOnly);
                site["enabled"] = json!(case != Disabled);
                let mut nodes = vec![site];
                match case {
                    HiddenFirst => {
                        let mut hidden = root("0/1");
                        hidden["shown"] = json!(false);
                        nodes.insert(0, hidden);
                    }
                    Duplicate => nodes.push(root("0/9")),
                    Nested => nodes.push(root("0/7/2")),
                    Malformed => nodes.push(root("")),
                    NoEnabled => nodes[0]["enabled"] = json!(null),
                    BadAncestors => nodes[0]["ancestors"] = json!([42]),
                    _ => {}
                }
                let overview = if case == ChangedTab && captured {
                    "Changed"
                } else {
                    "Overview"
                };
                let mut tabs = vec![overview, "Goal Analysis", "Team Analysis"];
                if case == DuplicateTab {
                    tabs.push("Overview");
                }
                for (i, text) in tabs.into_iter().enumerate() {
                    if case == MissingOverview && i == 0 {
                        continue;
                    }
                    let tab = ["Overview", "GoalAnalysis", "TeamAnalysis", "Overview"][i];
                    let i = if case == ReusedPath { 0 } else { i };
                    nodes.push(element(
                        &format!("0/7/h0/{i}"),
                        Some(TAB_TITLE),
                        "SIText",
                        Some(text),
                        &[tab, "TabButtons", "TeamReport"],
                    ));
                }
                if q["type"] == "SIText" {
                    reads += 1;
                }
                if matches!(case, Switched | Mixed | Unstable | IncompleteAfterPress) && pressed {
                    let body = if case == Unstable {
                        format!("Frame {reads}")
                    } else {
                        "Goal Times".to_string()
                    };
                    nodes.push(element(
                        "0/7/4",
                        Some("text"),
                        "SIText",
                        Some(&body),
                        &["GoalAnalysis-Content"],
                    ));
                }
                if pressed && case == NoOwner {
                    nodes.push(element(
                        "0/7/5",
                        Some("text"),
                        "SIText",
                        Some("Updated"),
                        &["OtherFrame"],
                    ));
                }
                if !pressed
                    || !matches!(
                        case,
                        Blank | Switched | Unstable | NoOwner | IncompleteAfterPress
                    )
                {
                    let label = if pressed && case == ChangedOverview {
                        "Still on Overview"
                    } else {
                        "Test Club"
                    };
                    nodes.push(element(
                        "0/7/3",
                        Some("text"),
                        "SIText",
                        Some(label),
                        &["TeamNameContent", "Overview-Content"],
                    ));
                }
                captured |= q["type"] == "SIText";
                let mut found = find(&nodes, &q);
                if (case == Truncated && q["name"] == TEAM_REPORT)
                    || (case == IncompleteTabs && q["name"] == TAB_TITLE)
                    || (q["type"] == "SIText"
                        && (case == IncompleteBody || (pressed && case == IncompleteAfterPress)))
                {
                    found["complete"] = json!(false);
                }
                found
            }
            "ui_press" => {
                assert!(!pressed);
                if case != DataHub {
                    assert_eq!(q["expect"], q["exact_text"]);
                    assert_eq!(q["expect_type"], "SIText");
                    assert_eq!(q["under_named"], "TabButtons");
                    assert_eq!(q["submit_event"], false);
                }
                pressed = true;
                json!({})
            }
            op => panic!("unexpected {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let name = if case == DataHub {
        "game_data_hub_read"
    } else {
        "game_opposition_report_read"
    };
    let result = engine::execute(name, &args);
    let requests = server.requests();
    if case == HiddenFirst {
        assert!(
            requests
                .iter()
                .all(|q| q.get("under").is_none() || q["under"] == "0/7")
        );
    }
    let presses = requests
        .into_iter()
        .filter(|q| q["op"] == "ui_press")
        .collect();
    (result, presses)
}

#[test]
fn report_requires_one_visible_bound_root_before_pressing_any_tab() {
    use Case::*;
    for case in [
        HiddenOnly,
        Duplicate,
        Nested,
        Disabled,
        Malformed,
        NoEnabled,
        BadAncestors,
        MissingOverview,
        ReusedPath,
        Truncated,
        IncompleteTabs,
        IncompleteBody,
        DuplicateTab,
        ChangedTab,
        OldRoot,
    ] {
        let (got, sent) = request(case, json!({}));
        assert_eq!(got.unwrap_err().code, Code::PreconditionFailed, "{case:?}");
        assert!(sent.is_empty(), "{case:?}");
    }
    for (case, tab) in [(Ready, "Analysis"), (DuplicateTab, "Overview")] {
        let (got, sent) = request(case, json!({"tab":tab}));
        assert_eq!(got.unwrap_err().code, Code::PreconditionFailed);
        assert!(sent.is_empty());
    }
}

#[test]
fn report_reads_only_the_unique_visible_card_and_checks_the_pressed_label() {
    use Case::*;
    for case in [Ready, HiddenFirst] {
        let (got, sent) = request(case, json!({}));
        let out = got.unwrap();
        assert_eq!(out["next_match"]["opponent"], "Test Club");
        assert_eq!(out["tab"], "Overview");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["path"], "0/7/h0/0");
        assert_eq!(sent[0]["expect"], "Overview");
    }
    let (got, sent) = request(Switched, json!({"tab":"goal"}));
    assert_eq!(got.unwrap()["texts"], json!(["Goal Times"]));
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["expect"], "Goal Analysis");
}

#[test]
fn report_refuses_replaced_blank_or_stale_tab_data_without_retrying_the_press() {
    use Case::*;
    for case in [
        NewRoot,
        IncompleteAfterPress,
        Blank,
        StaleOverview,
        ChangedOverview,
        NoOwner,
        Mixed,
        Unstable,
    ] {
        let (got, sent) = request(case, json!({"tab":"Goal Analysis"}));
        assert_eq!(got.unwrap_err().code, Code::PreconditionFailed, "{case:?}");
        assert_eq!(sent.len(), 1, "{case:?}");
    }
}

#[test]
fn club_data_hub_retains_its_separate_navigation_contract() {
    let (got, sent) = request(Case::DataHub, json!({"tab":"Analysis"}));
    assert_eq!(got.unwrap()["tab"], "Goal Analysis");
    assert_eq!(sent.len(), 1);
    assert!(sent[0].get("expect").is_none());
}

#[test]
fn data_hub_opens_through_fm27_floating_nav_entry_dropdown_in_en_and_pt() {
    use std::sync::{Arc, Mutex};

    for (lang, entries, expected_pressed_idx, req_tab) in [
        (
            "en_default",
            vec![
                "Key Findings",
                "Last Match",
                "Team Analytics",
                "Player Analytics",
                "Formation Analysis",
                "Goal Analysis",
                "Set Piece Analysis",
            ],
            0usize,
            None,
        ),
        (
            "pt_default",
            vec![
                "Conclusões Importantes",
                "Último Jogo",
                "Análises de Equipa",
                "Análises de Jogadores",
                "Análise da Formação",
                "Análise dos Golos",
                "Análise das Bolas Paradas",
            ],
            0usize,
            None,
        ),
        (
            "en_requested_tab",
            vec![
                "Key Findings",
                "Last Match",
                "Team Analytics",
                "Player Analytics",
                "Formation Analysis",
                "Goal Analysis",
                "Set Piece Analysis",
            ],
            5usize,
            Some("Goal Analysis"),
        ),
    ] {
        let state = Arc::new(Mutex::new((false, false, Vec::<String>::new())));
        let st = state.clone();
        let menu_labels: Vec<String> = entries.into_iter().map(String::from).collect();
        let server = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let mut guard = st.lock().unwrap();
            let (menu_open, hub_open, pressed) = &mut *guard;
            let reply = match q["op"].as_str().unwrap() {
                "game_state" => {
                    let mut panels = vec!["TacticalPlannerTool"];
                    if *hub_open {
                        panels.push("Data Hub");
                    }
                    json!({ "is_live_match": false, "open_panels": panels })
                }
                "ui_find" => {
                    let mut nodes = vec![
                        element("0/5", Some("TacticalPlannerTool"), "View", None, &[]),
                        element(
                            "0/5/bar",
                            Some("SecondaryNavigationBarTabs"),
                            "View",
                            None,
                            &["TacticalPlannerTool"],
                        ),
                    ];
                    for (i, label) in [
                        "Overview",
                        "Set Pieces",
                        "Penalties",
                        "Opposition",
                        "Tactics Feedback",
                        "Data Hub",
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        nodes.push(element(
                            &format!("0/5/bar/{i}"),
                            Some("text"),
                            "SIText",
                            Some(label),
                            &["SecondaryNavigationBarTabs"],
                        ));
                    }
                    if *menu_open {
                        let mut fl = element("0/22", Some("FloatingElement"), "View", None, &[]);
                        fl["children"] = json!(1);
                        nodes.push(fl);
                        for (i, label) in menu_labels.iter().enumerate() {
                            nodes.push(element(
                                &format!("0/22/0/{i}"),
                                Some("NavEntry"),
                                "SIButton",
                                Some(label),
                                &["FloatingElement"],
                            ));
                        }
                    }
                    if *hub_open {
                        nodes.push(element("0/9", Some("Data Hub"), "View", None, &[]));
                        for (i, label) in menu_labels.iter().enumerate() {
                            nodes.push(element(
                                &format!("0/9/h0/{i}"),
                                Some(TAB_TITLE),
                                "SIText",
                                Some(label),
                                &["TabButtons", "Data Hub"],
                            ));
                        }
                        nodes.push(element(
                            "0/9/body",
                            Some("text"),
                            "SIText",
                            Some("Club summary text"),
                            &["Data Hub"],
                        ));
                    }
                    find(&nodes, &q)
                }
                "ui_press" => {
                    let p = q["path"].as_str().unwrap().to_string();
                    if p == "0/5/bar/5" {
                        *menu_open = true;
                    } else if p.starts_with("0/22/0/") {
                        *menu_open = false;
                        *hub_open = true;
                    }
                    pressed.push(p);
                    json!({ "via": "SIButton.Submit" })
                }
                "translations" => json!({ "strings": {} }),
                other => panic!("unexpected op {other}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": reply }).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let args = match req_tab {
            Some(t) => json!({ "tab": t }),
            None => json!({}),
        };
        let out = engine::execute("game_data_hub_read", &args)
            .unwrap_or_else(|e| panic!("{lang}: {e:?}"));
        let pressed = state.lock().unwrap().2.clone();
        assert_eq!(
            pressed[0], "0/5/bar/5",
            "{lang}: should press Data Hub secondary tab first"
        );
        assert_eq!(
            pressed[1],
            format!("0/22/0/{expected_pressed_idx}"),
            "{lang}: should press expected FloatingElement NavEntry"
        );
        if let Some(t) = req_tab {
            assert_eq!(out["tab"], t, "{lang}");
        } else {
            assert!(out.get("summary").is_some(), "{lang}: overview parsed");
        }
    }
}
