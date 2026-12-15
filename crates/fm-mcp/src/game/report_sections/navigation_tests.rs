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

fn read_card(tool: &str, nodes: Vec<Value>) -> crate::reply::ToolResult {
    without_dispatch(tool, nodes, json!({}))
}

fn without_dispatch(tool: &str, nodes: Vec<Value>, args: Value) -> crate::reply::ToolResult {
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => fake::find(&nodes, &q),
            op => panic!("a visible card must not dispatch {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute(tool, &args);
    assert!(server.requests().iter().all(|q| q["op"] != "ui_press"));
    result
}

#[test]
fn nested_menu_text_is_not_opponent_or_finance_data() {
    for (club, style, season) in [
        ("Sporting", "Ofensivo", "16,33 M €"),
        ("Arsenal", "Attacking", "£16.33M"),
    ] {
        let o = read_card(
            "game_opponent_report_read",
            vec![
                item("0", "TeamReportSite", None, &[]),
                item("0/2", "text", Some(club), &["TeamNameContent"]),
                item("0/7", "TacticalStyle", Some(style), &["FloatingElement"]),
            ],
        )
        .unwrap();
        assert_eq!(o["scope"], "visible_opponent_overview");
        assert_eq!(o["overview"]["next_match"]["opponent"], club);
        let f = read_card(
            "game_finances_projection_read",
            vec![
                item("0", "ClubFinancesCard", None, &[]),
                item("0/1", "ProjectionsValue", Some(season), &["Projection"]),
                item("0/7", "NetDebtValue", Some("999"), &["FloatingElement"]),
            ],
        )
        .unwrap();
        assert_eq!(f["season_projection"], season);
        assert!(f["net_debt"].is_null());
    }
}

#[test]
fn a_year_in_a_heading_is_not_debt_and_currency_or_dates_are_not_forecast_seasons() {
    for (season, heading, money) in [
        ("Época 2027/28", "Dívida líquida (2027)", "2,4 M €"),
        ("Season 2027/2028", "Net debt (2027)", "£2.4M"),
    ] {
        let mut nodes = vec![
            item("0", "ClubFinancesCard", None, &[]),
            item("0/5", "text", Some(heading), &["NetDebt"]),
        ];
        for (i, label) in [season, "€2028", "07/06/2029", "2030/38", "2031/xx"]
            .iter()
            .enumerate()
        {
            let path = format!("0/1/{i}");
            let anc = &["ProjectionRow", "FinanceProjectionsTable"];
            nodes.push(item(&path, "ProjectionRow", None, &[]));
            nodes.push(item(&format!("{path}/0"), "Year", Some(label), anc));
            nodes.push(item(
                &format!("{path}/1"),
                "ProjectedBalance",
                Some(money),
                anc,
            ));
        }
        let f = read_card("game_finances_projection_read", nodes).unwrap();
        assert_eq!(f["annual"].as_array().unwrap().len(), 1);
        assert_eq!(f["annual"][0]["year"], season);
        assert_eq!(f["annual"][0]["balance"], money);
        assert_eq!(f["complete_five_years"], false);
        assert!(f["net_debt"].is_null());
    }
}

#[test]
fn affiliate_buttons_under_inactive_sections_cannot_prove_active_links() {
    for club in ["Clube Parceiro", "Partner FC"] {
        for section in [
            "PendingAffiliates",
            "AffiliateCandidates",
            "CancelledAffiliates",
        ] {
            let mut rows = vec![
                item("0", "ClubAffiliatesCard", None, &[]),
                item("0/1", section, None, &[]),
                item("0/1/1", "button-affiliated-club", None, &[section]),
                item("0/1/1/1", "primary-text", Some("Other"), &[section]),
            ];
            assert!(read_card("game_affiliates_manage", rows.clone()).is_err());
            let mut nested = rows.clone();
            nested.push(item("0/1/5", "AffiliatesList", None, &[section]));
            nested.push(item("0/1/5/1", "ClubName", Some("Other"), &[section]));
            assert!(read_card("game_affiliates_manage", nested).is_err());
            rows.push(item("0/10", "button-affiliated-club", None, &[]));
            rows.push(item("0/10/1", "primary-text", Some(club), &[]));
            let err = without_dispatch(
                "game_affiliates_manage",
                rows.clone(),
                json!({"action":"cancel","club":club,"confirm_cancel":true,"apply":true}),
            )
            .unwrap_err();
            assert!(err.message.contains("mixed affiliate sections"));
            let got = read_card("game_affiliates_manage", rows).unwrap();
            assert_eq!(got["affiliates"], json!([club]));
        }
    }
}

#[test]
fn amounts_accept_grouped_money_not_quarters_or_dates() {
    for s in [
        "€16.33M",
        "−3,68M€",
        "£0",
        "0",
        "1.234.567,89 €",
        "(USD 12,300.55)",
        "10 000 kr",
        "1\u{a0}234,50 EUR",
        "CHF 45'000",
        "R$ 200",
    ] {
        assert!(super::looks_like_amount(s), "missing amount: {s}");
    }
    for s in [
        "FY 2027",
        "Q1",
        "01.10.2027",
        "ABC 42",
        "1.2.3",
        "12,34,567",
        "1.234.56",
        "£4,,50",
        "200%",
        "2027/28",
    ] {
        assert!(!super::looks_like_amount(s), "not an amount: {s}");
    }
}

fn active_report_control(path: &str, owner: &str, active: bool) -> Value {
    let mut button = item(
        path,
        "navigation-tab-default-default",
        None,
        &[owner, "TabButtons", "TeamReport"],
    );
    if active {
        button["classes"] = if owner == "TeamAnalysis" {
            json!(["navigation-tab-default-default--active-true"])
        } else {
            json!(["buttongroup__button--active"])
        };
    }
    button
}

fn radar_fixture(title: &str, metric: &str, team_active: bool) -> Vec<Value> {
    let mut nodes = vec![
        item("0", "TeamReportSite", None, &[]),
        active_report_control("0/1/0", "TeamAnalysis", team_active),
        item(
            "0/1/0/0",
            "navigation-tab-title-text",
            Some(title),
            &[
                "navigation-tab-default-default",
                "TeamAnalysis",
                "TabButtons",
                "TeamReport",
            ],
        ),
        active_report_control("0/1/1", "Overview", !team_active),
        item("0/2", "text", Some("San Jose"), &["TeamNameContent"]),
    ];
    let card = [
        "states-templates-tile-content",
        "TileTemplateBindingExpect",
        "TileBindingExpect",
    ];
    let owners = ["Frame", "tile-states-spider-graph-large", "radar-content"];
    let leaves = [
        "BindingRoot",
        "Frame",
        "tile-states-spider-graph-large",
        "radar-content",
    ];
    for (r, bias) in [("0/4", 1), ("0/5", 90)] {
        nodes.push(item(r, "radar-content", None, &card));
        for n in 0..16 {
            nodes.push(item(&format!("{r}/{n}"), "BindingRoot", None, &owners));
        }
        // Deliberately do not put cells next to each other in traversal order.
        for n in (0..8).rev() {
            nodes.push(item(
                &format!("{r}/{n}/0"),
                "Value",
                Some(&format!("{}%", bias + n)),
                &leaves,
            ));
        }
        for n in 0..8 {
            nodes.push(item(
                &format!("{r}/{n}/1"),
                "Label",
                Some(&format!("{metric} {n}")),
                &leaves,
            ));
        }
        nodes.push(item(
            &format!("{r}/20"),
            "Label",
            Some("Unbound verdict"),
            &[
                "HasPerformanceValue",
                "tile-states-spider-graph-large",
                "radar-content",
            ],
        ));
    }
    nodes.push(item(
        "0/6",
        "TacticalStyle",
        Some("UNRELATED"),
        &["ReportHeader"],
    ));
    nodes.push(item(
        "0/7",
        "radar-content",
        None,
        &[
            "states-templates-tile-content",
            "TileTemplateBindingExpect",
            "TileBindingExpect",
            "GenericModalDialog",
        ],
    ));
    nodes
}

#[test]
fn active_team_analysis_reads_only_exact_radar_pairs_in_both_languages() {
    for (title, metric) in [
        ("Análise de Equipa", "Desarmes"),
        ("Team Analysis", "Tackles"),
    ] {
        let reply = read_card(
            "game_opponent_report_read",
            radar_fixture(title, metric, true),
        )
        .unwrap();
        assert_eq!(reply["analysis_tab"], title);
        assert_eq!(reply["scope"], "visible_team_analysis_radars");
        assert_eq!(reply["sections"], json!({}));
        assert_eq!(reply["not_rendered"].as_array().unwrap().len(), 8);
        let radars = reply["analysis_radars"].as_array().unwrap();
        assert_eq!(radars.len(), 2);
        for (i, start) in [1, 90].into_iter().enumerate() {
            let measures = radars[i]["metrics"].as_array().unwrap();
            assert_eq!(measures.len(), 8);
            for (n, actual) in measures.iter().enumerate() {
                assert_eq!(
                    actual,
                    &json!({"label":format!("{metric} {n}"),"value":format!("{}%", start+n)}),
                );
            }
        }
        assert!(!reply.to_string().contains("Unbound verdict"));
        assert!(!reply.to_string().contains("UNRELATED"));
    }
}

#[test]
fn overview_radars_are_not_team_analysis_and_conflicting_selection_fails_closed() {
    let mut nodes = radar_fixture("Team Analysis", "Goals", false);
    nodes.retain(|n| n["path"] != "0/6");
    nodes.retain(|n| {
        !n["path"]
            .as_str()
            .is_some_and(|p| p == "0/5" || p.starts_with("0/5/"))
    });
    let reply = read_card("game_opponent_report_read", nodes.clone()).unwrap();
    assert_eq!(reply["scope"], "visible_opponent_overview");
    assert!(reply["analysis_radars"].is_null());
    nodes.retain(|n| n["path"] != "0/1/0");
    nodes.push(active_report_control("0/1/0", "TeamAnalysis", true));
    let err = read_card("game_opponent_report_read", nodes).unwrap_err();
    assert!(err.message.contains("selected team report tab"));
}

#[test]
fn half_bound_or_cross_radar_metrics_do_not_get_repaired_by_position() {
    let mut nodes = radar_fixture("Análise de Equipa", "Golos", true);
    let val = nodes.iter_mut().find(|n| n["path"] == "0/4/0/0").unwrap();
    val["path"] = json!("0/5/1/9");
    let err = read_card("game_opponent_report_read", nodes).unwrap_err();
    assert!(err.message.contains("value in radar metric binding"));

    let mut nodes = radar_fixture("Team Analysis", "Goals", true);
    let repeat = nodes
        .iter()
        .find(|n| n["path"] == "0/4/0" && n["name"] == "BindingRoot")
        .unwrap()
        .clone();
    nodes.push(repeat);
    let err = read_card("game_opponent_report_read", nodes).unwrap_err();
    assert!(err.message.contains("binding paths are ambiguous"));
}

#[test]
fn team_analysis_layout_and_snapshot_must_stay_confirmed() {
    let mut nodes = radar_fixture("Team Analysis", "Goals", true);
    nodes.retain(|n| {
        !n["path"]
            .as_str()
            .is_some_and(|p| p == "0/5" || p.starts_with("0/5/"))
    });
    let err = read_card("game_opponent_report_read", nodes).unwrap_err();
    assert!(err.message.contains("team analysis radar layout"));

    for change_tab in [false, true] {
        let mut nodes = radar_fixture("Análise de Equipa", "Golos", true);
        let mut reads = 0;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let reply = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    if q["type"] == "SIText" && q["under"] == "0/4" {
                        reads += 1;
                        if reads == 2 && !change_tab {
                            let cell = nodes.iter_mut().find(|n| n["path"] == "0/4/0/0").unwrap();
                            cell["text"] = json!("82%");
                        }
                    }
                    if change_tab && reads > 0 && q["name"] == "navigation-tab-default-default" {
                        nodes.retain(|n| n["name"] != "navigation-tab-default-default");
                        nodes.push(active_report_control("0/1/0", "TeamAnalysis", false));
                        nodes.push(active_report_control("0/1/1", "Overview", true));
                    }
                    fake::find(&nodes, &q)
                }
                op => panic!("a selected team analysis tab must not dispatch {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
        });
        let _env = BridgeEnv::set(s.addr());
        let err = engine::execute("game_opponent_report_read", &json!({})).unwrap_err();
        assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
        if change_tab {
            assert!(err.message.contains("selected tab changed"));
        } else {
            assert!(err.message.contains("radar content changed"));
        }
    }
}
