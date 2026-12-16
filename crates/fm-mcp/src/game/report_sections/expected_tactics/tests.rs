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
const CARD_PATH: &str = "0/2/0";
const CONTROL: &str = "0/2/0/0/1";
const PANE_PATH: &str = "0/2/0/1/1";
const PITCH: &str = "0/2/0/1/1/0/0/0/0/0/0/0/0";
const NOTE: &str = "0/2/0/1/1/0/0/0/0/0/1/0";
const PLAYERS: [&str; 11] = [
    "Gunn",
    "Mosquera",
    "Surman",
    "Roberts",
    "Nouhou",
    "González",
    "LeRoux",
    "Harkes",
    "Tsakiris",
    "Madson",
    "Werner",
];
const INDEXES: [usize; 11] = [1, 2, 3, 5, 6, 8, 10, 17, 19, 21, 23];
const ACTIVE: &str = "buttongroup__button--active";
const FORMATION: &str = "4-2-3-1 MD MO Com Extremos";
const TACTICAL_NOTE: &str = "Quando jogam fora tendem a jogar numa mentalidade mais cautelosa.";

fn component(path: &str, name: &str, anc: &[&str]) -> Value {
    fake::element(path, Some(name), "VisualElement", None, anc)
}
fn cell(path: &str, name: &str, text: &str, anc: &[&str]) -> Value {
    fake::element(path, Some(name), "SIText", Some(text), anc)
}
fn marked(node: &mut Value) {
    node["classes"] = json!([ACTIVE]);
}
fn fixture() -> Vec<Value> {
    let outer_anc = [OUTER, "TabButtons", "TeamReport"];
    let mut outer = component("0/1/0", "navigation-tab-default-default", &outer_anc);
    marked(&mut outer);
    let nav_anc = ["TabButtons", CARD, OUTER_BODY];
    let mut selected = component(CONTROL, SUBTAB, &nav_anc);
    marked(&mut selected);
    let mut nodes = vec![
        component("0", "TeamReportSite", &[]),
        outer,
        cell(
            "0/1/0/0",
            "navigation-tab-title-text",
            "Análise da Formação",
            &outer_anc,
        ),
        component(BODY, OUTER_BODY, &[]),
        component(CARD_PATH, CARD, &[OUTER_BODY]),
        component("0/2/0/0/0", "ExpectedFormation", &nav_anc),
        selected,
        cell(
            "0/2/0/0/1/0",
            "text",
            TAB_TITLE,
            &[SUBTAB, "TabButtons", CARD, OUTER_BODY],
        ),
        component("0/2/0/0/2", "ExpectedTacticalStyle", &nav_anc),
        fake::element(
            PANE_PATH,
            Some(PANE),
            PANE_TYPE,
            None,
            &[SUBTAB, "TabsContent", CARD, OUTER_BODY],
        ),
        component(
            PITCH,
            FIELD,
            &[PANE, SUBTAB, "TabsContent", CARD, OUTER_BODY],
        ),
        component(
            NOTE,
            DESCRIPTION,
            &[PANE, SUBTAB, "TabsContent", CARD, OUTER_BODY],
        ),
        cell(
            &format!("{NOTE}/0"),
            "text",
            FORMATION,
            &[DESCRIPTION, PANE],
        ),
        cell(
            &format!("{NOTE}/1"),
            "text",
            TACTICAL_NOTE,
            &[DESCRIPTION, PANE],
        ),
        cell(
            &format!("{NOTE}/2/0/0/1"),
            "text",
            "Pontos Fortes",
            &[DESCRIPTION, PANE],
        ),
        cell(
            &format!("{NOTE}/2/0/0/2"),
            "text",
            "Privileged scouting teaser",
            &["StrengthWeaknessCell", DESCRIPTION, PANE],
        ),
        component(
            "0/2/0/1/0",
            "TeamReportExpectedFormation",
            &["ExpectedFormation", "TabsContent", CARD],
        ),
        cell(
            "0/2/0/1/0/0",
            "text",
            "Unrelated history 99",
            &["TeamReportExpectedFormation"],
        ),
    ];
    for (((slot, pos), person), idx) in SLOTS.into_iter().zip(PLAYERS).zip(INDEXES) {
        let path = format!("{PITCH}/{idx}");
        let stem = format!("{path}/0/0/0/0");
        nodes.push(component(&path, slot, &[FIELD, PANE]));
        let anc = ["Frame", "BindingRoot", slot, FIELD, "Frame", PANE];
        nodes.push(cell(
            &format!("{stem}/1/0"),
            "text",
            &format!(
                "<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">{person}</style></link></color>"
            ),
            &anc,
        ));
        nodes.push(cell(&format!("{stem}/2/0"), "text", pos, &anc));
    }
    nodes
}
fn element<'a>(nodes: &'a mut [Value], path: &str) -> &'a mut Value {
    nodes
        .iter_mut()
        .find(|n| n["path"] == path)
        .expect("fixture path")
}
fn field_path(idx: usize, column: usize) -> String {
    format!("{PITCH}/{idx}/0/0/0/0/{column}/0")
}

#[derive(Clone, Copy)]
enum Second {
    Stable,
    Truncated,
    Changed,
    Switched,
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
                    panic!("unexpected globally scoped report text read");
                }
                if q["type"] == "StreamedTable" {
                    panic!("unexpected fallback to historical tables");
                }
                if q["type"] == "SIText"
                    && q["under"] == PANE_PATH
                    && snapshots.fetch_add(1, Ordering::SeqCst) != 0
                {
                    match later {
                        Second::Stable | Second::Switched => {}
                        Second::Truncated => reply["complete"] = json!(false),
                        Second::Changed => {
                            element(
                                reply["matches"].as_array_mut().expect("matches"),
                                &field_path(1, 1),
                            )["text"] = json!("Outro")
                        }
                    }
                }
                if matches!(later, Second::Switched) && snapshots.load(Ordering::SeqCst) > 0 {
                    for marker in reply["matches"].as_array_mut().expect("matches") {
                        if marker["path"] == CONTROL {
                            marker["classes"] = json!([]);
                        }
                    }
                }
                reply
            }
            op => panic!("read-only selected ExpectedTactic unexpectedly dispatched {op}"),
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
fn captured_pt_expected_tactics_reads_eleven_named_slots_formation_and_note_without_navigation() {
    let result = run(fixture(), Second::Stable).unwrap();
    assert_eq!(result["scope"], "visible_expected_tactics");
    assert_eq!(result["analysis_tab"], "Análise da Formação");
    assert_eq!(result["analysis_subtab"], TAB_TITLE);
    assert_eq!(result["sections"], json!({}));
    let tactic = &result["analysis_expected_tactic"];
    let expected: Vec<_> = SLOTS
        .into_iter()
        .zip(PLAYERS)
        .map(|((slot, pos), name)| {
            json!({
                "slot":slot,"displayed_player":name,"displayed_position":pos
            })
        })
        .collect();
    assert_eq!(tactic["lineup"], json!(expected));
    assert_eq!(tactic["formation"], FORMATION);
    assert_eq!(tactic["tactical_note"], TACTICAL_NOTE);
    let output = result.to_string();
    for excluded in [
        "Pontos Fortes",
        "Privileged scouting teaser",
        "Unrelated history 99",
        "<link=",
        "player_id",
    ] {
        assert!(!output.contains(excluded));
    }
}

#[test]
fn expected_tactics_refuses_competing_subtab_unowned_body_and_inexact_locale() {
    for case in 0..5 {
        let mut nodes = fixture();
        match case {
            0 => marked(element(&mut nodes, "0/2/0/0/0")),
            1 => element(&mut nodes, CONTROL)["classes"] = json!([]),
            2 => element(&mut nodes, PANE_PATH)["shown"] = json!(false),
            3 => element(&mut nodes, PANE_PATH)["type"] = json!("UnexpectedType"),
            _ => element(&mut nodes, &format!("{CONTROL}/0"))["text"] = json!("Dados Táticos"),
        }
        assert_eq!(
            run(nodes, Second::Stable).unwrap_err().code,
            Code::PreconditionFailed,
            "{case}"
        );
    }
}

#[test]
fn expected_tactics_refuses_partial_or_crosswired_names_and_visible_positions() {
    for case in 0..7 {
        let mut nodes = fixture();
        match case {
            0 => element(&mut nodes, &field_path(23, 1))["shown"] = json!(false),
            1 => element(&mut nodes, &field_path(1, 2))["text"] = json!("D (D)"),
            2 => {
                element(&mut nodes, &field_path(1, 2))["path"] =
                    json!(format!("{PITCH}/1/0/0/3/0/2/0"))
            }
            3 => nodes.push(component(&format!("{PITCH}/24"), "GK", &[FIELD, PANE])),
            4 => element(&mut nodes, &format!("{NOTE}/0"))["text"] = json!(TACTICAL_NOTE),
            5 => element(&mut nodes, &field_path(1, 1))["text"] = json!("—"),
            _ => {
                nodes.push(component(&format!("{PITCH}/24"), "RWB", &[FIELD, PANE]));
                for (column, label) in [(1, "Jogador extra"), (2, "A (D)")] {
                    nodes.push(cell(
                        &field_path(24, column),
                        "text",
                        label,
                        &["Frame", "BindingRoot", "RWB", FIELD, PANE],
                    ));
                }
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
fn expected_tactics_refuses_changed_truncated_or_reselected_snapshots() {
    for later in [Second::Truncated, Second::Changed, Second::Switched] {
        assert_eq!(
            run(fixture(), later).unwrap_err().code,
            Code::PreconditionFailed
        );
    }
}
