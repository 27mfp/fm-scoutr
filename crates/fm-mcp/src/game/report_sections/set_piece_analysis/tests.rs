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
const PREF: &str = "0/2/0";
const DATA: &str = "0/2/1";
const FIRST_ROW: &str = "0/2/0/0/2/0/0";
const FIRST_INSIGHT: &str = "0/2/1/0/0/2/0/0/0/0/0/0/0/0/0/1";

fn component(path: &str, name: &str, anc: &[&str]) -> Value {
    fake::element(path, Some(name), "VisualElement", None, anc)
}

fn text(path: &str, name: &str, value: &str, anc: &[&str]) -> Value {
    fake::element(path, Some(name), "SIText", Some(value), anc)
}

fn tab(path: &str, name: &str, title: &str, active: bool, out: &mut Vec<Value>) {
    let anc = [name, "TabButtons", "TeamReport"];
    let mut button = component(path, "navigation-tab-default-default", &anc);
    if active {
        button["classes"] = json!(["navigation-tab-default-default--active-true"]);
    }
    out.push(button);
    out.push(text(
        &format!("{path}/0"),
        "navigation-tab-title-text",
        title,
        &anc,
    ));
}

fn fixture() -> Vec<Value> {
    let mut nodes = vec![
        component("0", "TeamReportSite", &[]),
        component(BODY, PANE, &[]),
        component(PREF, PREFERENCES, &[PANE]),
        component(DATA, INSIGHTS, &[PANE]),
        text(
            "0/2/0/0/0",
            "text",
            "Set Piece Preferences",
            &["Frame", PREFERENCES],
        ),
        text(
            "0/2/0/0/1/0",
            "primary-text",
            "Private coach fixture",
            &["Frame", PREFERENCES],
        ),
        text("0/2/1/0/0/0", "text", "Data Insights", &["Frame", INSIGHTS]),
        text("0/2/1/0/0/1", "text", "Attacking", &["Frame", INSIGHTS]),
        text("0/2/1/0/2/0", "text", "Defensive", &["Frame", INSIGHTS]),
        text("0/2/4/0", "text", "87%", &["SPIDERCHART", PANE]),
        text("0/2/4/1", "InsightsText", "Unowned tile prose", &[PANE]),
        text("1/0", "text", "Unrelated overview", &["PortalScreen"]),
    ];
    tab("0/1/0", TAB, "Set Piece Analysis", true, &mut nodes);
    tab(
        "0/1/1",
        "FormationAnalysis",
        "Formation Analysis",
        false,
        &mut nodes,
    );
    for (i, (label, value)) in LABELS
        .iter()
        .zip([
            "Outswinging",
            "Central",
            "Balanced",
            "Near Post",
            "Defend the Box",
            "Tight",
            "Balanced",
        ])
        .enumerate()
    {
        let (group, slot) = if i < 3 { (0, i) } else { (2, i - 3) };
        let row = format!("{PREF}/0/2/{group}/{slot}");
        nodes.push(component(&row, "Frame", &[PREFERENCES]));
        nodes.push(text(
            &format!("{row}/0"),
            "text",
            label,
            &["Frame", PREFERENCES],
        ));
        nodes.push(text(
            &format!("{row}/1/0"),
            "text",
            value,
            &["Frame", PREFERENCES],
        ));
    }
    for (group, slot, texts) in [
        (
            0,
            2,
            &[
                "Free kicks far post.",
                "Corners far post.",
                "Recent corner record.",
                "Short corner record.",
            ][..],
        ),
        (2, 1, &["Free-kick defence.", "Corner defence."][..]),
    ] {
        for (i, s) in texts.iter().enumerate() {
            nodes.push(text(
                &format!("{DATA}/0/{group}/{slot}/0/0/0/0/0/{i}/0/0/0/1"),
                "InsightsText",
                s,
                &["View", "Frame", INSIGHTS],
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
    Changed,
    Incomplete,
}

fn run(mut nodes: Vec<Value>, second: Second) -> R<Value> {
    let snapshots = Arc::new(AtomicUsize::new(0));
    let snapshots_seen = Arc::clone(&snapshots);
    // Shuffle physical traversal order. Path ownership, not the order of the
    // bridge response, must pair labels and values.
    nodes.reverse();
    let server = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let reply = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "ui_find" if q["type"] == "SIText" && q["under"] == "0" => {
                panic!("unscoped report SIText traversal")
            }
            "ui_find" => {
                let mut reply = fake::find(&nodes, &q);
                if q["type"] == "SIText"
                    && q["under"] == BODY
                    && snapshots_seen.fetch_add(1, Ordering::SeqCst) != 0
                {
                    match second {
                        Second::Stable => {}
                        Second::Changed => {
                            element(
                                reply["matches"].as_array_mut().expect("matches"),
                                &format!("{FIRST_ROW}/1/0"),
                            )["text"] = json!("Inswinging")
                        }
                        Second::Incomplete => reply["complete"] = json!(false),
                    }
                }
                reply
            }
            op => panic!("read-only selected Set Piece Analysis unexpectedly dispatched {op}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let result = engine::execute("game_opponent_report_read", &json!({}));
    if result.is_ok() || matches!(second, Second::Changed | Second::Incomplete) {
        assert_eq!(snapshots.load(Ordering::SeqCst), 2);
    }
    result
}

#[test]
fn captured_english_set_piece_keeps_preferences_and_prose_scoped_without_navigation() {
    let result = run(fixture(), Second::Stable).unwrap();
    assert_eq!(
        result["scope"],
        "visible_set_piece_preferences_and_insights"
    );
    assert_eq!(result["analysis_tab"], "Set Piece Analysis");
    assert_eq!(result["sections"], json!({}));
    assert_eq!(
        result["set_piece_preferences"],
        json!([
            {"label":"Delivery","value":"Outswinging"},
            {"label":"Aim For","value":"Central"},
            {"label":"Attacking Numbers","value":"Balanced"},
            {"label":"Defending Posts","value":"Near Post"},
            {"label":"Defensive Numbers","value":"Defend the Box"},
            {"label":"Defensive Marking","value":"Tight"},
            {"label":"Defensive Line","value":"Balanced"},
        ])
    );
    assert_eq!(
        result["set_piece_insights"],
        json!({
            "attacking":["Free kicks far post.","Corners far post.","Recent corner record.","Short corner record."],
            "defensive":["Free-kick defence.","Corner defence."],
        })
    );
    for withheld in [
        "Private coach fixture",
        "87%",
        "Unowned tile prose",
        "Unrelated overview",
    ] {
        assert!(!result.to_string().contains(withheld));
    }
}

#[test]
fn selected_set_piece_rejects_missing_or_ambiguous_preferences_and_owners_without_navigation() {
    for case in 0..5 {
        let mut nodes = fixture();
        match case {
            0 => {
                element(&mut nodes, &format!("{FIRST_ROW}/1/0"))["path"] =
                    json!(format!("{FIRST_ROW}/2/0"))
            }
            1 => nodes.push(text(
                "0/2/0/5/0",
                "text",
                "Delivery",
                &["Frame", PREFERENCES],
            )),
            2 => nodes.push(component("0/2/5", PREFERENCES, &[PANE])),
            3 => element(&mut nodes, FIRST_ROW)["name"] = json!("OtherFrame"),
            _ => element(&mut nodes, &format!("{FIRST_ROW}/1/0"))["text"] = json!("Aim For"),
        }
        let error = run(nodes, Second::Stable).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed, "{case}");
    }
}

#[test]
fn selected_set_piece_rejects_swapped_headings_or_unowned_insight_without_navigation() {
    let mut swapped = fixture();
    element(&mut swapped, "0/2/1/0/0/1")["text"] = json!("Defensive");
    element(&mut swapped, "0/2/1/0/2/0")["text"] = json!("Attacking");
    for nodes in [
        swapped,
        {
            let mut nodes = fixture();
            element(&mut nodes, FIRST_INSIGHT)["path"] = json!("0/2/1/6/0");
            nodes
        },
        {
            let mut nodes = fixture();
            nodes.push(text(
                "0/2/1/5/0",
                "InsightsText",
                "Orphan insight under panel",
                &[INSIGHTS],
            ));
            nodes
        },
    ] {
        assert_eq!(
            run(nodes, Second::Stable).unwrap_err().code,
            Code::PreconditionFailed
        );
    }
}

#[test]
fn selected_set_piece_rejects_active_tab_ambiguity_and_unverified_localization() {
    let mut two = fixture();
    element(&mut two, "0/1/1")["classes"] = json!(["navigation-tab-default-default--active-true"]);
    let mut other_language = fixture();
    element(&mut other_language, "0/1/0/0")["text"] = json!("Análise das Bolas Paradas");
    for nodes in [two, other_language] {
        assert_eq!(
            run(nodes, Second::Stable).unwrap_err().code,
            Code::PreconditionFailed
        );
    }
}

#[test]
fn selected_set_piece_rejects_changed_snapshot_without_navigation() {
    let error = run(fixture(), Second::Changed).unwrap_err();
    assert_eq!(error.code, Code::PreconditionFailed);
    assert!(error.message.contains("changed while reading"));
}

#[test]
fn selected_set_piece_rejects_an_incomplete_second_snapshot_without_navigation() {
    let error = run(fixture(), Second::Incomplete).unwrap_err();
    assert_eq!(error.code, Code::PreconditionFailed);
    assert!(error.message.contains("UI traversal incomplete"));
}
