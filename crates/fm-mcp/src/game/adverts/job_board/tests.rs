use super::*;
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake::{element, find},
    },
    reply::Code,
};

const ROOT: &str = "0/7";
const TILE_PATH: &str =
    "0/7/0/0/0/0/0/0/0/0/1/0/2/0/1/0/0/0/1/0/0/0/0/0/0/0/0/0/0/3/0/0/0/0/0/0/0/0/1/0/1";

fn evidence() -> Vec<Value> {
    let count_ancestors = [
        "tile-templates-4x2-template-1",
        "states-templates-tile-content",
        "layout-tile-interaction-button",
        "BackgroundStyleSetter",
        "TileVariables",
        "layout-tile-base-container",
        "TileTemplateBindingExpect",
        "tile-wide-4x2",
        "TileBindingExpect",
        "JobBoard",
        "GridLayoutElementContent",
        "unity-content-container",
    ];
    vec![
        element(ROOT, Some(REPORT), "VisualElement", None, &[]),
        element(TILE_PATH, Some(TILE), "VisualElement", None, &[]),
        element(
            &format!("{TILE_PATH}/0/0/0/0/0/0/1/0"),
            None,
            "SIText",
            Some("0 anúncios de emprego criados"),
            &count_ancestors,
        ),
        element(
            &format!("{TILE_PATH}/0/0/0/0/0/0/1/1"),
            None,
            "SIText",
            Some("210 anúncios de emprego no total"),
            &count_ancestors,
        ),
        element(
            &format!("{TILE_PATH}/0/0/0/0/h0/0/0/0/0/1/1/0"),
            Some("title-text"),
            "SIText",
            Some("ANÚNCIOS PARA ELEMENTOS DA EQUIPA TÉCNICA"),
            &[
                "unity-content-container",
                "unity-content-viewport",
                "unity-content-and-vertical-scroll-container",
                "auto-scroller",
                "title area frame",
                "layout-tile-interaction-button",
                "BackgroundStyleSetter",
                "TileVariables",
                "layout-tile-base-container",
                "TileTemplateBindingExpect",
                "tile-wide-4x2",
                "TileBindingExpect",
            ],
        ),
    ]
}

fn run_case(
    mode: &'static str,
    mut nodes: Vec<Value>,
    arguments: Value,
) -> crate::reply::ToolResult {
    let mut tile_reads = 0;
    let srv = ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let reply = match req["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec!["ClubScreen", REPORT, "OverviewTitleBar"];
                if mode == "modal" || (mode == "changed panel" && tile_reads >= 2) {
                    panels.push("GenericModalDialog");
                }
                if mode == "centre" {
                    panels.push("JobCentreCard");
                }
                json!({"open_panels":panels,"is_live_match":false})
            }
            "ui_find" => {
                if req["under"] == TILE_PATH {
                    assert_eq!(req["type"], "SIText");
                    tile_reads += 1;
                    if mode == "drift" && tile_reads == 2 {
                        nodes[2]["text"] = json!("2 anúncios de emprego criados");
                    }
                    if mode == "partial" && tile_reads == 2 {
                        return json!({"id":id_of(line),"ok":true,"result":{
                            "complete":false,"matches":[]}})
                        .to_string();
                    }
                }
                find(&nodes, &req)
            }
            other => panic!("summary read unexpectedly dispatched {other}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    });
    let _env = BridgeEnv::set(srv.addr());
    let result = engine::execute("game_staff_adverts_manage", &arguments);
    let requests = srv.requests();
    assert!(
        requests
            .iter()
            .all(|q| matches!(q["op"].as_str(), Some("game_state" | "ui_find")))
    );
    if matches!(mode, "normal" | "drift" | "partial" | "changed panel") {
        assert_eq!(
            requests.iter().filter(|q| q["under"] == TILE_PATH).count(),
            2
        );
    }
    if mode == "centre" || mode == "remove" {
        assert!(!requests.iter().any(|q| q["name"] == TILE));
    }
    result
}

#[test]
fn separates_the_two_exact_visible_portuguese_counters_without_an_owned_list() {
    let result = run_case("normal", evidence(), json!({})).unwrap();
    assert_eq!(
        result,
        json!({
            "scope":"visible_job_board_summary",
            "panel":"StaffSearchReport",
            "summary":{"created":0,"total_listings":210,"owner_verified":false},
            "total":null,"verified":false
        })
    );
    assert!(result.get("adverts").is_none());
}

fn english_evidence() -> Vec<Value> {
    let mut nodes = evidence();
    nodes[2]["text"] = json!("0 Job adverts created");
    nodes[3]["text"] = json!("67 Job adverts overall");
    nodes[4]["text"] = json!("BACKROOM STAFF ADVERTS");
    nodes
}

#[test]
fn separates_the_two_exact_visible_english_counters_without_an_owned_list() {
    let result = run_case("normal", english_evidence(), json!({"action":"list"})).unwrap();
    assert_eq!(
        result,
        json!({
            "scope":"visible_job_board_summary",
            "panel":"StaffSearchReport",
            "summary":{"created":0,"total_listings":67,"owner_verified":false},
            "total":null,"verified":false
        })
    );
    assert!(result.get("adverts").is_none());
}

#[test]
fn rejects_mixed_locales_competing_titles_and_unobserved_english_labels() {
    let pt = evidence();
    let en = english_evidence();
    for (good, other) in [(&pt, &en), (&en, &pt)] {
        for idx in 2..=4 {
            let mut mixed = good.clone();
            mixed[idx]["text"] = other[idx]["text"].clone();
            assert!(run_case("invalid", mixed, json!({})).is_err());

            let mut both = good.clone();
            let mut duplicate = other[idx].clone();
            duplicate["path"] = json!(format!("{TILE_PATH}/9/{idx}"));
            both.push(duplicate);
            assert!(run_case("invalid", both, json!({})).is_err());
        }
    }
    for (idx, wording) in [
        (2, "1 Job adverts created"),
        (2, "0 Job advert created"),
        (2, "0 job adverts created"),
        (3, "67 Job adverts in total"),
        (4, "BACKROOM STAFF JOB ADVERTS"),
    ] {
        let mut near = en.clone();
        near[idx]["text"] = json!(wording);
        assert!(run_case("invalid", near, json!({})).is_err());
    }
}

#[test]
fn refuses_missing_imported_ambiguous_moved_or_unobserved_counters() {
    let nodes = evidence();
    let mut fixtures = vec![];
    for (idx, field, wrong) in [
        (2, "text", json!("1 anúncios de emprego criados")),
        (2, "text", json!("0 anúncio de emprego criado")),
        (2, "text", json!("0 job adverts created")),
        (2, "text", json!("-1 anúncios de emprego criados")),
        (
            2,
            "text",
            json!("18446744073709551616 anúncios de emprego criados"),
        ),
        (3, "text", json!("2 100 anúncios de emprego no total")),
        (3, "path", json!(format!("{TILE_PATH}/0/0/0/0/0/0/2/1"))),
        (3, "path", json!(format!("{TILE_PATH}/0/0/0/0/0/0/1/2"))),
        (4, "name", json!("OtherTitle")),
    ] {
        let mut bad = nodes.clone();
        bad[idx][field] = wrong;
        fixtures.push(bad);
    }
    let mut missing = nodes.clone();
    missing.remove(2);
    fixtures.push(missing);
    let mut duplicate_label = nodes.clone();
    let mut copied = duplicate_label[2].clone();
    copied["path"] = json!(format!("{TILE_PATH}/0/0/0/0/0/9/0/0"));
    duplicate_label.push(copied);
    fixtures.push(duplicate_label);
    for id in [REPORT, TILE] {
        let mut ambiguous = nodes.clone();
        ambiguous.push(element("0/8", Some(id), "VisualElement", None, &[]));
        fixtures.push(ambiguous);
    }
    let mut outside_report = nodes;
    outside_report[0]["path"] = json!("0/8");
    fixtures.push(outside_report);
    for fixture in fixtures {
        let error = run_case("invalid", fixture, json!({})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed, "{error:?}");
    }
}

#[test]
fn refuses_a_changed_or_incomplete_second_read() {
    for case in ["drift", "partial", "changed panel"] {
        let error = run_case(case, evidence(), json!({})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed, "{error:?}");
    }
}

#[test]
fn does_not_navigate_away_from_a_modal_or_missing_tile_on_the_report() {
    for mode in ["modal", "missing"] {
        let mut nodes = evidence();
        if mode == "missing" {
            nodes.remove(1);
        }
        let error = run_case(mode, nodes, json!({})).unwrap_err();
        assert_eq!(error.code, Code::PreconditionFailed, "{error:?}");
    }
}

#[test]
fn leaves_centre_and_removal_paths_untouched() {
    let mut with_centre = evidence();
    with_centre.extend([
        element("0/9", Some("JobCentreCard"), "VisualElement", None, &[]),
        element("0/9/0", Some("AdvertsCount"), "SIText", Some("0"), &[]),
    ]);
    let result = run_case("centre", with_centre, json!({})).unwrap();
    assert_eq!(
        result,
        json!({"adverts":[],"total":0,"scope":"visible_rows"})
    );
    assert!(
        run_case(
            "remove",
            evidence(),
            json!({"action":"remove","advert":"Preparador","apply":true})
        )
        .is_err()
    );
}

#[test]
fn reads_visible_job_board_under_recruitment_screen_in_en_and_pt() {
    for (nodes, expected_total) in [(evidence(), 210), (english_evidence(), 67)] {
        let srv = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let reply = match req["op"].as_str().unwrap() {
                "game_state" => json!({
                    "open_panels": ["RecruitmentScreen", REPORT, "OverviewTitleBar"],
                    "is_live_match": false
                }),
                "ui_find" => find(&nodes, &req),
                other => panic!("unexpected op {other}"),
            };
            json!({"id": id_of(line), "ok": true, "result": reply}).to_string()
        });
        let _env = BridgeEnv::set(srv.addr());
        let result = engine::execute("game_staff_adverts_manage", &json!({})).unwrap();
        assert_eq!(
            result,
            json!({
                "scope": "visible_job_board_summary",
                "panel": REPORT,
                "summary": {"created": 0, "total_listings": expected_total, "owner_verified": false},
                "total": null,
                "verified": false
            })
        );
    }
}

#[test]
fn reads_singular_created_and_overall_counters_and_refuses_number_mismatch() {
    let mut en_one = english_evidence();
    en_one[2]["text"] = json!("1 Job advert created");
    en_one[3]["text"] = json!("14 Job adverts overall");
    let got_en = run_case("normal", en_one, json!({})).unwrap();
    assert_eq!(got_en["summary"]["created"], 1);
    assert_eq!(got_en["summary"]["total_listings"], 14);

    let mut pt_one = evidence();
    pt_one[2]["text"] = json!("1 anúncio de emprego criado");
    pt_one[3]["text"] = json!("1 anúncio de emprego no total");
    let got_pt = run_case("normal", pt_one, json!({})).unwrap();
    assert_eq!(got_pt["summary"]["created"], 1);
    assert_eq!(got_pt["summary"]["total_listings"], 1);

    let mut bad_en = english_evidence();
    bad_en[2]["text"] = json!("1 Job adverts created");
    assert!(run_case("invalid", bad_en, json!({})).is_err());

    let mut bad_zero = english_evidence();
    bad_zero[2]["text"] = json!("0 Job advert created");
    assert!(run_case("invalid", bad_zero, json!({})).is_err());
}
