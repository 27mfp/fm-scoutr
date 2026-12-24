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
                "club_values" => json!({"club": null, "values": [], "note": "not delivered"}),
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
fn native_club_reference_projection_fills_annual_rows_and_debt_when_overview_has_only_season() {
    let nodes = vec![
        item("0", "ClubFinancesCard", None, &[]),
        item("0/0", "ProjectionsValue", Some("€24M"), &["Projection"]),
    ];
    let s = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let v = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => fake::find(&nodes, &q),
            "club_values" => json!({"club": "c", "values": [
                {"name":"NetDebt","value":"0"},
                {"name":"TransferDebt","value":"1500000"},
                {"name":"ProjectionBalance.ProjectionEndOfSeasonOne.PropertyValue","value":"22051033"},
                {"name":"ProjectionBalance.ProjectionEndOfSeasonTwo.PropertyValue","value":"35133560"},
                {"name":"ProjectionBalance.ProjectionEndOfSeasonThree.PropertyValue","value":"44350039"},
                {"name":"ProjectionTurnover.ProjectionEndOfSeasonOne.PropertyValue","value":"32235169"},
                {"name":"ProjectionTurnover.ProjectionEndOfSeasonTwo.PropertyValue","value":"35458685"},
                {"name":"ProjectionTurnover.ProjectionEndOfSeasonThree.PropertyValue","value":"33846928"},
                {"name":"ProjectionExpenditure.ProjectionEndOfSeasonOne.PropertyValue","value":"11616248"},
                {"name":"ProjectionExpenditure.ProjectionEndOfSeasonTwo.PropertyValue","value":"22376158"},
                {"name":"ProjectionExpenditure.ProjectionEndOfSeasonThree.PropertyValue","value":"24630449"},
                {"name":"ProjectionTotalWageCosts.ProjectionEndOfSeasonOne.PropertyValue","value":"7173300"},
                {"name":"ProjectionTotalWageCosts.ProjectionEndOfSeasonTwo.PropertyValue","value":"7500000"},
                {"name":"ProjectionTotalWageCosts.ProjectionEndOfSeasonThree.PropertyValue","value":"8000000"},
                {"name":"ProjectionTransferBudget.ProjectionEndOfSeasonOne.PropertyValue","value":"19196572"},
                {"name":"ProjectionTransferBudget.ProjectionEndOfSeasonTwo.PropertyValue","value":"20000000"},
                {"name":"ProjectionTransferBudget.ProjectionEndOfSeasonThree.PropertyValue","value":"21000000"},
                {"name":"ProjectionBalance.ProjectionEndOfSeasonOne.ThisSeason","value":"2026"},
                {"name":"ProjectionBalance.ProjectionEndOfSeasonTwo.ThisSeason","value":"2027"},
                {"name":"ProjectionBalance.ProjectionEndOfSeasonThree.ThisSeason","value":"2028"}
            ], "note": null}),
            op => panic!("unexpected {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":v}).to_string()
    });
    let _e = BridgeEnv::set(s.addr());
    let f = engine::execute("game_finances_projection_read", &json!({})).unwrap();
    assert_eq!(f["season_projection"], "€24M");
    assert_eq!(f["scope"], "native_club_reference_projection");
    assert_eq!(f["projection_status"], "native_three_season_projection");
    assert_eq!(f["complete_five_years"], false);
    assert_eq!(f["amount_format"], "game_raw");
    assert_eq!(f["net_debt"], "0");
    assert_eq!(f["transfer_debt"], "1500000");
    assert_eq!(f["annual"].as_array().unwrap().len(), 3);
    assert_eq!(f["annual"][0]["year"], "2026");
    assert_eq!(f["annual"][0]["balance"], "22051033");
    assert_eq!(f["annual"][0]["income"], "32235169");
    assert_eq!(f["annual"][0]["expenditure"], "11616248");
    assert_eq!(f["annual"][0]["wage_costs"], "7173300");
    assert_eq!(f["annual"][0]["transfer_budget"], "19196572");
    assert_eq!(f["annual"][2]["year"], "2028");
    assert_eq!(f["annual"][2]["balance"], "44350039");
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
                "club_values" => json!({"club": null, "values": [], "note": "not delivered"}),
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
    nodes.iter_mut().find(|n| n["path"] == "0/1/1").unwrap()["type"] = json!("SIButton");
    nodes.push(item(
        "0/1/1/0",
        "navigation-tab-title-text",
        Some("Overview"),
        &[
            "navigation-tab-default-default",
            "Overview",
            "TabButtons",
            "TeamReport",
        ],
    ));
    nodes.retain(|n| n["path"] != "0/6" && n["path"] != "0/2");
    nodes.extend([
        item("0/2", "Overview-Content", None, &[]),
        item(
            "0/2/0",
            "MatchInfoFrame",
            None,
            &["UpcommingMatch", "UpcomingMatch", "Overview-Content"],
        ),
        item(
            "0/2/0/0",
            "TeamNameContent",
            None,
            &["TeamOverviewBlock", "MatchInfoFrame"],
        ),
        item(
            "0/2/0/0/0",
            "text",
            Some("San Jose"),
            &["TeamNameContent", "TeamOverviewBlock", "MatchInfoFrame"],
        ),
    ]);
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

fn role_item(path: &str, role: &str, kind: &str, classes: &[&str], anc: &[&str]) -> Value {
    let mut node = fake::element(path, Some(role), kind, None, anc);
    node["classes"] = json!(classes);
    node
}

fn captured_formation_tables() -> Vec<Value> {
    let mut nav = active_report_control("0/1/0", "FormationAnalysis", true);
    nav["classes"] = json!(["navigation-tab-default-default--active-true"]);
    let mut nodes = vec![
        item("0", "TeamReportSite", None, &[]),
        nav,
        item(
            "0/1/0/0",
            "navigation-tab-title-text",
            Some("Análise da Formação"),
            &[
                "navigation-tab-default-default",
                "FormationAnalysis",
                "TabButtons",
                "TeamReport",
            ],
        ),
        active_report_control("0/1/1", "Overview", false),
        item(
            "0/1/2",
            "ExpectedFormation",
            Some("Formação esperada"),
            &["TabButtons", "TeamReportFormationAnalysis"],
        ),
        item(
            "0/2",
            "TeamReportExpectedFormation",
            None,
            &[
                "ExpectedFormation",
                "TabsContent",
                "TeamReportFormationAnalysis",
            ],
        ),
        item("0/3", "text", Some("San Jose"), &["TeamNameContent"]),
    ];
    nodes.push(item(
        "0/2/1",
        "OOP-BindingRemapper",
        None,
        &["isformationsused"],
    ));
    nodes.push(item(
        "0/2/1/0",
        "LocalFormationChosen",
        None,
        &["OOP-BindingRemapper", "isformationsused"],
    ));
    nodes.push(role_item(
        "0/2/0/1/0/0",
        "",
        "Cell",
        &["streamed-table__cell"],
        &[],
    ));
    for (p, oop) in [("0/2/0", false), ("0/2/1/0/0", true)] {
        let table_anc = if oop {
            &[
                "LocalFormationChosen",
                "OOP-BindingRemapper",
                "isformationsused",
            ][..]
        } else {
            &["isformationsused"][..]
        };
        nodes.push(role_item(
            p,
            "",
            "StreamedTable",
            &["streamed-table", "navigatable-no-cursor"],
            table_anc,
        ));
        nodes.push(role_item(
            &format!("{p}/0"),
            "column-headers",
            "ResizablePanes",
            &["row-direction-inverted"],
            &["ScrollView_Headers"],
        ));
        let chances = if oop {
            "Oportunidades contra"
        } else {
            "Oportunidades para"
        };
        for (i, header) in [chances, "Início", "Frequência", "Formação"]
            .into_iter()
            .enumerate()
        {
            let pane = format!("{p}/0/{i}");
            nodes.push(role_item(&pane, "", "Pane", &[], &["column-headers"]));
            nodes.push(role_item(
                &format!("{pane}/0"),
                "",
                "TemplateContainer",
                &["streamed-table__header", "streamed-table__column"],
                &["column-headers"],
            ));
            nodes.push(item(
                &format!("{pane}/0/0"),
                "text",
                Some(header),
                &["TIFO-TableHeaderTemplate", "column-headers"],
            ));
        }
        let sign = if oop {
            "tifo-text-communication-feedback-negative"
        } else {
            "tifo-text-communication-feedback-positive"
        };
        let bias = if oop { 61 } else { 41 };
        for n in 0..4 {
            let row = format!("{p}/1/{n}");
            nodes.push(role_item(
                &row,
                "",
                "BindingRoot",
                &[
                    "streamed-table__row",
                    "row-direction-normal",
                    "streamed-list-view__disable-controller-cell",
                ],
                &[],
            ));
            // Different integer columns expose incorrect inversion/misalignment.
            let (f, pct, start, opportunities) = if n == 3 {
                (
                    "4-2-4 MD",
                    "0%".to_string(),
                    "0".to_string(),
                    "0".to_string(),
                )
            } else {
                (
                    "4-2-3-1 MD MO",
                    format!("{},5 %", n + 21),
                    (n + 4).to_string(),
                    (n + bias).to_string(),
                )
            };
            for (ix, val) in [f.to_string(), pct, start, opportunities]
                .into_iter()
                .enumerate()
            {
                let cell = format!("{row}/{}", ix + 1);
                nodes.push(role_item(&cell, "", "Cell", &["streamed-table__cell"], &[]));
                let mut leaf = item(&format!("{cell}/0"), "", Some(&val), &[]);
                if ix == 3 && n != 3 {
                    leaf["classes"] = json!([sign]);
                }
                nodes.push(leaf);
            }
        }
        // A text outside the row is not a fifth metric, even under the same table.
        nodes.push(item(&format!("{p}/9"), "starts", Some("9999"), &[]));
    }
    nodes.push(role_item(
        "0/2/4",
        "",
        "StreamedTable",
        &["streamed-table", "navigatable-no-cursor"],
        &["isformationsused", "GenericModalDialog"],
    ));
    nodes.push(role_item(
        "0/4",
        "",
        "StreamedTable",
        &["streamed-table", "navigatable-no-cursor"],
        &["isformationsused"],
    ));
    nodes
}

#[test]
fn formation_usage_pairs_owned_columns_despite_inverted_headers_and_reversed_results() {
    let mut nodes = captured_formation_tables();
    for reversed in [false, true] {
        if reversed {
            nodes.reverse();
        }
        let reply = read_card("game_opponent_report_read", nodes.clone()).unwrap();
        assert_eq!(reply["scope"], "visible_formation_usage_tables");
        assert_eq!(reply["analysis_tab"], "Análise da Formação");
        assert_eq!(reply["sections"], json!({}));
        assert_eq!(reply["not_rendered"].as_array().unwrap().len(), 8);
        let tables = reply["analysis_formation_tables"].as_array().unwrap();
        assert_eq!(tables.len(), 2);
        for (i, (phase, label, expected)) in [
            ("in_possession", "Oportunidades para", "41"),
            ("out_of_possession", "Oportunidades contra", "61"),
        ]
        .into_iter()
        .enumerate()
        {
            let table = &tables[i];
            assert_eq!(table["phase"], phase);
            assert_eq!(
                table["headers"],
                json!(["Formação", "Frequência", "Início", label])
            );
            assert_eq!(table["rows"].as_array().unwrap().len(), 4);
            assert_eq!(
                table["rows"][0],
                json!({
                    "formation":"4-2-3-1 MD MO","frequency":"21,5 %","starts":"4","opportunities":expected,
                })
            );
            assert_eq!(
                table["rows"][3],
                json!({
                    "formation":"4-2-4 MD","frequency":"0%","starts":"0","opportunities":"0",
                })
            );
        }
        assert!(!reply.to_string().contains("9999"));
    }
}

#[test]
fn formation_usage_does_not_infer_ambiguous_or_moved_columns() {
    for case in 0..7 {
        let mut nodes = captured_formation_tables();
        let update = |nodes: &mut Vec<Value>, path: &str, k: &str, val: Value| {
            nodes.iter_mut().find(|n| n["path"] == path).unwrap()[k] = val;
        };
        let want = match case {
            0 => {
                update(&mut nodes, "0/2/0/0/0/0/0", "text", json!("Início"));
                update(
                    &mut nodes,
                    "0/2/0/0/1/0/0",
                    "text",
                    json!("Oportunidades para"),
                );
                "header labels or order"
            }
            1 => {
                update(
                    &mut nodes,
                    "0/2/0/1/0/3/0",
                    "classes",
                    json!(["tifo-text-communication-feedback-positive"]),
                );
                "opportunity style disagrees"
            }
            2 => {
                for n in &mut nodes {
                    if n["classes"] == json!(["tifo-text-communication-feedback-negative"]) {
                        n["classes"] = json!([]);
                    }
                }
                "no independently styled opportunity cell"
            }
            3 => {
                nodes.push(item("0/2/1/0/0/1/0/3/1", "second", Some("18"), &[]));
                "text within a formation-table column"
            }
            4 => {
                nodes.push(role_item(
                    "0/2/0/8",
                    "",
                    "Cell",
                    &["streamed-table__cell"],
                    &[],
                ));
                nodes.push(item("0/2/0/8/0", "", Some("91"), &[]));
                "no direct row owner"
            }
            5 => {
                update(&mut nodes, "0/2/1/0", "path", json!("0/2/8"));
                "out-of-possession local-formation owner"
            }
            _ => {
                update(&mut nodes, "0/2/0/1/0/2/0", "text", json!("31"));
                "do not confirm the observed column alignment"
            }
        };
        let err = read_card("game_opponent_report_read", nodes).unwrap_err();
        assert!(err.message.contains(want), "case {case}: {}", err.message);
    }
}

#[test]
fn formation_usage_requires_visible_body_and_stable_bound_cells_without_navigation() {
    let mut nodes = captured_formation_tables();
    nodes.iter_mut().find(|n| n["path"] == "0/2").unwrap()["ancestors"] = json!([
        "ExpectedFormation",
        "TabButtons",
        "TeamReportFormationAnalysis"
    ]);
    let err = read_card("game_opponent_report_read", nodes).unwrap_err();
    assert!(
        err.message
            .contains("visible ExpectedFormation analysis body")
    );

    for change_tab in [false, true] {
        let mut nodes = captured_formation_tables();
        let mut snapshots = 0;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let reply = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    if q["name"] == "TeamReportExpectedFormation" {
                        snapshots += 1;
                        if snapshots == 2 && !change_tab {
                            let cell = nodes
                                .iter_mut()
                                .find(|n| n["path"] == "0/2/1/0/0/1/0/3/0")
                                .unwrap();
                            cell["text"] = json!("99");
                        }
                    }
                    if change_tab && snapshots > 0 && q["name"] == "navigation-tab-default-default"
                    {
                        nodes.iter_mut().find(|n| n["path"] == "0/1/0").unwrap()["classes"] =
                            json!([]);
                        nodes.iter_mut().find(|n| n["path"] == "0/1/1").unwrap()["classes"] =
                            json!(["buttongroup__button--active"]);
                    }
                    fake::find(&nodes, &q)
                }
                op => panic!("a selected formation analysis tab must not dispatch {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
        });
        let _env = BridgeEnv::set(s.addr());
        let err = engine::execute("game_opponent_report_read", &json!({})).unwrap_err();
        assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
        if change_tab {
            assert!(err.message.contains("selected tab changed"));
        } else {
            assert!(err.message.contains("table owner or content changed"));
        }
    }
}

fn add_trailing_formation_header(nodes: &mut Vec<Value>, path: &str) {
    nodes.push(role_item(path, "", "Pane", &[], &["column-headers"]));
    nodes.push(role_item(
        &format!("{path}/0"),
        "",
        "TemplateContainer",
        &["streamed-table__header", "streamed-table__column"],
        &["column-headers"],
    ));
}

#[test]
fn formation_usage_accepts_the_observed_empty_trailing_header_in_both_phases() {
    let mut nodes = captured_formation_tables();
    let expected = read_card("game_opponent_report_read", nodes.clone()).unwrap();
    for path in ["0/2/0/0/4", "0/2/1/0/0/0/4"] {
        add_trailing_formation_header(&mut nodes, path);
        nodes.push(item(
            &format!("{path}/0/0"),
            "text",
            Some("<b></b>"),
            &["TIFO-TableHeaderTemplate", "column-headers"],
        ));
    }
    let actual = read_card("game_opponent_report_read", nodes).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(
        actual["analysis_formation_tables"][0]["rows"][0]["starts"],
        "4"
    );
    assert_eq!(
        actual["analysis_formation_tables"][0]["rows"][0]["opportunities"],
        "41"
    );
    assert_eq!(
        actual["analysis_formation_tables"][1]["rows"][0]["starts"],
        "4"
    );
    assert_eq!(
        actual["analysis_formation_tables"][1]["rows"][0]["opportunities"],
        "61"
    );
}

#[test]
fn formation_usage_rejects_an_unproven_trailing_header_or_slot() {
    for owner in ["0/2/0/0", "0/2/1/0/0/0"] {
        let trailing = format!("{owner}/4");
        for case in 0..6 {
            let mut nodes = captured_formation_tables();
            add_trailing_formation_header(&mut nodes, &trailing);
            let want = match case {
                0 => {
                    nodes.push(item(
                        &format!("{trailing}/0/0"),
                        "text",
                        Some("Frequência"),
                        &["TIFO-TableHeaderTemplate", "column-headers"],
                    ));
                    "trailing header Pane is not the observed empty template"
                }
                1 => {
                    add_trailing_formation_header(&mut nodes, &format!("{owner}/5"));
                    "unexpected or duplicate column slots"
                }
                2 => {
                    nodes.push(role_item(&trailing, "", "Pane", &[], &["column-headers"]));
                    "trailing header Pane is ambiguous"
                }
                3 => {
                    nodes
                        .iter_mut()
                        .find(|n| n["path"] == format!("{trailing}/0"))
                        .unwrap()["classes"] = json!(["streamed-table__header"]);
                    "trailing header Pane is not the observed empty template"
                }
                4 => {
                    add_trailing_formation_header(&mut nodes, &format!("{owner}/h4"));
                    "header Pane owner is not a numeric slot"
                }
                _ => {
                    let duplicate = nodes
                        .iter()
                        .find(|n| n["path"] == format!("{trailing}/0"))
                        .unwrap()
                        .clone();
                    nodes.push(duplicate);
                    "expected one visible trailing formation table header template"
                }
            };
            let error = read_card("game_opponent_report_read", nodes).unwrap_err();
            assert_eq!(error.code, crate::reply::Code::PreconditionFailed);
            assert!(
                error.message.contains(want),
                "case {case}: {}",
                error.message
            );
        }
    }
}

#[test]
fn formation_usage_trailing_header_must_stay_stable_but_never_changes_body_slots() {
    let mut nodes = captured_formation_tables();
    add_trailing_formation_header(&mut nodes, "0/2/0/0/4");
    add_trailing_formation_header(&mut nodes, "0/2/1/0/0/0/4");
    let mut extra_body = nodes.clone();
    extra_body.push(item("0/2/0/1/0/0/0", "", Some("14"), &[]));
    let error = read_card("game_opponent_report_read", extra_body).unwrap_err();
    assert!(
        error
            .message
            .contains("unexpected or duplicate column slots")
    );

    let mut snapshots = 0;
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                if q["name"] == "TeamReportExpectedFormation" {
                    snapshots += 1;
                    if snapshots == 2 {
                        nodes.retain(|n| n["path"] != "0/2/0/0/4" && n["path"] != "0/2/0/0/4/0");
                    }
                }
                fake::find(&nodes, &q)
            }
            op => panic!("selected formation analysis must not dispatch {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let error = engine::execute("game_opponent_report_read", &json!({})).unwrap_err();
    assert_eq!(error.code, crate::reply::Code::PreconditionFailed);
    assert!(error.message.contains("table owner or content changed"));
}

fn goals_on_screen(title: &str, formation: &str) -> Vec<Value> {
    let mut nodes = vec![
        item("0", "TeamReportSite", None, &[]),
        item(
            "0/2",
            "GoalAnalysis-Content",
            None,
            &["TabsContent", "GoalAnalysis"],
        ),
        item(
            "0/2/0",
            "GoalsSection",
            None,
            &["TabsContent", "GoalAnalysis", "GoalAnalysis-Content"],
        ),
        item("0/3", "text", Some("San Jose"), &["TeamNameContent"]),
    ];
    for (path, tab, label, active) in [
        ("0/1/0", "GoalAnalysis", title, true),
        ("0/1/1", "FormationAnalysis", formation, false),
    ] {
        nodes.push(active_report_control(path, tab, active));
        nodes.push(item(
            &format!("{path}/0"),
            "navigation-tab-title-text",
            Some(label),
            &[
                "navigation-tab-default-default",
                tab,
                "TabButtons",
                "TeamReport",
            ],
        ));
    }
    // Both visible timing charts share the same template. Neither order nor
    // the presence of just one direction label identifies both series.
    for i in 0..2 {
        let path = format!("0/2/0/{i}/0/0");
        nodes.push(item(
            &path,
            "Frame",
            None,
            &["GoalsSection", "TabsContent", "GoalAnalysis"],
        ));
        nodes.push(role_item(
            &format!("{path}/0"),
            "GoalsTemplate",
            "TemplateContainer",
            &[],
            &["Frame", "GoalsSection", "TabsContent", "GoalAnalysis"],
        ));
        for (j, bin) in ["1-15", "16-30", "31-45", "46-60", "61-75", "76-90", "90+"]
            .iter()
            .enumerate()
        {
            let chain = [
                "Frame",
                "Frame",
                "GoalTimes",
                "GoalTimes",
                "GoalsTemplate",
                "Frame",
                "GoalsSection",
                "TabsContent",
                "GoalAnalysis",
            ];
            nodes.push(item(
                &format!("{path}/0/0/0/{j}/0/0"),
                "RangeText",
                Some(bin),
                &chain,
            ));
            nodes.push(item(
                &format!("{path}/0/0/0/{j}/1/0"),
                "text",
                Some("2"),
                &chain,
            ));
        }
    }
    nodes
}

#[test]
fn active_goal_analysis_does_not_navigate_away_or_infer_unverified_directions() {
    for (title, formation) in [
        ("Análise dos Golos", "Análise da Formação"),
        ("Goal Analysis", "Formation Analysis"),
    ] {
        let mut nodes = goals_on_screen(title, formation);
        if title == "Análise dos Golos" {
            nodes.push(item(
                "0/2/0/1/0/0/1",
                "",
                Some("Concedidos"),
                &["Frame", "GoalsSection", "TabsContent", "GoalAnalysis"],
            ));
        }
        let err = read_card("game_opponent_report_read", nodes).unwrap_err();
        assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
        assert!(err.message.contains("Goal Analysis"));
    }
}

#[test]
fn active_goal_analysis_preserves_explicitly_owned_data() {
    let mut nodes = goals_on_screen("Goal Analysis", "Formation Analysis");
    nodes.push(item(
        "0/2/0/5",
        "text",
        Some("3"),
        &[
            "GoalAnalysisConceding",
            "GoalsSection",
            "TabsContent",
            "GoalAnalysis",
        ],
    ));
    let reply = read_card("game_opponent_report_read", nodes).unwrap();
    assert_eq!(reply["scope"], "visible_report_only");
    assert_eq!(
        reply["sections"]["goals_against"][0]["cells"][0]["value"],
        "3"
    );
    assert!(reply["sections"].get("goals_for").is_none());
    assert!(
        reply["not_rendered"]
            .as_array()
            .unwrap()
            .contains(&json!("goals_for"))
    );
}

fn goal_cell(path: &str, name: &str, value: &str, owners: &[&str]) -> Value {
    item(path, name, Some(value), owners)
}

fn add_outgoing_goal_ghosts(nodes: &mut Vec<Value>) {
    nodes.extend([
        item(
            "0/5",
            "FormationAnalysis-Content",
            None,
            &["TabsContent", "FormationAnalysis", "TeamReport"],
        ),
        item(
            "0/5/0",
            "ExpectedFormations",
            None,
            &["FormationAnalysis-Content"],
        ),
        goal_cell(
            "0/5/0/0",
            "FormationName",
            "5-2-3 DM Wide",
            &[
                "ExpectedFormations",
                "FormationAnalysis-Content",
                "TabsContent",
                "TeamReport",
            ],
        ),
        item(
            "0/5/1",
            "GoalAnalysisConceding",
            None,
            &["FormationAnalysis-Content"],
        ),
        goal_cell(
            "0/5/1/0",
            "Value",
            "13",
            &[
                "GoalAnalysisConceding",
                "FormationAnalysis-Content",
                "TabsContent",
            ],
        ),
    ]);
}

#[test]
fn active_goal_analysis_refuses_stale_sibling_sections_without_navigation() {
    let mut nodes = goals_on_screen("Goal Analysis", "Formation Analysis");
    add_outgoing_goal_ghosts(&mut nodes);
    let error = read_card("game_opponent_report_read", nodes).unwrap_err();
    assert_eq!(error.code, crate::reply::Code::PreconditionFailed);
    assert!(error.message.contains("no supported report sections"));
}

#[test]
fn active_goal_analysis_keeps_owned_data_without_sibling_or_nested_noise() {
    let mut nodes = goals_on_screen("Goal Analysis", "Formation Analysis");
    add_outgoing_goal_ghosts(&mut nodes);
    nodes.extend([
        goal_cell(
            "0/2/0/5",
            "Value",
            "7",
            &[
                "GoalAnalysisConceding",
                "GoalsSection",
                "GoalAnalysis-Content",
            ],
        ),
        goal_cell(
            "0/2/7/0",
            "FormationName",
            "4-4-2",
            &["ExpectedFormations", "GoalAnalysis-Content"],
        ),
        goal_cell(
            "0/2/8/0",
            "Value",
            "99",
            &[
                "GoalAnalysisScoring",
                "GenericModalDialog",
                "GoalAnalysis-Content",
            ],
        ),
    ]);
    let reply = read_card("game_opponent_report_read", nodes).unwrap();
    assert_eq!(reply["scope"], "visible_report_only");
    assert_eq!(
        reply["sections"],
        json!({"goals_against": [{"ui_path":"0/2/0/5", "cells":[{"field":"Value","value":"7"}]}]})
    );
    let missing = reply["not_rendered"].as_array().unwrap();
    assert!(missing.contains(&json!("formations")));
    assert!(missing.contains(&json!("goals_for")));
}

#[test]
fn active_goal_analysis_demands_a_unique_visible_body() {
    for case in ["missing", "ambiguous", "overlay", "nested"] {
        let mut nodes = goals_on_screen("Goal Analysis", "Formation Analysis");
        nodes.push(goal_cell(
            "0/2/0/5",
            "Value",
            "7",
            &[
                "GoalAnalysisConceding",
                "GoalsSection",
                "GoalAnalysis-Content",
            ],
        ));
        match case {
            "missing" => nodes.retain(|n| n["name"] != "GoalAnalysis-Content"),
            "ambiguous" => nodes.push(item("0/6", "GoalAnalysis-Content", None, &[])),
            "overlay" => {
                let body = nodes.iter_mut().find(|n| n["path"] == "0/2").unwrap();
                body["ancestors"] = json!(["GenericModalDialog"]);
            }
            "nested" => nodes.push(item(
                "0/2/9",
                "GoalAnalysis-Content",
                None,
                &["GoalAnalysis-Content"],
            )),
            _ => unreachable!(),
        }
        let error = read_card("game_opponent_report_read", nodes).unwrap_err();
        assert_eq!(error.code, crate::reply::Code::PreconditionFailed, "{case}");
    }
}

#[test]
fn active_goal_analysis_refuses_when_its_body_relocates_during_scoped_capture() {
    use std::sync::atomic::AtomicBool;

    let mut before = goals_on_screen("Goal Analysis", "Formation Analysis");
    before.push(goal_cell(
        "0/2/0/5",
        "Value",
        "7",
        &[
            "GoalAnalysisConceding",
            "GoalsSection",
            "GoalAnalysis-Content",
        ],
    ));
    let mut after = before.clone();
    for n in &mut after {
        let path = n["path"].as_str().unwrap();
        if path == "0/2" || path.starts_with("0/2/") {
            n["path"] = json!(path.replacen("0/2", "0/6", 1));
        }
    }
    let captured = AtomicBool::new(false);
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                assert!(
                    q["type"] != "SIText" || q["under"] != "0",
                    "unexpected whole report text capture"
                );
                let nodes = if captured.load(Ordering::SeqCst) {
                    &after
                } else {
                    &before
                };
                let result = fake::find(nodes, &q);
                if q["type"] == "SIText" && q["under"] == "0/2" {
                    captured.store(true, Ordering::SeqCst);
                }
                result
            }
            op => panic!("read-only active Goal Analysis should not send {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let error = engine::execute("game_opponent_report_read", &json!({})).unwrap_err();
    assert_eq!(error.code, crate::reply::Code::PreconditionFailed);
    assert!(error.message.contains("content moved"));
}

#[test]
fn conflicting_goal_analysis_selection_refuses_even_explicit_sections() {
    let mut nodes = goals_on_screen("Goal Analysis", "Formation Analysis");
    nodes.push(active_report_control("0/1/2", "Overview", true));
    nodes.push(item(
        "0/2/0/5",
        "text",
        Some("3"),
        &[
            "GoalAnalysisConceding",
            "GoalsSection",
            "TabsContent",
            "GoalAnalysis",
        ],
    ));
    let err = read_card("game_opponent_report_read", nodes).unwrap_err();
    assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
    assert!(err.message.contains("selected team report tab"));
}

#[derive(Clone, Copy, Debug)]
enum GoalReadBack {
    Unconfirmed,
    Confirmed,
    BindsBeforeMarker,
    LosesMarkerDuringTextCapture,
    WrongBody,
}

fn after_goal_dispatch(scenario: GoalReadBack) -> Result<Value, crate::reply::ToolError> {
    use std::sync::{Arc, atomic::AtomicUsize};

    let sent = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&sent);
    let mut polls = 0;
    let mut marker_lost = false;
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let dispatched = sent.load(Ordering::SeqCst) != 0;
                if dispatched && q["name"] == "TeamReportSite" {
                    polls += 1;
                }
                let selected = dispatched
                    && match scenario {
                        GoalReadBack::Unconfirmed => false,
                        GoalReadBack::BindsBeforeMarker => polls > 1,
                        GoalReadBack::LosesMarkerDuringTextCapture => !marker_lost,
                        GoalReadBack::Confirmed | GoalReadBack::WrongBody => true,
                    };
                let owners = [
                    "TestTabGridCompositionSet",
                    "GoalAnalysis",
                    "TabButtons",
                    "TeamReport",
                ];
                let mut nodes = vec![
                    item("0", "TeamReportSite", None, &[]),
                    item("0/3", "text", Some("Santa Clara"), &["TeamNameContent"]),
                    // Legacy layout: no positively selected Overview. This fixture
                    // exercises the still-supported automatic analysis transition.
                    active_report_control("0/2/0", "Overview", false),
                    active_report_control("0/2/1", "GoalAnalysis", selected),
                    item(
                        "0/2/1/0",
                        "navigation-tab-title-text",
                        Some("Goal Analysis"),
                        &owners,
                    ),
                ];
                if dispatched {
                    let body = if matches!(scenario, GoalReadBack::WrongBody) {
                        "FormationAnalysis-Content"
                    } else {
                        "GoalAnalysis-Content"
                    };
                    nodes.extend([
                        item(
                            "0/4",
                            "TestTabGridCompositionSet",
                            None,
                            &["TabsContent", "GoalAnalysis"],
                        ),
                        item(
                            "0/4/0",
                            body,
                            None,
                            &["TestTabGridCompositionSet", "TabsContent", "GoalAnalysis"],
                        ),
                        item(
                            "0/4/0/1",
                            "GoalsSection",
                            None,
                            &[body, "TabsContent", "GoalAnalysis"],
                        ),
                        item(
                            "0/4/0/1/0",
                            "Value",
                            Some(if selected { "3" } else { "99" }),
                            &[
                                "GoalAnalysisConceding",
                                "GoalsSection",
                                body,
                                "TabsContent",
                                "GoalAnalysis",
                            ],
                        ),
                    ]);
                    if (q["under"] == "0" || q["under"] == "0/4/0") && q["type"] == "SIText" {
                        marker_lost = true;
                    }
                }
                fake::find(&nodes, &q)
            }
            "ui_press" => {
                assert_eq!(q["path"], "0/2/1/0");
                assert_eq!(q["expect"], "Goal Analysis");
                assert_eq!(sent.fetch_add(1, Ordering::SeqCst), 0);
                json!({})
            }
            op => panic!("unexpected {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let got = engine::execute("game_opponent_report_read", &json!({}));
    assert_eq!(observed.load(Ordering::SeqCst), 1, "{scenario:?}");
    got
}

#[test]
fn goal_readback_never_uses_stale_data_after_one_legitimate_press() {
    for case in [
        GoalReadBack::Unconfirmed,
        GoalReadBack::WrongBody,
        GoalReadBack::LosesMarkerDuringTextCapture,
    ] {
        match after_goal_dispatch(case) {
            Ok(reply) => {
                assert_eq!(reply["scope"], "overview_before_tab_selection", "{case:?}");
                assert_eq!(reply["sections"], json!({}), "{case:?}");
            }
            Err(err) => assert_eq!(err.code, crate::reply::Code::PreconditionFailed, "{case:?}"),
        }
    }
}

#[test]
fn goal_readback_waits_for_confirmed_marker_and_preserves_owned_section() {
    for case in [GoalReadBack::Confirmed, GoalReadBack::BindsBeforeMarker] {
        let reply = after_goal_dispatch(case).unwrap();
        assert_eq!(reply["scope"], "visible_report_only", "{case:?}");
        assert_eq!(reply["analysis_tab"], "Goal Analysis", "{case:?}");
        assert_eq!(
            reply["sections"]["goals_against"][0]["cells"][0]["value"], "3",
            "{case:?}"
        );
        assert!(reply["sections"].get("goals_for").is_none());
    }
}

#[derive(Clone, Copy, Debug)]
enum GoalPaneAppears {
    AlreadyVisible,
    DuringTextCapture,
    WhileFindingFallbackTab,
}

fn stale_goal_layout(visible: bool, anchor: &str, with_owned_cell: bool) -> Vec<Value> {
    let mut nodes = vec![item("0", "TeamReportSite", None, &[])];
    for (path, owner, title) in [
        ("0/2/0", "FormationAnalysis", "Formation Analysis"),
        ("0/2/1", "GoalAnalysis", "Goal Analysis"),
    ] {
        nodes.push(active_report_control(path, owner, false));
        nodes.push(item(
            &format!("{path}/0"),
            "navigation-tab-title-text",
            Some(title),
            &[
                "navigation-tab-default-default",
                owner,
                "TabButtons",
                "TeamReport",
            ],
        ));
    }
    if visible {
        if matches!(anchor, "both" | "GoalAnalysis-Content") {
            nodes.push(item("0/1", "GoalAnalysis-Content", None, &[]));
        }
        if matches!(anchor, "both" | "AssistsSection" | "GoalsSection") {
            nodes.push(item(
                "0/1/1",
                if anchor == "both" {
                    "AssistsSection"
                } else {
                    anchor
                },
                None,
                &["TabsContent", "GoalAnalysis", "GoalAnalysis-Content"],
            ));
        }
        if with_owned_cell {
            nodes.push(item(
                "0/1/1/0",
                "text",
                Some("3"),
                &["GoalAnalysisConceding", "AssistsSection", "GoalAnalysis"],
            ));
        }
    }
    nodes
}

#[test]
fn goal_analysis_body_without_current_selection_never_dispatches_fallback() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize},
    };
    for (appears, anchor, with_owned_cell) in [
        (GoalPaneAppears::AlreadyVisible, "both", false),
        (GoalPaneAppears::AlreadyVisible, "both", true),
        (
            GoalPaneAppears::AlreadyVisible,
            "GoalAnalysis-Content",
            false,
        ),
        (GoalPaneAppears::AlreadyVisible, "AssistsSection", false),
        (GoalPaneAppears::AlreadyVisible, "GoalsSection", false),
        (GoalPaneAppears::DuringTextCapture, "both", false),
        (GoalPaneAppears::WhileFindingFallbackTab, "both", false),
    ] {
        let visible = AtomicBool::new(matches!(appears, GoalPaneAppears::AlreadyVisible));
        let sent = Arc::new(AtomicUsize::new(0));
        let presses = Arc::clone(&sent);
        let server = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let reply = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let result = fake::find(
                        &stale_goal_layout(visible.load(Ordering::SeqCst), anchor, with_owned_cell),
                        &q,
                    );
                    if q["under"] == "0"
                        && match appears {
                            GoalPaneAppears::AlreadyVisible => false,
                            GoalPaneAppears::DuringTextCapture => q["type"] == "SIText",
                            GoalPaneAppears::WhileFindingFallbackTab => {
                                q["name"] == "navigation-tab-title-text"
                            }
                        }
                    {
                        visible.store(true, Ordering::SeqCst);
                    }
                    result
                }
                "ui_press" => {
                    assert_eq!(q["path"], "0/2/0/0");
                    presses.fetch_add(1, Ordering::SeqCst);
                    json!({})
                }
                op => panic!("unexpected {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = engine::execute("game_opponent_report_read", &json!({}));
        assert_eq!(sent.load(Ordering::SeqCst), 0, "{appears:?}");
        let err = reply.unwrap_err();
        assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
        assert!(err.message.contains("Goal Analysis"), "{err:?}");
    }
}

#[test]
fn goal_analysis_selection_disappearing_during_capture_does_not_return_stale_data() {
    use std::sync::atomic::AtomicBool;

    let mut before = goals_on_screen("Goal Analysis", "Formation Analysis");
    before.push(item(
        "0/2/0/5",
        "text",
        Some("3"),
        &["GoalAnalysisConceding", "GoalsSection", "GoalAnalysis"],
    ));
    let after = stale_goal_layout(false, "neither", false);
    let changed = AtomicBool::new(false);
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let snapshot = if changed.load(Ordering::SeqCst) {
                    &after
                } else {
                    &before
                };
                let result = fake::find(snapshot, &q);
                if q["under"] == "0/2" && q["type"] == "SIText" {
                    changed.store(true, Ordering::SeqCst);
                }
                result
            }
            op => panic!("stale Goal Analysis should not send {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let err = engine::execute("game_opponent_report_read", &json!({})).unwrap_err();
    assert_eq!(err.code, crate::reply::Code::PreconditionFailed);
    assert!(err.message.contains("Goal Analysis selection changed"));
}

#[test]
fn overview_ignores_hidden_and_overlay_goal_content() {
    let nodes = vec![
        item("0", "TeamReportSite", None, &[]),
        item("0/1", "text", Some("Santa Clara"), &["TeamNameContent"]),
        {
            let mut hidden = item("0/2", "GoalAnalysis-Content", None, &[]);
            hidden["shown"] = json!(false);
            hidden
        },
        item("0/3", "GoalAnalysis-Content", None, &["FloatingElement"]),
        item("0/4", "GoalAnalysis-Content", None, &["ReportHeader"]),
    ];
    let got = read_card("game_opponent_report_read", nodes).unwrap();
    assert_eq!(got["scope"], "visible_opponent_overview");
    assert_eq!(got["overview"]["next_match"]["opponent"], "Santa Clara");
    assert_eq!(got["sections"], json!({}));
}

#[test]
fn historical_formation_usage_refuses_when_expected_subtab_becomes_selected_during_read() {
    use std::sync::atomic::AtomicBool;

    for owner in ["ExpectedTactic", "ExpectedTacticalStyle"] {
        let old = captured_formation_tables();
        let changed = AtomicBool::new(false);
        let server = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let reply = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    if q["type"] == "StreamedTable" {
                        changed.store(true, Ordering::SeqCst);
                    }
                    let mut nodes = old.clone();
                    if changed.load(Ordering::SeqCst) {
                        let mut active = item(
                            "0/1/3",
                            owner,
                            None,
                            &["TabButtons", "TeamReportFormationAnalysis"],
                        );
                        active["classes"] = json!(["buttongroup__button--active"]);
                        nodes.push(active);
                    }
                    fake::find(&nodes, &q)
                }
                op => panic!("late ExpectedTactic selection was navigated away: {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let error = engine::execute("game_opponent_report_read", &json!({})).unwrap_err();
        assert_eq!(error.code, crate::reply::Code::PreconditionFailed);
        assert!(error.message.contains(&format!("changed to {owner}")));
    }
}
