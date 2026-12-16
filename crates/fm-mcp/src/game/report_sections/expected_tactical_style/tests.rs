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

const BODY: &str = "0/2";
const CARD: &str = "0/2/0";
const CONTROL: &str = "0/2/0/0/2";
const STYLE_ID: &str = "ExpectedTacticalStyle";
const OTHER: &str = "0/2/0/0/1";
const PANE: &str = "0/2/0/1/2";
const TITLE: &str = "Estilo Táctico Esperado";
const ACTIVE: &str = "buttongroup__button--active";
const RAW: [(&str, &str); 12] = [
    ("/0/0/0/0/0/1/0/0/0/0/0", "Controlo da Posse de Bola"),
    (
        "/0/0/0/0/0/1/0/0/0/0/1",
        "Uma táctica focada em reter a posse de bola e fazer pressão alta, por forma a recuperar o esférico. Neste estilo de jogo a equipa procura iniciar as jogadas a partir da defesa, criando oportunidades através de passes curtos e um jogo paciente.",
    ),
    ("/0/0/0/0/0/1/0/0/0/0/3/0/1", "CPB - Com posse de bola"),
    (
        "/0/0/0/0/0/1/0/0/0/0/3/1/0/0/0/0/0/0/0/1",
        "Passes mais curtos",
    ),
    (
        "/0/0/0/0/0/1/0/0/0/0/3/1/0/0/0/1/0/0/0/1",
        "Sair da pressão",
    ),
    (
        "/0/0/0/0/0/1/0/0/0/0/3/1/0/0/0/2/0/0/0/1",
        "Levar a Bola até à Área",
    ),
    ("/0/0/0/0/0/1/0/0/0/0/3/1/0/0/0/3/0/0/0/1", "Normal"),
    ("/0/0/0/0/0/1/0/0/0/0/3/2/1", "SPB - Sem posse de bola"),
    (
        "/0/0/0/0/0/1/0/0/0/0/3/3/0/0/0/0/0/0/0/1",
        "Linha Defensiva Mais Alta",
    ),
    (
        "/0/0/0/0/0/1/0/0/0/0/3/3/0/0/0/1/0/0/0/1",
        "Pressionar Alto",
    ),
    (
        "/0/0/0/0/0/1/0/0/0/0/3/3/0/0/0/2/0/0/0/1",
        "Fazer pressão com mais frequência",
    ),
    (
        "/0/0/0/0/0/1/0/0/0/0/3/3/0/0/0/3/0/0/0/1",
        "Evitar distribuição curta do GR",
    ),
];

// Santa Clara, EN: the captured relative leaf paths and owners match RAW.
const EN: [&str; 12] = [
    "Control Possession",
    "A tactic that focuses on retaining possession and pressing high to win the ball back. Looks to play out of defence and create chances through patient, short-passing build-up play.",
    "IP - In Possession",
    "Shorter Passing",
    "Play Through Press",
    "Work Ball Into Box",
    "Standard",
    "OOP - Out of Possession",
    "Higher Defensive Line",
    "High Press",
    "Trigger Press More Often",
    "Prevent Short GK Distribution",
];

fn node(path: &str, name: &str, anc: &[&str]) -> Value {
    fake::element(path, Some(name), "VisualElement", None, anc)
}
fn cell(path: &str, name: &str, text: &str, anc: &[&str]) -> Value {
    fake::element(path, Some(name), "SIText", Some(text), anc)
}
fn mark(n: &mut Value) {
    n["classes"] = json!([ACTIVE]);
}
fn fixture() -> Vec<Value> {
    let outer: &[&str] = &[OUTER, "TabButtons", "TeamReport"];
    let subtabs: &[&str] = &[
        "TabButtons",
        "TeamReportFormationAnalysis",
        "FormationAnalysis-Content",
    ];
    let mut tab = node("0/1/0", "navigation-tab-default-default", outer);
    mark(&mut tab);
    let mut control = node(CONTROL, STYLE_ID, subtabs);
    mark(&mut control);
    let mut nodes = vec![
        node("0", "TeamReportSite", &[]),
        tab,
        cell(
            "0/1/0/0",
            "navigation-tab-title-text",
            "Análise da Formação",
            outer,
        ),
        node(BODY, "FormationAnalysis-Content", &[]),
        node(
            CARD,
            "TeamReportFormationAnalysis",
            &["FormationAnalysis-Content"],
        ),
        node("0/2/0/0/0", "ExpectedFormation", subtabs),
        node(OTHER, "ExpectedTactic", subtabs),
        control,
        cell(
            &format!("{CONTROL}/0"),
            "text",
            TITLE,
            &[STYLE_ID, "TabButtons", "TeamReportFormationAnalysis"],
        ),
        fake::element(
            PANE,
            Some(expected_tactics::STYLE_PANE),
            "BindableVariableSizedGridElement",
            None,
            &[
                STYLE_ID,
                "TabsContent",
                "TeamReportFormationAnalysis",
                "FormationAnalysis-Content",
            ],
        ),
        cell(
            "0/2/0/1/0/0",
            "text",
            "Unrelated historical formation",
            &["ExpectedFormation"],
        ),
    ];
    for (i, (relative, text)) in RAW.into_iter().enumerate() {
        let list = (3..=6).contains(&i) || (8..=11).contains(&i);
        let scope = if list {
            &[
                "Frame",
                "View",
                "unity-content-container",
                expected_tactics::STYLE_PANE,
            ][..]
        } else {
            &["Frame", expected_tactics::STYLE_PANE][..]
        };
        nodes.push(cell(&format!("{PANE}{relative}"), "text", text, scope));
    }
    nodes
}
fn english() -> Vec<Value> {
    let mut nodes = fixture();
    element(&mut nodes, "0/1/0/0")["text"] = json!("Formation Analysis");
    element(&mut nodes, &format!("{CONTROL}/0"))["text"] = json!("Expected Tactical Style");
    for (i, text) in EN.into_iter().enumerate() {
        element(&mut nodes, &path(i))["text"] = json!(text);
    }
    nodes
}

fn element<'a>(nodes: &'a mut [Value], path: &str) -> &'a mut Value {
    nodes
        .iter_mut()
        .find(|n| n["path"] == path)
        .expect("fixture path")
}
fn path(i: usize) -> String {
    format!("{PANE}{}", RAW[i].0)
}

#[derive(Clone, Copy)]
enum Second {
    Stable,
    Truncated,
    Changed,
    Reselected,
}
fn run(mut nodes: Vec<Value>, later: Second) -> R<Value> {
    nodes.reverse();
    let seen = Arc::new(AtomicUsize::new(0));
    let snapshots = Arc::clone(&seen);
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" => {
                let mut reply = fake::find(&nodes, &q);
                if q["type"] == "SIText" && q["under"] == "0" {
                    panic!("unscoped style text read");
                }
                if q["type"] == "StreamedTable" {
                    panic!("unexpected fallback to historical tables");
                }
                if q["type"] == "SIText"
                    && q["under"] == PANE
                    && snapshots.fetch_add(1, Ordering::SeqCst) != 0
                {
                    match later {
                        Second::Stable | Second::Reselected => {}
                        Second::Truncated => reply["complete"] = json!(false),
                        Second::Changed => {
                            element(reply["matches"].as_array_mut().expect("matches"), &path(3))["text"] =
                                json!("Outro")
                        }
                    }
                }
                if matches!(later, Second::Reselected) && snapshots.load(Ordering::SeqCst) > 0 {
                    for marker in reply["matches"].as_array_mut().expect("matches") {
                        if marker["path"] == CONTROL {
                            marker["classes"] = json!([]);
                        }
                        if marker["path"] == OTHER {
                            mark(marker);
                        }
                    }
                }
                reply
            }
            op => panic!("read-only selected style unexpectedly dispatched {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute("game_opponent_report_read", &json!({}));
    if result.is_ok() || matches!(later, Second::Truncated | Second::Changed) {
        assert_eq!(seen.load(Ordering::SeqCst), 2);
    }
    result
}

#[test]
fn captured_pt_expected_style_preserves_exact_name_prose_and_independent_headed_lists() {
    let result = run(fixture(), Second::Stable).unwrap();
    assert_eq!(result["scope"], "visible_expected_tactical_style");
    assert_eq!(result["analysis_tab"], "Análise da Formação");
    assert_eq!(result["analysis_subtab"], TITLE);
    assert_eq!(result["sections"], json!({}));
    let style = &result["analysis_expected_tactical_style"];
    assert_eq!(style["style"], RAW[0].1);
    assert_eq!(style["description"], RAW[1].1);
    assert_eq!(
        style["instruction_groups"],
        json!([
            {"heading":IP,"instructions":[RAW[3].1,RAW[4].1,RAW[5].1,RAW[6].1]},
            {"heading":OOP,"instructions":[RAW[8].1,RAW[9].1,RAW[10].1,RAW[11].1]},
        ])
    );
    assert!(result["analysis_expected_tactic"].is_null());
    assert!(result["analysis_formation_tables"].is_null());
    assert!(
        !result
            .to_string()
            .contains("Unrelated historical formation")
    );
}

#[test]
fn expected_style_refuses_incomplete_crosswired_or_changed_phase_layout() {
    for case in 0..5 {
        let mut nodes = fixture();
        match case {
            0 => element(&mut nodes, &path(3))["shown"] = json!(false),
            1 => element(&mut nodes, &path(2))["text"] = json!(OOP),
            2 => {
                element(&mut nodes, &path(3))["path"] =
                    json!(format!("{PANE}{INFO}/3/3/0/0/0/4/0/0/0/1"))
            }
            3 => {
                element(&mut nodes, &path(8))["ancestors"] =
                    json!(["Frame", expected_tactics::STYLE_PANE])
            }
            _ => nodes.push(cell(
                &format!("{PANE}{INFO}/4"),
                "text",
                "Extra",
                &["Frame", expected_tactics::STYLE_PANE],
            )),
        }
        assert_eq!(
            run(nodes, Second::Stable).unwrap_err().code,
            Code::PreconditionFailed,
            "{case}"
        );
    }
}

#[test]
fn expected_style_refuses_competing_tactics_empty_owner_inexact_locale_and_stale_selection() {
    for case in 0..5 {
        let mut nodes = fixture();
        match case {
            0 => mark(element(&mut nodes, OTHER)),
            1 => element(&mut nodes, PANE)["shown"] = json!(false),
            2 => {
                element(&mut nodes, &format!("{CONTROL}/0"))["text"] =
                    json!("Expected Tactical Style")
            }
            3 => element(&mut nodes, CONTROL)["classes"] = json!([]),
            _ => nodes.push(node(
                "0/2/0/1/1",
                "TeamReportExpectedTactics",
                &[
                    "ExpectedTactic",
                    "TabsContent",
                    "TeamReportFormationAnalysis",
                    "FormationAnalysis-Content",
                ],
            )),
        }
        assert_eq!(
            run(nodes, Second::Stable).unwrap_err().code,
            Code::PreconditionFailed,
            "{case}"
        );
    }
}

#[test]
fn expected_style_refuses_truncated_changed_or_reselected_snapshots() {
    for later in [Second::Truncated, Second::Changed, Second::Reselected] {
        assert_eq!(
            run(fixture(), later).unwrap_err().code,
            Code::PreconditionFailed
        );
    }
}

#[test]
fn captured_en_expected_style_preserves_exact_name_prose_and_independent_headed_lists() {
    let result = run(english(), Second::Stable).unwrap();
    assert_eq!(result["scope"], "visible_expected_tactical_style");
    assert_eq!(result["analysis_tab"], "Formation Analysis");
    assert_eq!(result["analysis_subtab"], "Expected Tactical Style");
    assert_eq!(result["sections"], json!({}));
    assert_eq!(
        result["analysis_expected_tactical_style"],
        json!({
            "style":EN[0],
            "description":EN[1],
            "instruction_groups":[
                {"heading":EN[2],"instructions":&EN[3..7]},
                {"heading":EN[7],"instructions":&EN[8..12]},
            ],
        })
    );
    assert!(result["analysis_expected_tactic"].is_null());
    assert!(result["analysis_formation_tables"].is_null());
}

#[test]
fn expected_style_rejects_mixed_locale_ambiguous_or_unowned_rows() {
    for case in 0..12 {
        let mut nodes = english();
        match case {
            0 => element(&mut nodes, "0/1/0/0")["text"] = json!("Análise da Formação"),
            1 => element(&mut nodes, &format!("{CONTROL}/0"))["text"] = json!(TITLE),
            2 => element(&mut nodes, &path(2))["text"] = json!(RAW[2].1),
            3 => element(&mut nodes, &path(7))["text"] = json!(RAW[7].1),
            4 => element(&mut nodes, &path(5))["shown"] = json!(false),
            5 => {
                let dup = element(&mut nodes, &path(8)).clone();
                nodes.push(dup);
            }
            6 => nodes.retain(|n| !(8..12).any(|i| n["path"] == path(i))),
            7 => element(&mut nodes, &path(0))["text"] = json!(RAW[2].1),
            8 => element(&mut nodes, &path(8))["text"] = json!(EN[2]),
            9 => element(&mut nodes, &path(11))["shown"] = json!(false),
            10 => {
                let mut fifth = element(&mut nodes, &path(6)).clone();
                fifth["path"] = json!(path(6).replacen("/3/1/0/0/0/3/", "/3/1/0/0/0/4/", 1));
                nodes.push(fifth);
            }
            _ => {
                element(&mut nodes, &path(3))["ancestors"] =
                    json!(["Frame", expected_tactics::STYLE_PANE])
            }
        }
        assert_eq!(
            run(nodes, Second::Stable).unwrap_err().code,
            Code::PreconditionFailed,
            "{case}"
        );
    }
}

#[test]
fn english_expected_style_refuses_incomplete_stale_or_reselected_snapshots() {
    for later in [Second::Truncated, Second::Changed, Second::Reselected] {
        assert_eq!(
            run(english(), later).unwrap_err().code,
            Code::PreconditionFailed
        );
    }
    let mut nodes = english();
    element(&mut nodes, "0/1/0")["classes"] = json!([]);
    assert_eq!(
        run(nodes, Second::Stable).unwrap_err().code,
        Code::PreconditionFailed
    );
}
