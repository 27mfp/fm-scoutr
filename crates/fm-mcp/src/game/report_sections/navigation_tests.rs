//! Exercise the public handlers against transitions, not only the parser helpers.
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake,
    },
};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU8, Ordering};

fn item(path: &str, name: &str, text: Option<&str>, anc: &[&str]) -> Value {
    fake::element(
        path,
        Some(name),
        if text.is_some() {
            "SIText"
        } else {
            "VisualElement"
        },
        text,
        anc,
    )
}

#[test]
fn selects_scoped_tab_once_and_waits_for_content_in_both_languages() {
    for (tool, card, label, outcome) in [
        (
            "game_finances_projection_read",
            "ClubFinancesCard",
            "Projeções",
            "125 €",
        ),
        (
            "game_finances_projection_read",
            "ClubFinancesCard",
            "Projections",
            "£125",
        ),
        (
            "game_opponent_report_read",
            "TeamReportSite",
            "Análise da Formação",
            "4-2-3-1",
        ),
        (
            "game_opponent_report_read",
            "TeamReportSite",
            "Formation Analysis",
            "4-3-3",
        ),
    ] {
        let moved = AtomicU8::new(0);
        let server = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let step = moved.load(Ordering::SeqCst);
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let mut nodes = vec![
                        item("0", card, None, &[]),
                        item(
                            "0/2/0",
                            "navigation-tab-title-text",
                            Some(label),
                            &["TestTabGridCompositionSet", "TabButtons"],
                        ),
                        item("0/3", "Heading", Some(label), &[]),
                        item(
                            "1/1",
                            "navigation-tab-title-text",
                            Some(label),
                            &["TabButtons"],
                        ),
                    ];
                    if step != 0 {
                        if tool == "game_finances_projection_read" {
                            nodes.push(item("0/4", "FinanceProjectionsCard", None, &[card]));
                            nodes.push(item("0/4/0", "NetDebtValue", Some(outcome), &[]));
                        } else {
                            nodes.push(item(
                                "0/4",
                                "TestTabGridCompositionSet",
                                None,
                                &["TabsContent"],
                            ));
                            nodes.push(item("0/4/0", "Value", Some(outcome), &["TabsContent"]));
                            nodes.push(item("0/9", "Value", Some("unrelated"), &[]));
                        }
                    }
                    fake::find(&nodes, &q)
                }
                "ui_press" => {
                    assert_eq!(q["path"], "0/2/0");
                    assert_eq!(q["expect"], label);
                    assert_eq!(step, 0);
                    moved.store(1, Ordering::SeqCst);
                    json!({})
                }
                op => panic!("unexpected {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = engine::execute(tool, &json!({})).unwrap();
        if tool == "game_finances_projection_read" {
            assert_eq!(reply["net_debt"], outcome);
            assert_eq!(reply["annual"], json!([]));
            assert_eq!(reply["complete_five_years"], false);
        } else {
            assert_eq!(reply["analysis_tab"], label);
            assert_eq!(reply["analysis_texts"], json!([outcome]));
            assert_eq!(reply["sections"], json!({}));
        }
    }
}

#[test]
fn partial_default_views_are_not_invented_annual_rows_or_opponent_predictions() {
    for (season, opponent) in [("-3,68M€", "Den Haag"), ("£2.4M", "Gillingham")] {
        let nodes = vec![
            item("0", "ClubFinancesCard", None, &[]),
            item("0/0", "ProjectionsValue", Some(season), &["Projection"]),
            item("1", "TeamReportSite", None, &[]),
            item("1/0", "text", Some(opponent), &["TeamNameContent"]),
        ];
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let v = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => fake::find(&nodes, &q),
                op => panic!("unexpected {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":v}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let f = engine::execute("game_finances_projection_read", &json!({})).unwrap();
        assert_eq!(f["season_projection"], season);
        assert_eq!(f["annual"], json!([]));
        assert_eq!(f["complete_five_years"], false);
        assert!(f["net_debt"].is_null());
        let o = engine::execute("game_opponent_report_read", &json!({})).unwrap();
        assert_eq!(o["overview"]["next_match"]["opponent"], opponent);
        assert_eq!(o["sections"], json!({}));
    }
}

#[test]
fn affiliate_listing_opens_bound_club_panel_and_reads_scoped_row() {
    for club in ["Clube Parceiro", "Partner FC"] {
        let step = AtomicU8::new(0);
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let v = match q["op"].as_str().unwrap() {
                "game_state" => {
                    json!({"is_live_match":false,"open_panels":match step.load(Ordering::SeqCst){0=>vec!["PortalScreen"],1=>vec!["ClubScreen"],_=>vec!["ClubScreen","ClubAffiliatesCard"]}})
                }
                "ui_find" => {
                    let nodes = if step.load(Ordering::SeqCst) == 2 {
                        vec![
                            item("0", "ClubAffiliatesCard", None, &[]),
                            item("0/0", "button-affiliated-club", None, &[]),
                            item("0/0/0", "primary-text", Some(club), &[]),
                        ]
                    } else {
                        vec![]
                    };
                    fake::find(&nodes, &q)
                }
                "open_tab" => {
                    assert_eq!(q["panel"], "ClubScreen");
                    step.store(1, Ordering::SeqCst);
                    json!({"dispatched":true})
                }
                "open_bound_secondary_tab" => {
                    assert_eq!(q["panel"], "ClubAffiliatesCard");
                    assert_eq!(step.load(Ordering::SeqCst), 1);
                    step.store(2, Ordering::SeqCst);
                    json!({"dispatched":true})
                }
                op => panic!("unexpected {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":v}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let a = engine::execute("game_affiliates_manage", &json!({})).unwrap();
        assert_eq!(a["affiliates"], json!([club]));
    }
}

#[test]
fn ambiguous_projections_tabs_are_not_pressed_and_blank_content_is_not_zero() {
    for count in [0, 2] {
        let mut nodes = vec![item("0", "ClubFinancesCard", None, &[])];
        for i in 0..count {
            nodes.push(item(
                &format!("0/t/{i}"),
                "navigation-tab-title-text",
                Some("Projections"),
                &["TabButtons"],
            ));
        }
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let v = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => fake::find(&nodes, &q),
                op => panic!("unexpected {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":v}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        assert!(engine::execute("game_finances_projection_read", &json!({})).is_err());
    }
}

#[test]
fn overview_uses_the_same_visible_tiles_as_finances_read_even_if_projection_binds_late() {
    for (anchor, amount) in [("OveralValue", "-3,68M€"), ("IncomeValue", "£2.4M")] {
        let mut reads = 0;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let v = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let mut nodes = vec![
                        item("0", "ClubFinancesCard", None, &[]),
                        item("0/1", anchor, Some("100"), &[]),
                        item("0/2", "ProjectionsValue", Some("1999"), &["TabButtons"]),
                        item(
                            "0/3",
                            "ProjectionsValue",
                            Some("2000"),
                            &["FinanceProjectionsTable"],
                        ),
                        item("1/1", "ProjectionsValue", Some("2025"), &[]),
                    ];
                    if q["type"] == "SIText" && q["under"] == "0" {
                        reads += 1;
                    }
                    if reads >= 2 {
                        nodes.push(item("0/4", "ProjectionsValue", Some(amount), &[]));
                    }
                    fake::find(&nodes, &q)
                }
                op => panic!("read-only snapshot attempted {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":v}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let reply = engine::execute("game_finances_projection_read", &json!({})).unwrap();
        assert_eq!(reply["season_projection"], amount);
        assert_eq!(reply["scope"], "visible_finance_overview");
        assert_eq!(reply["annual"], json!([]));
        assert_eq!(reply["complete_five_years"], false);
        assert!(reply["net_debt"].is_null() && reply["transfer_debt"].is_null());
    }
}

#[test]
fn unknown_or_conflicting_overviews_cannot_supply_a_season_total() {
    for scenario in ["no anchor", "duplicate", "changed panel"] {
        let mut reads = 0;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let v = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    if q["name"] == "ClubFinancesCard" {
                        reads += 1;
                    }
                    let mut nodes = vec![
                        item("0", "ClubFinancesCard", None, &[]),
                        item("0/1", "ProjectionsValue", Some("£42"), &[]),
                    ];
                    if scenario == "duplicate" {
                        nodes.push(item("0/2", "OveralValue", Some("£200"), &[]));
                        nodes.push(item("0/3", "ProjectionsValue", Some("£43"), &[]));
                    }
                    if scenario == "changed panel" && reads > 1 {
                        nodes = vec![
                            item("1", "ClubFinancesCard", None, &[]),
                            item("1/1", "ProjectionsValue", Some("£99"), &["Projection"]),
                        ];
                    }
                    fake::find(&nodes, &q)
                }
                op => panic!("unexpected {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":v}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let err = engine::execute("game_finances_projection_read", &json!({})).unwrap_err();
        assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
    }
}

#[test]
fn opponent_analysis_waits_for_selected_pane_and_never_uses_sibling_content() {
    for (label, opponent, old_style, new_style) in [
        ("Análise da Formação", "Benfica", "Defensivo", "Ofensivo"),
        ("Formation Analysis", "Chelsea", "Defensive", "Attacking"),
    ] {
        let mut selected = false;
        let mut reads = 0;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let reply = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let mut nodes = vec![
                        item("0", "TeamReportSite", None, &[]),
                        item(
                            "0/2",
                            "navigation-tab-title-text",
                            Some(label),
                            &["TestTabGridCompositionSet", "TabButtons"],
                        ),
                        item("0/3", "text", Some(opponent), &["TeamNameContent"]),
                    ];
                    if selected {
                        if q["type"] == "SIText" && q["under"] == "0" {
                            reads += 1;
                        }
                        nodes.push(item("0/9/0", "ExpectedTacticalStyle", Some(old_style), &[]));
                        if reads >= 2 {
                            nodes.push(item(
                                "0/8",
                                "TestTabGridCompositionSet",
                                None,
                                &["TabsContent"],
                            ));
                            nodes.push(item(
                                "0/8/0",
                                "ExpectedTacticalStyle",
                                Some(new_style),
                                &["TestTabGridCompositionSet", "TabsContent"],
                            ));
                        }
                    }
                    fake::find(&nodes, &q)
                }
                "ui_press" => {
                    assert_eq!(q["path"], "0/2");
                    assert!(!selected);
                    selected = true;
                    json!({})
                }
                op => panic!("unexpected {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
        });
        let _env = BridgeEnv::set(s.addr());
        let reply = engine::execute("game_opponent_report_read", &json!({})).unwrap();
        assert_eq!(reply["analysis_tab"], label);
        let style = reply["sections"]["tactical_style"].as_array().unwrap();
        assert_eq!(style.len(), 1);
        assert_eq!(style[0]["cells"][0]["value"], new_style);
        assert_eq!(
            s.requests()
                .iter()
                .filter(|r| r["op"] == "ui_press")
                .count(),
            1
        );
    }
}
