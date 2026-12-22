use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        labels,
        ui::fake::{element, find},
    },
    reply::{Code, ToolResult},
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const BUTTON: &str = "0/2/0/0/2/0";
const SECTION: &str = "0/2/0/1/2";
const SLOTS: [&str; 14] = [
    "ST", "AML", "AMC", "AMR", "ML", "MC", "MR", "WBL", "DM", "WBR", "DL", "DC", "DR", "GK",
];
const PT_COMPACT_LABELS: [&str; 14] = [
    "PL", "MOE", "MOC", "MOD", "ME", "MC", "MD", "DAE", "MD", "DAD", "DE", "DC", "DD", "GR",
];
const PT_LONG_LABELS: [&str; 14] = [
    "PL (C)", "MO (E)", "MO (C)", "MO (D)", "M (E)", "M (C)", "M (D)", "DA (E)", "MD", "DA (D)",
    "D (E)", "D (C)", "D (D)", "GR",
];
// Santa Clara, Goal Analysis → Positions, English. The first diagram has a
// named PositionsTemplate wrapper; the second has no such named ancestor.
const COUNTS: [[u32; 14]; 2] = [
    [2, 4, 0, 4, 0, 9, 0, 0, 2, 0, 0, 0, 0, 0],
    [12, 1, 2, 0, 0, 5, 0, 0, 1, 0, 1, 0, 1, 0],
];

fn fixture_with(
    outer_title: &str,
    subtab_caption: &str,
    headings: [&str; 2],
    labels_for_slots: [&str; 14],
) -> Vec<Value> {
    let nav = ["GoalAnalysis", "TabButtons", "TeamReport"];
    let mut outer = element(
        "0/1",
        Some("navigation-tab-default-default"),
        "VisualElement",
        None,
        &nav,
    );
    outer["classes"] = json!(["navigation-tab-default-default--active-true"]);
    let mut button = element(
        BUTTON,
        Some("PositionsButton"),
        "SIButton",
        None,
        &[
            "SIStyleSetter_LastTab",
            "TabButtons",
            "GoalAnalysis",
            "GoalAnalysis-Content",
        ],
    );
    button["classes"] = json!([
        "buttongroup__button--active",
        "buttons-segmented-button-row-active-regular-placement-trailing"
    ]);
    let mut nodes = vec![
        element("0", Some("TeamReportSite"), "VisualElement", None, &[]),
        outer,
        element(
            "0/1/0",
            Some("navigation-tab-title-text"),
            "SIText",
            Some(outer_title),
            &nav,
        ),
        element(
            "0/2",
            Some("GoalAnalysis-Content"),
            "MultiGridLayoutElement",
            None,
            &[],
        ),
        button,
        element(
            &format!("{BUTTON}/0"),
            None,
            "SIText",
            Some(subtab_caption),
            &[
                "PositionsButton",
                "SIStyleSetter_LastTab",
                "TabButtons",
                "GoalAnalysis",
                "GoalAnalysis-Content",
            ],
        ),
        element(
            "0/2/0/0/1/0",
            Some("AssistsButton"),
            "SIButton",
            None,
            &[
                "SIStyleSetter_MidTab",
                "TabButtons",
                "GoalAnalysis",
                "GoalAnalysis-Content",
            ],
        ),
        element(
            SECTION,
            Some("PositionSection"),
            "VisualElement",
            None,
            &["TabsContent", "GoalAnalysis", "GoalAnalysis-Content"],
        ),
        element(
            "0/3",
            Some("Value"),
            "SIText",
            Some("999"),
            &["GoalAnalysisConceding"],
        ),
    ];
    let offsets = [
        "0", "1/0", "1/1", "1/2", "2/0", "2/1", "2/2", "3/0", "3/1", "3/2", "4/0", "4/1", "4/2",
        "5",
    ];
    for (side, heading) in headings.into_iter().enumerate() {
        let frame = format!("{SECTION}/{side}/0/0");
        nodes.push(element(
            &format!("{frame}/0/0"),
            Some("text"),
            "SIText",
            Some(heading),
            &[
                "Frame",
                "Frame",
                "PositionSection",
                "TabsContent",
                "GoalAnalysis",
            ],
        ));
        for (i, slot) in SLOTS.into_iter().enumerate() {
            let row = format!("{frame}/1/0/0/0/1/{}/0/0/0", offsets[i]);
            let mut chain = vec![slot];
            if side == 0 {
                chain.push("PositionsTemplate");
            }
            chain.extend(["Frame", "PositionSection", "TabsContent", "GoalAnalysis"]);
            nodes.push(element(
                &row,
                Some("PositionsTemplate_Item"),
                "VisualElement",
                None,
                &chain,
            ));
            chain.splice(
                ..0,
                ["Frame", "Frame", "TextFrame", "PositionsTemplate_Item"],
            );
            nodes.push(element(
                &format!("{row}/2/0/0/0"),
                Some("LabelText"),
                "SIText",
                Some(labels_for_slots[i]),
                &chain,
            ));
            chain.insert(0, "ValueFrame");
            nodes.push(element(
                &format!("{row}/2/0/0/1/0"),
                Some("ValueText"),
                "SIText",
                Some(&COUNTS[side][i].to_string()),
                &chain,
            ));
        }
    }
    nodes
}

fn fixture() -> Vec<Value> {
    fixture_with(
        "Goal Analysis",
        "Positions",
        ["Scoring", "Conceding"],
        SLOTS,
    )
}

fn pt_fixture() -> Vec<Value> {
    fixture_with(
        "Análise dos Golos",
        "Posições",
        ["Finalização", "Concedidos"],
        PT_COMPACT_LABELS,
    )
}

fn by_name<'a>(ns: &'a mut [Value], name: &str) -> &'a mut Value {
    ns.iter_mut().find(|n| n["name"] == name).unwrap()
}
fn by_path<'a>(ns: &'a mut [Value], path: &str) -> &'a mut Value {
    ns.iter_mut().find(|n| n["path"] == path).unwrap()
}
fn run(mut nodes: Vec<Value>, later: &'static str) -> ToolResult {
    nodes.reverse();
    let seen = Arc::new(AtomicUsize::new(0));
    let reads = Arc::clone(&seen);
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let mut reply = find(&nodes, &q);
                if q["type"] == "SIText" {
                    assert!(
                        q["under"] == BUTTON || q["under"] == SECTION,
                        "unscoped read {q}"
                    );
                    if q["under"] == SECTION && reads.fetch_add(1, Ordering::SeqCst) > 0 {
                        match later {
                            "truncated" => reply["complete"] = json!(false),
                            "value" => {
                                by_name(reply["matches"].as_array_mut().unwrap(), "ValueText")["text"] =
                                    json!("33")
                            }
                            _ => {}
                        }
                    }
                }
                if reads.load(Ordering::SeqCst) > 0
                    && later == "selection"
                    && q["name"] == "PositionsButton"
                {
                    by_name(reply["matches"].as_array_mut().unwrap(), "PositionsButton")["classes"] =
                        json!([]);
                }
                reply
            }
            op => panic!("selected Positions must not dispatch {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute("game_opponent_report_read", &json!({}));
    if result.is_ok() || matches!(later, "value" | "truncated") {
        assert_eq!(seen.load(Ordering::SeqCst), 2);
    }
    result
}

#[test]
fn captured_en_positions_keep_both_literal_panels_and_zeroes_without_navigation() {
    labels::testing::set(&[]);
    let out = run(fixture(), "stable").unwrap();
    assert_eq!(out["scope"], "visible_goal_position_panels");
    assert_eq!(out["analysis_tab"], "Goal Analysis");
    assert_eq!(out["analysis_subtab"], "Positions");
    assert_eq!(out["sections"], json!({}));
    assert_eq!(out["not_rendered"].as_array().unwrap().len(), 8);
    let panels = out["analysis_position_panels"].as_array().unwrap();
    assert_eq!(panels.len(), 2);
    for (i, heading) in ["Scoring", "Conceding"].into_iter().enumerate() {
        let rows: Vec<_> = SLOTS
            .into_iter()
            .zip(COUNTS[i])
            .map(|(label, count)| json!({"label":label,"count":count}))
            .collect();
        assert_eq!(panels[i], json!({"heading":heading,"positions":rows}));
    }
    assert!(!out.to_string().contains("999"));
}

#[test]
fn captured_pt_positions_keep_both_literal_panels_and_zeroes_without_navigation() {
    labels::testing::set(&[]);
    labels::testing::translate("positions", "Posições");
    for (outer, headings, slot_labels) in [
        (
            "Análise dos Golos",
            ["Finalização", "Concedidos"],
            PT_COMPACT_LABELS,
        ),
        ("Análise de Golos", ["Marcados", "Sofridos"], PT_LONG_LABELS),
        (
            "Análise dos Golos",
            ["Golos Marcados", "Golos Sofridos"],
            PT_COMPACT_LABELS,
        ),
    ] {
        let out = run(
            fixture_with(outer, "Posições", headings, slot_labels),
            "stable",
        )
        .unwrap();
        assert_eq!(out["scope"], "visible_goal_position_panels");
        assert_eq!(out["analysis_tab"], outer);
        assert_eq!(out["analysis_subtab"], "Posições");
        assert_eq!(out["sections"], json!({}));
        assert_eq!(out["not_rendered"].as_array().unwrap().len(), 8);
        let panels = out["analysis_position_panels"].as_array().unwrap();
        assert_eq!(panels.len(), 2);
        for (i, heading) in headings.into_iter().enumerate() {
            let rows: Vec<_> = slot_labels
                .into_iter()
                .zip(COUNTS[i])
                .map(|(label, count)| json!({"label":label,"count":count}))
                .collect();
            assert_eq!(panels[i], json!({"heading":heading,"positions":rows}));
        }
        assert!(!out.to_string().contains("999"));
    }
    labels::testing::set(&[]);
}

#[test]
fn positions_reject_ambiguous_or_unselected_controls_and_unbound_content() {
    labels::testing::set(&[]);
    for (name, field, bad) in [
        ("navigation-tab-default-default", "classes", json!([])),
        (
            "navigation-tab-title-text",
            "text",
            json!("Análise dos Golos"),
        ),
        ("PositionsButton", "type", json!("VisualElement")),
        ("PositionsButton", "enabled", json!(false)),
        (
            "PositionsButton",
            "classes",
            json!(["buttongroup__button--inactive"]),
        ),
        (
            "AssistsButton",
            "classes",
            json!(["buttongroup__button--active"]),
        ),
        ("PositionSection", "shown", json!(false)),
        ("PositionSection", "ancestors", json!(["GoalAnalysis"])),
        ("GoalAnalysis-Content", "path", json!("0/9")),
    ] {
        let mut ns = fixture();
        by_name(&mut ns, name)[field] = bad;
        assert_eq!(
            run(ns, "stable").unwrap_err().code,
            Code::PreconditionFailed,
            "{name}/{field}"
        );
    }
    for other in ["AssistsSection", "GoalsSection", "PositionSection"] {
        let mut ns = fixture();
        ns.push(element(
            "0/2/0/1/9",
            Some(other),
            "VisualElement",
            None,
            &["TabsContent", "GoalAnalysis"],
        ));
        assert_eq!(
            run(ns, "stable").unwrap_err().code,
            Code::PreconditionFailed
        );
    }
}

#[test]
fn positions_reject_orphans_crosswired_counts_and_uncaptured_labels() {
    labels::testing::set(&[]);
    for (name, field, bad) in [
        ("text", "text", json!("Conceding")),
        ("PositionsTemplate_Item", "shown", json!(false)),
        ("LabelText", "text", json!("GK")),
        ("ValueText", "path", json!(format!("{SECTION}/1/0/0/1/1"))),
        ("ValueText", "text", json!("-1")),
        ("ValueText", "text", json!("+2")),
        ("ValueText", "text", json!("4294967296")),
        ("ValueText", "text", json!("–")),
        ("ValueText", "text", json!("2%")),
    ] {
        let mut ns = fixture();
        by_name(&mut ns, name)[field] = bad;
        assert_eq!(
            run(ns, "stable").unwrap_err().code,
            Code::PreconditionFailed,
            "{name}/{field}"
        );
    }
    let mut ns = fixture();
    by_name(&mut ns, "ValueText")["ancestors"][5] = json!("AMR");
    assert_eq!(
        run(ns, "stable").unwrap_err().code,
        Code::PreconditionFailed
    );
    let mut ns = fixture();
    let extra = by_name(&mut ns, "ValueText").clone();
    ns.push(extra);
    assert_eq!(
        run(ns, "stable").unwrap_err().code,
        Code::PreconditionFailed
    );
}

#[test]
fn positions_pt_reject_mixed_locales_crosswired_labels_and_mismatched_panels() {
    labels::testing::set(&[]);
    labels::testing::translate("positions", "Posições");
    for (label, ns) in [
        (
            "pt_tab_with_en_subtab",
            fixture_with(
                "Análise dos Golos",
                "Positions",
                ["Finalização", "Concedidos"],
                PT_COMPACT_LABELS,
            ),
        ),
        (
            "en_tab_with_pt_subtab",
            fixture_with("Goal Analysis", "Posições", ["Scoring", "Conceding"], SLOTS),
        ),
        (
            "pt_tab_with_en_headings",
            fixture_with(
                "Análise dos Golos",
                "Posições",
                ["Scoring", "Conceding"],
                PT_COMPACT_LABELS,
            ),
        ),
        (
            "pt_tab_with_mixed_heading_pair",
            fixture_with(
                "Análise dos Golos",
                "Posições",
                ["Finalização", "Sofridos"],
                PT_COMPACT_LABELS,
            ),
        ),
        (
            "pt_tab_with_duplicate_headings",
            fixture_with(
                "Análise dos Golos",
                "Posições",
                ["Concedidos", "Concedidos"],
                PT_COMPACT_LABELS,
            ),
        ),
        (
            "pt_tab_with_en_slot_labels",
            fixture_with(
                "Análise dos Golos",
                "Posições",
                ["Finalização", "Concedidos"],
                SLOTS,
            ),
        ),
        (
            "en_tab_with_pt_slot_labels",
            fixture_with(
                "Goal Analysis",
                "Positions",
                ["Scoring", "Conceding"],
                PT_COMPACT_LABELS,
            ),
        ),
    ] {
        assert_eq!(
            run(ns, "stable").unwrap_err().code,
            Code::PreconditionFailed,
            "{label}"
        );
    }

    // Crosswired PT slot label ("GR" in "ST" slot) must fail closed.
    let mut crosswired = pt_fixture();
    by_path(
        &mut crosswired,
        &format!("{SECTION}/0/0/0/1/0/0/0/1/0/0/0/0/2/0/0/0"),
    )["text"] = json!("GR");
    assert_eq!(
        run(crosswired, "stable").unwrap_err().code,
        Code::PreconditionFailed
    );

    // Disagreed PT label style between Scoring ("PL") and Conceding ("PL (C)") must fail closed.
    let mut disagreed = pt_fixture();
    by_path(
        &mut disagreed,
        &format!("{SECTION}/1/0/0/1/0/0/0/1/0/0/0/0/2/0/0/0"),
    )["text"] = json!("PL (C)");
    assert_eq!(
        run(disagreed, "stable").unwrap_err().code,
        Code::PreconditionFailed
    );
    labels::testing::set(&[]);
}

#[test]
fn positions_refuse_partial_or_changing_captures() {
    labels::testing::set(&[]);
    for change in ["truncated", "value", "selection"] {
        assert_eq!(
            run(fixture(), change).unwrap_err().code,
            Code::PreconditionFailed,
            "en/{change}"
        );
        assert_eq!(
            run(pt_fixture(), change).unwrap_err().code,
            Code::PreconditionFailed,
            "pt/{change}"
        );
    }
}
