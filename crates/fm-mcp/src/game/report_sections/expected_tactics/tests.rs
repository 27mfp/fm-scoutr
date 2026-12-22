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
const PT_4231_SLOTS: [(&str, &str); 11] = [
    ("GK", "GR"),
    ("DR", "D (D)"),
    ("DCR", "D (C)"),
    ("DCL", "D (C)"),
    ("DL", "D (E)"),
    ("DMR", "MD"),
    ("DML", "MD"),
    ("AMR", "MO (D)"),
    ("AMC", "MO (C)"),
    ("AML", "MO (E)"),
    ("ST", "PL (C)"),
];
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
    let mut nodes = report();
    for (((slot, pos), person), idx) in PT_4231_SLOTS.into_iter().zip(PLAYERS).zip(INDEXES) {
        add_slot(&mut nodes, idx, slot, pos, person);
    }
    nodes
}
fn report() -> Vec<Value> {
    let outer_anc = [OUTER, "TabButtons", "TeamReport"];
    let mut outer = component("0/1/0", "navigation-tab-default-default", &outer_anc);
    marked(&mut outer);
    let nav_anc = ["TabButtons", CARD, OUTER_BODY];
    let mut selected = component(CONTROL, SUBTAB, &nav_anc);
    marked(&mut selected);
    vec![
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
    ]
}
fn add_slot(nodes: &mut Vec<Value>, idx: usize, slot: &str, pos: &str, person: &str) {
    let path = format!("{PITCH}/{idx}");
    let stem = format!("{path}/0/0/0/0");
    nodes.push(component(&path, slot, &[FIELD, PANE]));
    let anc = ["Frame", "BindingRoot", slot, FIELD, "Frame", PANE];
    nodes.push(cell(
        &format!("{stem}/1/0"),
        "text",
        &format!("<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">{person}</style></link></color>"),
        &anc,
    ));
    nodes.push(cell(&format!("{stem}/2/0"), "text", pos, &anc));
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

fn formation_fixture(
    english: bool,
    formation: &str,
    note: &str,
    xi: &[(usize, &str, &str, &str)],
) -> Vec<Value> {
    let mut nodes = report();
    if english {
        element(&mut nodes, "0/1/0/0")["text"] = json!("Formation Analysis");
        element(&mut nodes, "0/2/0/0/1/0")["text"] = json!("Tactical Data");
        let strengths = element(&mut nodes, &format!("{NOTE}/2/0/0/1"));
        strengths["path"] = json!(format!("{NOTE}/2/0/0/1/0/0/1"));
        strengths["text"] = json!("Strengths");
        nodes.push(cell(
            &format!("{NOTE}/2/0/0/1/2/0/1"),
            "text",
            "Weaknesses",
            &[DESCRIPTION, PANE],
        ));
    }
    element(&mut nodes, &format!("{NOTE}/0"))["text"] = json!(formation);
    element(&mut nodes, &format!("{NOTE}/1"))["text"] = json!(note);
    for &(idx, slot, pos, person) in xi {
        add_slot(&mut nodes, idx, slot, pos, person);
    }
    nodes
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
    let expected: Vec<_> = PT_4231_SLOTS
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

// EN capture: the actual, non-contiguous pitch indices are fixture data only.
// This is a separate observed profile, not a translation of the Portuguese XI.
const EN_XI: [(usize, &str, &str, &str); 11] = [
    (1, "GK", "GK", "Lucas França"),
    (3, "DCR", "D (C)", "Óscar Rivas"),
    (4, "DC", "D (C)", "Henrique"),
    (5, "DCL", "D (C)", "Emanuel Moreira"),
    (7, "WBR", "WB (R)", "Ney Silva"),
    (8, "DMR", "DM", "Djé Tavares"),
    (10, "DML", "DM", "Pedro Ferreira"),
    (11, "WBL", "WB (L)", "Pieragnolo"),
    (17, "AMR", "AM (R)", "Brenner"),
    (21, "AML", "AM (L)", "Vinicius"),
    (23, "ST", "ST (C)", "Wendel S."),
];
const EN_NOTE: &str = "Tends to play with a more cautious mentality when playing away.";

fn english() -> Vec<Value> {
    formation_fixture(true, "5-2-3 DM Wide", EN_NOTE, &EN_XI)
}

#[test]
fn captured_en_tactical_data_reads_the_displayed_xi_without_navigation_or_inferred_roles() {
    let result = run(english(), Second::Stable).unwrap();
    assert_eq!(result["scope"], "visible_expected_tactics");
    assert_eq!(result["analysis_tab"], "Formation Analysis");
    assert_eq!(result["analysis_subtab"], "Tactical Data");
    assert_eq!(result["sections"], json!({}));
    let lineup: Vec<_> = EN_XI
        .iter()
        .map(|(_, slot, position, name)| {
            json!({
                "slot":slot, "displayed_player":name, "displayed_position":position,
            })
        })
        .collect();
    assert_eq!(
        result["analysis_expected_tactic"],
        json!({
            "formation":"5-2-3 DM Wide","tactical_note":EN_NOTE,"lineup":lineup,
        })
    );
    assert!(result.get("analysis_expected_tactical_style").is_none());
    assert!(result.get("analysis_formation_tables").is_none());
}

#[test]
fn expected_tactics_reads_multiple_valid_eleven_player_formations_in_en_and_pt() {
    const EN_433: [(usize, &str, &str, &str); 11] = [
        (1, "GK", "GK", "Raya"),
        (2, "DR", "D (R)", "Timber"),
        (3, "DCR", "D (C)", "Saliba"),
        (5, "DCL", "D (C)", "Gabriel"),
        (6, "DL", "D (L)", "Calafiori"),
        (9, "DMC", "DM", "Zubimendi"),
        (13, "MCR", "M (C)", "Ødegaard"),
        (15, "MCL", "M (C)", "Rice"),
        (17, "AMR", "AM (R)", "Saka"),
        (21, "AML", "AM (L)", "Martinelli"),
        (23, "ST", "ST (C)", "Gyökeres"),
    ];
    const PT_433: [(usize, &str, &str, &str); 11] = [
        (1, "GK", "GR", "Diogo Costa"),
        (2, "DR", "D (D)", "Martim"),
        (3, "DCR", "D (C)", "Nehuén"),
        (5, "DCL", "D (C)", "Djaló"),
        (6, "DL", "D (E)", "Moura"),
        (9, "DM", "MD", "Varela"),
        (13, "MCR", "M (C)", "Eustáquio"),
        (15, "MCL", "M (C)", "Nico"),
        (17, "AMR", "MO (D)", "Fábio Vieira"),
        (21, "AML", "MO (E)", "Galeno"),
        (23, "ST", "PL (C)", "Samu"),
    ];
    const EN_4231: [(usize, &str, &str, &str); 11] = [
        (1, "GK", "GK", "Vicario"),
        (2, "DR", "D (R)", "Porro"),
        (3, "DCR", "D (C)", "Romero"),
        (5, "DCL", "D (C)", "Van de Ven"),
        (6, "DL", "D (L)", "Udogie"),
        (8, "DMR", "DM", "Bentancur"),
        (10, "DML", "DM", "Bissouma"),
        (17, "AMR", "AM (R)", "Kulusevski"),
        (19, "AMC", "AM (C)", "Maddison"),
        (21, "AML", "AM (L)", "Son"),
        (23, "ST", "ST (C)", "Solanke"),
    ];
    const EN_352: [(usize, &str, &str, &str); 11] = [
        (1, "GK", "GK", "Sommer"),
        (3, "DCR", "D (C)", "Pavard"),
        (4, "DC", "D (C)", "Acerbi"),
        (5, "DCL", "D (C)", "Bastoni"),
        (7, "WBR", "WB (R)", "Dumfries"),
        (11, "WBL", "WB (L)", "Dimarco"),
        (13, "MCR", "M (C)", "Barella"),
        (14, "MC", "M (C)", "Çalhanoğlu"),
        (15, "MCL", "M (C)", "Mkhitaryan"),
        (22, "STR", "ST (C)", "Lautaro"),
        (24, "STL", "ST (C)", "Thuram"),
    ];
    const PT_352: [(usize, &str, &str, &str); 11] = [
        (1, "GK", "GR", "Israel"),
        (3, "DCR", "D (C)", "Debast"),
        (4, "DC", "D (C)", "Diomande"),
        (5, "DCL", "D (C)", "Inácio"),
        (7, "WBR", "DA (D)", "Quenda"),
        (11, "WBL", "DA (E)", "Nuno Santos"),
        (13, "MCR", "M (C)", "Hjulmand"),
        (14, "MC", "M (C)", "Morita"),
        (15, "MCL", "M (C)", "Bragança"),
        (22, "STR", "PL (C)", "Trincão"),
        (24, "STL", "PL (C)", "Harder"),
    ];
    const PT_523: [(usize, &str, &str, &str); 11] = [
        (1, "GK", "GR", "Lucas França"),
        (3, "DCR", "D (C)", "Óscar Rivas"),
        (4, "DC", "D (C)", "Henrique"),
        (5, "DCL", "D (C)", "Emanuel Moreira"),
        (7, "WBR", "DA (D)", "Ney Silva"),
        (8, "DMR", "MD", "Djé Tavares"),
        (10, "DML", "MD", "Pedro Ferreira"),
        (11, "WBL", "DA (E)", "Pieragnolo"),
        (17, "AMR", "MO (D)", "Brenner"),
        (21, "AML", "MO (E)", "Vinicius"),
        (23, "ST", "PL (C)", "Wendel S."),
    ];
    const EN_442: [(usize, &str, &str, &str); 11] = [
        (1, "GK", "GK", "Oblak"),
        (2, "DR", "D (R)", "Molina"),
        (3, "DCR", "D (C)", "Giménez"),
        (5, "DCL", "D (C)", "Le Normand"),
        (6, "DL", "D (L)", "Galán"),
        (12, "MR", "M (R)", "Llorente"),
        (13, "MCR", "M (C)", "De Paul"),
        (15, "MCL", "M (C)", "Koke"),
        (16, "ML", "M (L)", "Lino"),
        (22, "STR", "ST (C)", "Griezmann"),
        (24, "STL", "ST (C)", "Álvarez"),
    ];
    const EN_41212: [(usize, &str, &str, &str); 11] = [
        (1, "GK", "GK", "Alisson"),
        (2, "DR", "D (R)", "Bradley"),
        (3, "DCR", "D (C)", "Konaté"),
        (5, "DCL", "D (C)", "Van Dijk"),
        (6, "DL", "D (L)", "Robertson"),
        (9, "DMC", "DM", "Gravenberch"),
        (13, "MCR", "M (C)", "Szoboszlai"),
        (15, "MCL", "M (C)", "Mac Allister"),
        (19, "AMC", "AM (C)", "Jones"),
        (22, "STR", "ST (C)", "Salah"),
        (24, "STL", "ST (C)", "Núñez"),
    ];

    for (english_locale, formation, note, xi) in [
        (true, "4-3-3 DM Wide", EN_NOTE, &EN_433[..]),
        (false, "4-3-3 MD Aberto", TACTICAL_NOTE, &PT_433[..]),
        (true, "4-2-3-1 DM AM Wide", EN_NOTE, &EN_4231[..]),
        (true, "3-5-2", EN_NOTE, &EN_352[..]),
        (false, "3-5-2", TACTICAL_NOTE, &PT_352[..]),
        (false, "5-2-3 MD Aberto", TACTICAL_NOTE, &PT_523[..]),
        (true, "4-4-2", EN_NOTE, &EN_442[..]),
        (true, "4-1-2-1-2 DM Narrow", EN_NOTE, &EN_41212[..]),
    ] {
        let nodes = formation_fixture(english_locale, formation, note, xi);
        let result = run(nodes, Second::Stable).unwrap();
        assert_eq!(result["scope"], "visible_expected_tactics");
        assert_eq!(
            result["analysis_tab"],
            if english_locale {
                "Formation Analysis"
            } else {
                "Análise da Formação"
            }
        );
        assert_eq!(
            result["analysis_subtab"],
            if english_locale { EN_TITLE } else { TAB_TITLE }
        );
        let lineup = result["analysis_expected_tactic"]["lineup"]
            .as_array()
            .unwrap();
        assert_eq!(lineup.len(), 11, "{formation}");
        assert_eq!(result["analysis_expected_tactic"]["formation"], formation);
        assert_eq!(result["analysis_expected_tactic"]["tactical_note"], note);
        for (i, (_, slot, position, name)) in xi.iter().enumerate() {
            assert_eq!(
                lineup[i],
                json!({
                    "slot": slot,
                    "displayed_player": name,
                    "displayed_position": position,
                }),
                "{formation} slot {i}"
            );
        }
    }
}

#[test]
fn expected_tactics_refuses_non_eleven_lineups_missing_gk_and_duplicate_aliases() {
    // 10-player partial render (fewer than 11 bound slots).
    let ten = formation_fixture(true, "5-2-3 DM Wide", EN_NOTE, &EN_XI[..10]);
    assert_eq!(
        run(ten, Second::Stable).unwrap_err().code,
        Code::PreconditionFailed
    );

    // 12-player render using valid FM.UI.PositionID names (more than 11 bound slots).
    let mut twelve = english();
    add_slot(&mut twelve, 14, "MC", "M (C)", "Extra Midfielder");
    assert_eq!(
        run(twelve, Second::Stable).unwrap_err().code,
        Code::PreconditionFailed
    );

    // 11 outfield slots with no GK.
    let no_gk_xi: [(usize, &str, &str, &str); 11] = [
        (2, "DR", "D (R)", "P1"),
        (3, "DCR", "D (C)", "P2"),
        (5, "DCL", "D (C)", "P3"),
        (6, "DL", "D (L)", "P4"),
        (8, "DMR", "DM", "P5"),
        (10, "DML", "DM", "P6"),
        (13, "MCR", "M (C)", "P7"),
        (17, "AMR", "AM (R)", "P8"),
        (19, "AMC", "AM (C)", "P9"),
        (21, "AML", "AM (L)", "P10"),
        (23, "ST", "ST (C)", "P11"),
    ];
    let no_gk = formation_fixture(true, "4-2-3-1", EN_NOTE, &no_gk_xi);
    assert_eq!(
        run(no_gk, Second::Stable).unwrap_err().code,
        Code::PreconditionFailed
    );

    // Duplicate canonical slot alias ("DM" and "DMC" both on the same pitch).
    let dup_dm_xi: [(usize, &str, &str, &str); 11] = [
        (1, "GK", "GK", "P1"),
        (2, "DR", "D (R)", "P2"),
        (3, "DCR", "D (C)", "P3"),
        (5, "DCL", "D (C)", "P4"),
        (6, "DL", "D (L)", "P5"),
        (8, "DM", "DM", "P6"),
        (9, "DMC", "DM", "P7"),
        (17, "AMR", "AM (R)", "P8"),
        (19, "AMC", "AM (C)", "P9"),
        (21, "AML", "AM (L)", "P10"),
        (23, "ST", "ST (C)", "P11"),
    ];
    let dup_dm = formation_fixture(true, "4-2-3-1", EN_NOTE, &dup_dm_xi);
    assert_eq!(
        run(dup_dm, Second::Stable).unwrap_err().code,
        Code::PreconditionFailed
    );

    // Formation sum != 10 (e.g. "4-4-3").
    let bad_sum = formation_fixture(true, "4-4-3", EN_NOTE, &EN_XI);
    assert_eq!(
        run(bad_sum, Second::Stable).unwrap_err().code,
        Code::PreconditionFailed
    );
}

#[test]
fn tactical_data_rejects_mixed_labels_unobserved_slots_and_extra_fields() {
    for case in 0..11 {
        let mut nodes = english();
        match case {
            0 => element(&mut nodes, "0/1/0/0")["text"] = json!("Análise da Formação"),
            1 => element(&mut nodes, "0/2/0/0/1/0")["text"] = json!("Dados Tácticos"),
            2 => element(&mut nodes, "0/2/0/0/1/0")["text"] = json!("Tactic Data"),
            3 => element(&mut nodes, &field_path(8, 2))["text"] = json!("MD"),
            4 => element(&mut nodes, &field_path(7, 2))["text"] = json!("WB (L)"),
            5 => element(&mut nodes, &field_path(11, 1))["text"] = json!("PL (C)"),
            6 => element(&mut nodes, &field_path(23, 1))["text"] = json!("ST (C)"),
            7 => element(&mut nodes, &format!("{NOTE}/0"))["text"] = json!("4-3-3 DM Wide"),
            8 => element(&mut nodes, &format!("{PITCH}/4"))["name"] = json!("DMC"),
            9 => add_slot(&mut nodes, 24, "RWB", "WB (R)", "Extra"),
            _ => {
                nodes = fixture();
                element(&mut nodes, "0/1/0/0")["text"] = json!("Formation Analysis");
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
fn tactical_data_rejects_changed_truncated_or_reselected_snapshots() {
    for later in [Second::Truncated, Second::Changed, Second::Switched] {
        assert_eq!(
            run(english(), later).unwrap_err().code,
            Code::PreconditionFailed
        );
    }
}

#[test]
fn expected_tactics_refuses_missing_outer_selection_without_fallback_navigation() {
    for mut nodes in [fixture(), english()] {
        element(&mut nodes, "0/1/0")["classes"] = json!([]);
        assert_eq!(
            run(nodes, Second::Stable).unwrap_err().code,
            Code::PreconditionFailed
        );
    }
}
