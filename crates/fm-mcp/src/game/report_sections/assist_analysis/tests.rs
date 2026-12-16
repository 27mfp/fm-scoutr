use super::*;
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake,
    },
    reply::Code,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const PANE: &str = "0/2";
const ASSISTS: &str = "0/2/0/1/1";
const F0: &str = "0/2/0/1/1/0/0/0";
const F1: &str = "0/2/0/1/1/1/0/0";
const S0: &str = "0/2/0/1/1/0/0/0/2/0/0";
const S1: &str = "0/2/0/1/1/1/0/0/1/1/0";
const FIRST_ROW: &str = "0/2/0/1/1/0/0/0/2/0/0/0/0/1/1/0/0/0/0/0/0/0/0";
const COUNTS: [[u32; 7]; 2] = [[1, 0, 3, 8, 2, 2, 1], [1, 0, 8, 12, 0, 4, 2]];

// Santa Clara, Goal Analysis → Assists. These are the rendered type counts, not
// totals from the unlabelled map or the denominators mentioned in the prose.
const EN_COUNTS: [[u32; 7]; 2] = [[0, 0, 8, 3, 0, 0, 2], [1, 0, 9, 2, 0, 1, 2]];
const EN_TYPES: [&str; 7] = [
    "Corner",
    "Free Kick",
    "Short Pass",
    "Cross",
    "Throw-In",
    "Long Ball",
    "Opposition Mistake",
];
const EN_SUMMARIES: [[&str; 2]; 2] = [
    [
        "8 of a total of 19 assists in the last 19 matches have come from just outside the penalty area.",
        "8 of a total of 19 assists in the last 19 matches have come from short passes.",
    ],
    [
        "9 of the 22 assists conceded in the last 20 matches have come from just outside the area.",
        "A notable 9 of the 22 assists conceded in the last 20 matches have come from short passes.",
    ],
];

fn node(path: &str, name: &str, anc: &[&str]) -> Value {
    fake::element(path, Some(name), "VisualElement", None, anc)
}
fn cell(path: &str, name: &str, message: &str, anc: &[&str]) -> Value {
    fake::element(path, Some(name), "SIText", Some(message), anc)
}
fn tab(path: &str, owner: &str, title: &str, active: bool, out: &mut Vec<Value>) {
    let anc = [owner, "TabButtons", "TeamReport"];
    let mut button = node(path, "navigation-tab-default-default", &anc);
    if active {
        button["classes"] = json!(["navigation-tab-default-default--active-true"]);
    }
    out.push(button);
    out.push(cell(
        &format!("{path}/0"),
        "navigation-tab-title-text",
        title,
        &anc,
    ));
}
fn fixture() -> Vec<Value> {
    captured(false)
}

fn captured(english: bool) -> Vec<Value> {
    let (title, headings, types_title, types, counts, summary_title, areas) = if english {
        (
            "Goal Analysis",
            ["Scoring", "Conceding"],
            "Assist Types",
            EN_TYPES,
            EN_COUNTS,
            "Summary",
            "Assist Areas",
        )
    } else {
        (
            "Análise dos Golos",
            PT.headings,
            "Tipos de Assistência",
            PT.labels,
            COUNTS,
            "Resumo",
            "Áreas de Assistências",
        )
    };
    let mut nodes = vec![
        node("0", "TeamReportSite", &[]),
        node(PANE, OUTER_CONTENT, &[]),
        node(ASSISTS, SECTION, &["TabsContent", OUTER, OUTER_CONTENT]),
        cell(
            "1/0",
            "text",
            "Unrelated PortalScreen data",
            &["PortalScreen"],
        ),
    ];
    tab("0/1/0", OUTER, title, true, &mut nodes);
    tab(
        "0/1/1",
        "Overview",
        if english { "Overview" } else { "Visão geral" },
        false,
        &mut nodes,
    );
    for (i, (frame, template)) in [(F0, S0), (F1, S1)].iter().enumerate() {
        let right = format!("{template}/0/0/1");
        let bottom = format!("{template}/2");
        let summary_list = format!("{bottom}/1");
        nodes.extend([
            node(frame, SIDE, &[SECTION]),
            cell(
                &format!("{frame}/0"),
                "HeaderText",
                headings[i],
                &[SIDE, SECTION],
            ),
            node(
                &right,
                "RightFrame",
                &["TopFrame", "AssistsTemplate", SIDE, SECTION],
            ),
            cell(
                &format!("{right}/0"),
                "AssistTypesText",
                types_title,
                &["RightFrame", SIDE, SECTION],
            ),
            node(&bottom, "BottomFrame", &["AssistsTemplate", SIDE, SECTION]),
            cell(
                &format!("{bottom}/0"),
                "SummaryText",
                summary_title,
                &["BottomFrame", SIDE, SECTION],
            ),
            node(
                &summary_list,
                "SummaryListFrame",
                &["BottomFrame", SIDE, SECTION],
            ),
            cell(
                &format!("{template}/0/0/0/0"),
                "AssistAreastext",
                areas,
                &["LeftFrame", "TopFrame", "AssistsTemplate", SIDE, SECTION],
            ),
            cell(
                &format!("{template}/0/0/0/1/5"),
                "text",
                "4333",
                &["Frame", "ZonesFrame", "LeftFrame", SIDE, SECTION],
            ),
        ]);
        for (row, (name, count)) in types.iter().zip(counts[i]).enumerate() {
            let frame = format!("{right}/1/0/0/0/{row}/0/0/0/0");
            let scope = [
                "Frame",
                "View",
                "RightFrame",
                "TopFrame",
                "AssistsTemplate",
                SIDE,
                SECTION,
            ];
            nodes.push(node(&frame, "Frame", &scope[1..]));
            nodes.push(cell(&format!("{frame}/0"), "text", name, &scope));
            nodes.push(cell(
                &format!("{frame}/1"),
                "text",
                &count.to_string(),
                &scope,
            ));
        }
        let summaries = if english {
            &EN_SUMMARIES[i][..]
        } else if i == 0 {
            &[
                "<color=#FFAABB><link=0>Resumo</link></color> visível.",
                "Outra frase visível.",
            ][..]
        } else {
            &["Frase do outro painel."][..]
        };
        for (j, message) in summaries.iter().enumerate() {
            let sf = format!("{summary_list}/0/0/0/0/{j}/0/0/0");
            nodes.push(node(
                &sf,
                "AssistSummaryFrame",
                &["View", "SummaryListFrame", "BottomFrame", SIDE, SECTION],
            ));
            nodes.push(cell(
                &format!("{sf}/1"),
                "text",
                message,
                &[
                    "AssistSummaryFrame",
                    "View",
                    "SummaryListFrame",
                    "BottomFrame",
                    SIDE,
                    SECTION,
                ],
            ));
        }
    }
    nodes
}
fn element<'a>(nodes: &'a mut [Value], path: &str) -> &'a mut Value {
    nodes
        .iter_mut()
        .find(|n| n["path"] == path)
        .expect("fixture path")
}

#[derive(Clone, Copy)]
enum Second {
    Stable,
    Truncated,
    Changed,
}
fn run(mut nodes: Vec<Value>, later: Second, allow_legacy: bool) -> R<Value> {
    // Bridge message order is intentionally unrelated to physical ownership.
    nodes.reverse();
    let seen = Arc::new(AtomicUsize::new(0));
    let snapshots = Arc::clone(&seen);
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let mut reply = fake::find(&nodes, &q);
                if q["type"] == "SIText" && q["under"] == "0" && !allow_legacy {
                    panic!("unexpected globally scoped report text read");
                }
                if q["type"] == "SIText"
                    && q["under"] == ASSISTS
                    && snapshots.fetch_add(1, Ordering::SeqCst) != 0
                {
                    match later {
                        Second::Stable => {}
                        Second::Truncated => reply["complete"] = json!(false),
                        Second::Changed => {
                            element(
                                reply["matches"].as_array_mut().expect("matches"),
                                &format!("{FIRST_ROW}/1"),
                            )["text"] = json!("2")
                        }
                    }
                }
                reply
            }
            op => panic!("read-only selected Assist. panel unexpectedly dispatched {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute("game_opponent_report_read", &json!({}));
    if !allow_legacy && (result.is_ok() || !matches!(later, Second::Stable)) {
        assert_eq!(seen.load(Ordering::SeqCst), 2);
    }
    result
}

#[test]
fn captured_pt_assists_keep_literal_headings_and_own_counts_without_navigation() {
    let result = run(fixture(), Second::Stable, false).unwrap();
    assert_eq!(result["scope"], "visible_assist_type_panels");
    assert_eq!(result["analysis_tab"], "Análise dos Golos");
    assert_eq!(result["sections"], json!({}));
    let panels = result["analysis_assist_panels"].as_array().unwrap();
    assert_eq!(panels.len(), 2);
    for (i, section) in panels.iter().enumerate() {
        assert_eq!(section["heading"], PT.headings[i]);
        let expected: Vec<_> = PT
            .labels
            .iter()
            .zip(COUNTS[i])
            .map(|(label, count)| json!({"label":label,"count":count}))
            .collect();
        assert_eq!(section["types"], json!(expected));
    }
    assert_eq!(
        panels[0]["summary"],
        json!(["Resumo visível.", "Outra frase visível."])
    );
    assert_eq!(panels[1]["summary"], json!(["Frase do outro painel."]));
    assert!(!result.to_string().contains("4333"));
    assert!(!result.to_string().contains("Unrelated PortalScreen data"));
}

#[test]
fn captured_en_assists_keep_literal_headings_and_own_counts_without_navigation() {
    let result = run(captured(true), Second::Stable, false).unwrap();
    assert_eq!(result["scope"], "visible_assist_type_panels");
    assert_eq!(result["analysis_tab"], "Goal Analysis");
    assert_eq!(result["sections"], json!({}));
    let panels = result["analysis_assist_panels"].as_array().unwrap();
    assert_eq!(panels.len(), 2);
    for (i, panel) in panels.iter().enumerate() {
        let types = EN_TYPES
            .into_iter()
            .zip(EN_COUNTS[i])
            .map(|(label, count)| json!({"label":label,"count":count}))
            .collect::<Vec<_>>();
        assert_eq!(
            *panel,
            json!({
                "heading":(["Scoring","Conceding"][i]),
                "types":types,
                "summary":EN_SUMMARIES[i]
            })
        );
    }
    assert!(!result.to_string().contains("4333"));
    assert!(!result.to_string().contains("Unrelated PortalScreen data"));
}

#[test]
fn en_assists_refuse_mixed_or_unknown_labels_extra_rows_and_unstable_data() {
    for (path, bad) in [
        ("0/1/0/0".to_owned(), "Goals Analysis"),
        ("0/1/0/0".to_owned(), "Análise dos Golos"),
        (format!("{F0}/0"), "Finalização"),
        (format!("{F1}/0"), "Scoring"),
        (format!("{S0}/0/0/1/0"), "Tipos de Assistência"),
        (format!("{S1}/0/0/0/0"), "Áreas de Assistências"),
        (format!("{S1}/2/0"), "Resumo"),
        (format!("{FIRST_ROW}/0"), "Canto"),
        (format!("{FIRST_ROW}/1"), "-1"),
    ] {
        let mut nodes = captured(true);
        element(&mut nodes, &path)["text"] = json!(bad);
        assert_eq!(
            run(nodes, Second::Stable, false).unwrap_err().code,
            Code::PreconditionFailed,
            "{path}: {bad}"
        );
    }
    let mut extra = captured(true);
    extra.push(cell(
        &format!("{FIRST_ROW}/2"),
        "text",
        "Canto",
        &["Frame", "RightFrame", SIDE, SECTION],
    ));
    assert_eq!(
        run(extra, Second::Stable, false).unwrap_err().code,
        Code::PreconditionFailed
    );
    for later in [Second::Truncated, Second::Changed] {
        assert_eq!(
            run(captured(true), later, false).unwrap_err().code,
            Code::PreconditionFailed
        );
    }
}

#[test]
fn assists_reject_duplicate_side_or_misplaced_malformed_type_data_without_navigation() {
    for case in 0..5 {
        let mut nodes = fixture();
        match case {
            0 => element(&mut nodes, &format!("{F1}/0"))["text"] = json!(PT.headings[0]),
            1 => nodes.push(node(&format!("{ASSISTS}/2"), SIDE, &[SECTION])),
            2 => {
                element(&mut nodes, &format!("{FIRST_ROW}/1"))["path"] =
                    json!(format!("{FIRST_ROW}/2"))
            }
            3 => element(&mut nodes, &format!("{FIRST_ROW}/1"))["text"] = json!("—"),
            _ => element(&mut nodes, FIRST_ROW)["name"] = json!("NotAFrame"),
        }
        assert_eq!(
            run(nodes, Second::Stable, false).unwrap_err().code,
            Code::PreconditionFailed,
            "{case}"
        );
    }
}

#[test]
fn assists_reject_ambiguous_pane_partial_or_changed_capture_without_navigation() {
    let mut panes = fixture();
    panes.push(node("0/2/1", "GoalsSection", &[OUTER, OUTER_CONTENT]));
    assert_eq!(
        run(panes, Second::Stable, false).unwrap_err().code,
        Code::PreconditionFailed
    );
    for later in [Second::Truncated, Second::Changed] {
        assert_eq!(
            run(fixture(), later, false).unwrap_err().code,
            Code::PreconditionFailed
        );
    }
}

#[test]
fn assists_reject_mismatched_locale_and_refuse_text_when_assists_is_hidden() {
    let mut wrong = fixture();
    element(&mut wrong, "0/1/0/0")["text"] = json!("Goal Analysis");
    assert_eq!(
        run(wrong, Second::Stable, false).unwrap_err().code,
        Code::PreconditionFailed
    );
    let mut hidden = fixture();
    element(&mut hidden, ASSISTS)["shown"] = json!(false);
    assert_eq!(
        run(hidden, Second::Stable, true).unwrap_err().code,
        Code::PreconditionFailed
    );
}

#[test]
fn assists_keep_existing_goal_section_read_when_assists_is_not_rendered() {
    let mut nodes = fixture();
    element(&mut nodes, ASSISTS)["shown"] = json!(false);
    nodes.push(cell("0/2/1/0", "Value", "3", &["GoalAnalysisConceding"]));
    let result = run(nodes, Second::Stable, true).unwrap();
    assert_eq!(result["scope"], "visible_report_only");
    assert_eq!(
        result["sections"]["goals_against"][0]["cells"][0]["value"],
        "3"
    );
    assert!(result["analysis_assist_panels"].is_null());
}

#[test]
fn assists_are_allowed_without_summaries_only_when_summary_is_not_rendered() {
    let mut nodes = fixture();
    nodes.retain(|n| {
        !n["path"].as_str().is_some_and(|p| {
            [&format!("{S0}/2"), &format!("{S1}/2")]
                .iter()
                .any(|b| p == *b || p.starts_with(&format!("{b}/")))
        })
    });
    let result = run(nodes, Second::Stable, false).unwrap();
    for panel in result["analysis_assist_panels"].as_array().unwrap() {
        assert_eq!(panel["summary"], json!([]));
        assert_eq!(panel["types"].as_array().unwrap().len(), 7);
    }

    let mut malformed = fixture();
    malformed.push(cell(
        &format!("{S0}/2/1/5/1"),
        "text",
        "Unowned summary prose",
        &[
            "AssistSummaryFrame",
            "SummaryListFrame",
            "BottomFrame",
            SIDE,
            SECTION,
        ],
    ));
    assert_eq!(
        run(malformed, Second::Stable, false).unwrap_err().code,
        Code::PreconditionFailed
    );
}

#[test]
fn goal_analysis_becoming_active_during_generic_read_is_not_navigated_away() {
    let mut nodes = fixture();
    nodes.retain(|n| !n["path"].as_str().is_some_and(|p| p.starts_with(PANE)));
    element(&mut nodes, "0/1/0")["classes"] = json!([]);
    // No initially confirmed report tab: exercise the generic read. A proven
    // Overview without its body now refuses before this read begins.
    element(&mut nodes, "0/1/1")["classes"] = json!([]);
    tab(
        "0/1/2",
        "FormationAnalysis",
        "Análise da Formação",
        false,
        &mut nodes,
    );
    let transitioned = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let read_generic_body = transitioned.clone();
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                if q["type"] == "SIText" && q["under"] == "0" {
                    transitioned.store(true, Ordering::SeqCst);
                }
                let mut visible = nodes.clone();
                if transitioned.load(Ordering::SeqCst) {
                    element(&mut visible, "0/1/0")["classes"] =
                        json!(["navigation-tab-default-default--active-true"]);
                    element(&mut visible, "0/1/1")["classes"] = json!([]);
                }
                fake::find(&visible, &q)
            }
            op => panic!("late Goal Analysis selection was navigated away: {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let error = engine::execute("game_opponent_report_read", &json!({})).unwrap_err();
    assert!(read_generic_body.load(Ordering::SeqCst));
    assert_eq!(error.code, Code::PreconditionFailed);
    assert!(error.message.contains("Goal Analysis is selected"));
}
