use super::*;
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        labels,
        ui::fake,
    },
    reply::Code,
};

const ROOT: &str = "0/7";
const PANE: &str = "0/7/0/0/0/0/0/0/0/0/0/2";
const BASE: &str = "0/7/0/0/0/0/0/0/0/0/0/2/0/0/0/0/1/0/0/0/0/0/0/0/0/0";
const P: &str = "0/7/0/0/0/0/0/0/0/0/0/2/0/0/0/0/1/0/0/0/0/0/0/0/0/0/1/0";
const COUNTS: [[u32; 7]; 2] = [[8, 2, 3, 3, 4, 1, 0], [4, 5, 5, 1, 2, 4, 2]];
const TAB_CHAIN: [&str; 4] = [
    "SIStyleSetter_FirstTab",
    "TabButtons",
    GOAL,
    "GoalAnalysis-Content",
];

fn el(p: &str, name: &str, kind: &str, text: Option<&str>, anc: &[&str]) -> Value {
    fake::element(p, Some(name), kind, text, anc)
}

fn fixture_with(
    outer_title: &str,
    subtab_caption: Option<&str>,
    headings: [&str; 2],
    chart_title: &str,
) -> Vec<Value> {
    let outer = [GOAL, "TabButtons", "TeamReport"];
    let mut button = el(
        &format!("{BASE}/0/0/0"),
        BUTTON,
        "SIButton",
        None,
        &TAB_CHAIN,
    );
    button["classes"] = json!([
        "sibutton",
        "buttongroup__button--active",
        "buttons-segmented-button-row-active-regular-placement-leading"
    ]);
    let mut tab = el(
        "0/7/1",
        "navigation-tab-default-default",
        "VisualElement",
        None,
        &outer,
    );
    tab["classes"] = json!(["navigation-tab-default-default--active-true"]);
    let mut ns = vec![
        el(ROOT, "TeamReportSite", "VisualElement", None, &[]),
        el(
            PANE,
            "GoalAnalysis-Content",
            "VisualElement",
            None,
            &["content-container"],
        ),
        el(
            P,
            SECTION,
            "VisualElement",
            None,
            &["TabsContent", GOAL, "GoalAnalysis-Content"],
        ),
        tab,
        el(
            "0/7/1/0",
            "navigation-tab-title-text",
            "SIText",
            Some(outer_title),
            &outer,
        ),
        button,
        el(
            &format!("{BASE}/0/1/0"),
            "AssistsButton",
            "SIButton",
            None,
            &[
                "SIStyleSetter_MidTab",
                "TabButtons",
                GOAL,
                "GoalAnalysis-Content",
            ],
        ),
        el(
            &format!("{BASE}/0/2/0"),
            "PositionsButton",
            "SIButton",
            None,
            &[
                "SIStyleSetter_LastTab",
                "TabButtons",
                GOAL,
                "GoalAnalysis-Content",
            ],
        ),
        el(
            "0/8/1",
            "text",
            "SIText",
            Some("Unrelated Portal view"),
            &["PortalScreen"],
        ),
    ];
    if let Some(caption) = subtab_caption {
        ns.push(fake::element(
            &format!("{BASE}/0/0/0/0"),
            None,
            "SIText",
            Some(caption),
            &[
                BUTTON,
                "SIStyleSetter_FirstTab",
                "TabButtons",
                GOAL,
                "GoalAnalysis-Content",
            ],
        ));
    }
    for (card, title) in headings.into_iter().enumerate() {
        let o = format!("{P}/{card}/0/0");
        let t = format!("{o}/2");
        ns.extend([
            el(
                &format!("{o}/0"),
                "text",
                "SIText",
                Some(title),
                &OWNER_CHAIN,
            ),
            el(&t, TEMPLATE, "TemplateContainer", None, &OWNER_CHAIN),
            el(
                &format!("{t}/0/2/0"),
                "text",
                "SIText",
                Some(chart_title),
                &[TEMPLATE, "Frame", SECTION, "TabsContent", GOAL],
            ),
            el(
                &format!("{t}/0/0/0/0"),
                "text",
                "SIText",
                Some("Goal Areas"),
                &[TEMPLATE],
            ),
            el(
                &format!("{t}/0/0/0/1"),
                "SubjectStatValue",
                "SIText",
                Some("999"),
                &["ZonesFrame", TEMPLATE],
            ),
            el(
                &format!("{t}/0/0/0/2"),
                "SubjectStatValue",
                "SIText",
                Some("-"),
                &["ZonesFrame", TEMPLATE],
            ),
            el(
                &format!("{t}/0/1/0/0"),
                "text",
                "SIText",
                Some("Goal Types"),
                &[TEMPLATE],
            ),
            el(
                &format!("{t}/0/1/0/1"),
                "text",
                "SIText",
                Some("888"),
                &["View", TEMPLATE],
            ),
        ]);
        for (i, label) in BINS.into_iter().enumerate() {
            let b = format!("{t}/0/2/1/0/{i}/0/0/0");
            ns.extend([
                el(
                    &format!("{b}/1/0"),
                    "RangeText",
                    "SIText",
                    Some(label),
                    &ROW_CHAIN,
                ),
                el(
                    &format!("{b}/0/0/0/0/0/0"),
                    "text",
                    "SIText",
                    Some(&COUNTS[card][i].to_string()),
                    &ROW_CHAIN,
                ),
            ]);
        }
    }
    ns
}

fn fixture() -> Vec<Value> {
    fixture_with(
        "Goal Analysis",
        None,
        ["Scoring", "Conceding"],
        "Goal Times",
    )
}

fn pt_fixture() -> Vec<Value> {
    fixture_with(
        "Análise dos Golos",
        Some("Golos"),
        ["Finalização", "Concedidos"],
        "Altura dos Golos",
    )
}

fn by_path<'a>(ns: &'a mut [Value], path: &str) -> &'a mut Value {
    ns.iter_mut()
        .find(|n| n["path"] == path)
        .expect("fixture path")
}
fn by_name<'a>(ns: &'a mut [Value], name: &str) -> &'a mut Value {
    ns.iter_mut()
        .find(|n| n["name"] == name)
        .expect("fixture element")
}
fn first_row() -> String {
    format!("{P}/0/0/0/2/0/2/1/0/0/0/0/0")
}

fn run(mut ns: Vec<Value>, mode: &str) -> R<Value> {
    // Bridge traversal order does not determine the bucket or side.
    ns.reverse();
    let mode = mode.to_owned();
    let mut reads = 0;
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                if mode == "selection_drift" && reads >= 1 && q["name"] == BUTTON {
                    by_name(&mut ns, BUTTON)["classes"] = json!(["buttongroup__button--inactive"]);
                }
                if mode == "pane_drift" && reads >= 1 && q["name"] == SECTION {
                    by_name(&mut ns, SECTION)["path"] = json!(format!("{BASE}/1/9"));
                }
                assert_ne!(
                    q["under"].as_str().filter(|_| q["type"] == "SIText"),
                    Some(ROOT)
                );
                let mut reply = fake::find(&ns, &q);
                if q["under"] == P && q["type"] == "SIText" {
                    reads += 1;
                    if reads == 2 && mode == "partial" {
                        reply["complete"] = json!(false);
                    }
                    if reads == 2 && mode == "value_drift" {
                        let p = format!("{}/0/0/0/0/0/0", first_row());
                        by_path(reply["matches"].as_array_mut().unwrap(), &p)["text"] = json!("81");
                    }
                }
                reply
            }
            op => panic!("read-only Goals should never dispatch {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let out = engine::execute("game_opponent_report_read", &json!({}));
    assert!(server.requests().iter().all(|q| q["op"] != "ui_press"));
    out
}

fn panel(heading: &str, counts: [u32; 7]) -> Value {
    let times: Vec<_> = BINS
        .into_iter()
        .zip(counts)
        .map(|(range, count)| json!({"range":range,"count":count}))
        .collect();
    json!({"heading":heading,"times":times})
}

#[test]
fn captured_en_goals_uses_labelled_timing_rows_without_navigation() {
    labels::testing::set(&[]);
    let out = run(fixture(), "stable").unwrap();
    assert_eq!(out["scope"], "visible_goal_timing_panels");
    assert_eq!(out["analysis_tab"], "Goal Analysis");
    assert_eq!(out["analysis_subtab"], "Goals");
    assert_eq!(out["sections"], json!({}));
    assert_eq!(
        out["analysis_goal_timing_panels"],
        json!([panel("Scoring", COUNTS[0]), panel("Conceding", COUNTS[1])])
    );
    let missing = out["not_rendered"].as_array().unwrap();
    assert_eq!(missing.len(), 8);
    assert!(missing.contains(&json!("goals_for")) && missing.contains(&json!("goals_against")));
    assert!(!out.to_string().contains("999"));
    assert!(!out.to_string().contains("888"));
    assert!(!out.to_string().contains("Portal view"));
}

#[test]
fn captured_pt_goals_uses_labelled_timing_rows_without_navigation() {
    labels::testing::set(&[]);
    labels::testing::translate("goals", "Golos");
    for (outer, headings, chart) in [
        (
            "Análise dos Golos",
            ["Finalização", "Concedidos"],
            "Altura dos Golos",
        ),
        (
            "Análise de Golos",
            ["Marcados", "Sofridos"],
            "Momento dos Golos",
        ),
        (
            "Análise dos Golos",
            ["Golos Marcados", "Golos Sofridos"],
            "Minutos dos Golos",
        ),
    ] {
        let out = run(
            fixture_with(outer, Some("Golos"), headings, chart),
            "stable",
        )
        .unwrap();
        assert_eq!(out["scope"], "visible_goal_timing_panels");
        assert_eq!(out["analysis_tab"], outer);
        assert_eq!(out["analysis_subtab"], "Golos");
        assert_eq!(out["sections"], json!({}));
        assert_eq!(
            out["analysis_goal_timing_panels"],
            json!([panel(headings[0], COUNTS[0]), panel(headings[1], COUNTS[1])])
        );
        let missing = out["not_rendered"].as_array().unwrap();
        assert_eq!(missing.len(), 8);
        assert!(missing.contains(&json!("goals_for")) && missing.contains(&json!("goals_against")));
        assert!(!out.to_string().contains("999"));
        assert!(!out.to_string().contains("888"));
        assert!(!out.to_string().contains("Portal view"));
    }
    labels::testing::set(&[]);
}

#[test]
fn goals_timing_keeps_heading_ownership_when_physical_panels_swap() {
    labels::testing::set(&[]);
    let mut ns = fixture();
    for (path, label) in [("0", "Conceding"), ("1", "Scoring")] {
        by_path(&mut ns, &format!("{P}/{path}/0/0/0"))["text"] = json!(label);
    }
    let out = run(ns, "stable").unwrap();
    assert_eq!(
        out["analysis_goal_timing_panels"],
        json!([panel("Scoring", COUNTS[1]), panel("Conceding", COUNTS[0])])
    );

    let mut pt_ns = pt_fixture();
    for (path, label) in [("0", "Concedidos"), ("1", "Finalização")] {
        by_path(&mut pt_ns, &format!("{P}/{path}/0/0/0"))["text"] = json!(label);
    }
    let pt_out = run(pt_ns, "stable").unwrap();
    assert_eq!(
        pt_out["analysis_goal_timing_panels"],
        json!([
            panel("Finalização", COUNTS[1]),
            panel("Concedidos", COUNTS[0])
        ])
    );
}

#[test]
fn goals_timing_fails_closed_for_wrong_or_ambiguous_selection() {
    labels::testing::set(&[]);
    for (name, field, bad) in [
        ("navigation-tab-default-default", "classes", json!([])),
        (
            "navigation-tab-title-text",
            "text",
            json!("Análise dos Golos"),
        ),
        ("navigation-tab-title-text", "text", json!("Goals Analysis")),
        (BUTTON, "classes", json!(["buttongroup__button--inactive"])),
        (BUTTON, "type", json!("VisualElement")),
        (BUTTON, "enabled", json!(false)),
        (
            BUTTON,
            "ancestors",
            json!(["TabButtons", GOAL, "GoalAnalysis-Content"]),
        ),
        (
            "AssistsButton",
            "classes",
            json!(["buttongroup__button--active"]),
        ),
        (SECTION, "shown", json!(false)),
        (SECTION, "path", json!(format!("{BASE}/1/1"))),
        ("GoalAnalysis-Content", "path", json!("0/7/8")),
    ] {
        let mut ns = fixture();
        by_name(&mut ns, name)[field] = bad;
        assert_eq!(
            run(ns, "stable").unwrap_err().code,
            Code::PreconditionFailed,
            "{name}/{field}"
        );
    }
    for other in ["AssistsSection", "PositionSection", "GoalsSection"] {
        let mut ns = fixture();
        ns.push(el(
            &format!("{BASE}/1/9"),
            other,
            "VisualElement",
            None,
            &["TabsContent", GOAL, "GoalAnalysis-Content"],
        ));
        assert_eq!(
            run(ns, "stable").unwrap_err().code,
            Code::PreconditionFailed,
            "{other}"
        );
    }
}

#[test]
fn goals_timing_rejects_bad_headings_wrong_pair_owners_and_noninteger_counts() {
    labels::testing::set(&[]);
    let row = first_row();
    for (path, field, bad) in [
        (format!("{P}/0/0/0/0"), "text", json!("Conceding")),
        (format!("{P}/1/0/0/0"), "text", json!("Goals")),
        (format!("{P}/0/0/0/2"), "type", json!("VisualElement")),
        (format!("{P}/0/0/0/2/0/2/0"), "text", json!("Goal Types")),
        (format!("{row}/1/0"), "text", json!("16-30")),
        (
            format!("{row}/1/0"),
            "ancestors",
            json!(["Frame", "GoalTimes", TEMPLATE, SECTION]),
        ),
        (format!("{row}/0/0/0/0/0/0"), "shown", json!(false)),
        (
            format!("{row}/0/0/0/0/0/0"),
            "path",
            json!(format!("{row}/0/0/0/0/0/1")),
        ),
        (format!("{row}/0/0/0/0/0/0"), "text", json!("-")),
        (format!("{row}/0/0/0/0/0/0"), "text", json!("+1")),
        (format!("{row}/0/0/0/0/0/0"), "text", json!("4294967296")),
        (
            format!("{row}/0/0/0/0/0/0"),
            "ancestors",
            json!(["Frame", "ZonesFrame", TEMPLATE, SECTION]),
        ),
    ] {
        let mut ns = fixture();
        by_path(&mut ns, &path)[field] = bad;
        assert_eq!(
            run(ns, "stable").unwrap_err().code,
            Code::PreconditionFailed,
            "{path}/{field}"
        );
    }
    let mut conflicting = fixture();
    conflicting.push(el(
        &format!("{P}/0/0/0/1"),
        "text",
        "SIText",
        Some("Conceding"),
        &OWNER_CHAIN,
    ));
    assert_eq!(
        run(conflicting, "stable").unwrap_err().code,
        Code::PreconditionFailed
    );
    let mut ns = fixture();
    ns.push(el(
        &format!("{row}/2"),
        "text",
        "SIText",
        Some("2"),
        &ROW_CHAIN,
    ));
    assert_eq!(
        run(ns, "stable").unwrap_err().code,
        Code::PreconditionFailed
    );
}

#[test]
fn goals_timing_pt_rejects_mixed_locales_mismatched_headings_and_bad_charts() {
    labels::testing::set(&[]);
    labels::testing::translate("goals", "Golos");
    for (label, ns) in [
        (
            "pt_tab_with_en_subtab",
            fixture_with(
                "Análise dos Golos",
                Some("Goals"),
                ["Finalização", "Concedidos"],
                "Altura dos Golos",
            ),
        ),
        (
            "en_tab_with_pt_subtab",
            fixture_with(
                "Goal Analysis",
                Some("Golos"),
                ["Scoring", "Conceding"],
                "Goal Times",
            ),
        ),
        (
            "pt_tab_with_en_headings",
            fixture_with(
                "Análise dos Golos",
                Some("Golos"),
                ["Scoring", "Conceding"],
                "Altura dos Golos",
            ),
        ),
        (
            "pt_tab_with_mixed_heading_pair",
            fixture_with(
                "Análise dos Golos",
                Some("Golos"),
                ["Finalização", "Sofridos"],
                "Altura dos Golos",
            ),
        ),
        (
            "pt_tab_with_duplicate_headings",
            fixture_with(
                "Análise dos Golos",
                Some("Golos"),
                ["Concedidos", "Concedidos"],
                "Altura dos Golos",
            ),
        ),
        (
            "pt_tab_with_en_chart_title",
            fixture_with(
                "Análise dos Golos",
                Some("Golos"),
                ["Finalização", "Concedidos"],
                "Goal Times",
            ),
        ),
        (
            "pt_tab_with_types_chart_title",
            fixture_with(
                "Análise dos Golos",
                Some("Golos"),
                ["Finalização", "Concedidos"],
                "Tipos de Golos",
            ),
        ),
        (
            "en_tab_with_pt_chart_title",
            fixture_with(
                "Goal Analysis",
                Some("Goals"),
                ["Scoring", "Conceding"],
                "Altura dos Golos",
            ),
        ),
    ] {
        assert_eq!(
            run(ns, "stable").unwrap_err().code,
            Code::PreconditionFailed,
            "{label}"
        );
    }

    let mut disagreed_charts = pt_fixture();
    by_path(&mut disagreed_charts, &format!("{P}/1/0/0/2/0/2/0"))["text"] =
        json!("Momento dos Golos");
    assert_eq!(
        run(disagreed_charts, "stable").unwrap_err().code,
        Code::PreconditionFailed
    );
    labels::testing::set(&[]);
}

#[test]
fn goals_timing_fails_closed_when_readback_changes_or_is_truncated() {
    labels::testing::set(&[]);
    for mode in ["selection_drift", "pane_drift", "value_drift", "partial"] {
        let error = run(fixture(), mode).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed, "en/{mode}");
        let pt_error = run(pt_fixture(), mode).unwrap_err();
        assert_eq!(pt_error.code, Code::PreconditionFailed, "pt/{mode}");
    }
}
