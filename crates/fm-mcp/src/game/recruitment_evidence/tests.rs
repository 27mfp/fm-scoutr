use super::*;
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake,
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
fn el(path: &str, name: &str, text: Option<&str>, anc: &[&str]) -> Value {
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
fn b(path: &str) -> Value {
    fake::element(path, Some("selector"), "SIButton", None, &[])
}
fn fixture(
    tree: impl Fn(usize) -> Vec<Value> + Send + 'static,
    buttons: Vec<&'static str>,
) -> (ScriptedServer, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let n = hits.clone();
    (
        ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => fake::find(&tree(n.load(Ordering::SeqCst)), &q),
                "ui_bindings" => json!({"items":q["paths"].as_array().unwrap().iter().map(|p|
                json!({"path":p,"events":if buttons.iter().any(|s|p==s){json!([{"event_name":SELECT[0]}])}else{json!([])}})).collect::<Vec<_>>()}),
                "ui_press" => {
                    assert!(buttons.iter().any(|p| q["path"] == *p));
                    n.fetch_add(1, Ordering::SeqCst);
                    json!({})
                }
                "work_permit_read" => {
                    return json!({"id":id_of(line),"ok":false,"error":"NotSupportedException: unknown op 'work_permit_read'"}).to_string();
                }
                op => panic!("unexpected operation (no raw records or invisible data): {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        }),
        hits,
    )
}
#[test]
fn profile_evidence_pt_en_requires_identity_and_does_not_fill_missing_fields() {
    for (player, status, trial, end) in [
        ("Rui Silva", "Em análise", "Em teste", "30/06/2027"),
        ("Lee Jones", "Under review", "On trial", "06/30/2027"),
    ] {
        let (s, h) = fixture(
            move |_| {
                let mut ns = vec![
                    el("0", "PlayerReport", None, &[]),
                    el("0/0", "PlayerName", Some(player), &[]),
                    el("0/1", "WorkPermitStatus", Some(status), &[]),
                    el(
                        "0/2/1",
                        "value",
                        Some("0 €"),
                        &["WorkPermitApplicationCost"],
                    ),
                    el("0/3", "TrialStatus", Some(trial), &[]),
                    el("0/4", "TrialEndDate", Some(end), &[]),
                    el("0/5", "WorkPermitChance", Some("100%"), &[]),
                    el(
                        "0/6",
                        "title",
                        Some("Work permit"),
                        &["RequiresPlayingWorkPermit"],
                    ),
                ];
                ns[6]["shown"] = json!(false);
                ns.push(el("0/2", "WorkPermitApplicationCost", None, &[]));
                ns
            },
            vec![],
        );
        let _e = BridgeEnv::set(s.addr());
        let permit = engine::execute("game_work_permit_read", &json!({"player":player})).unwrap();
        assert_eq!(permit["fields"]["status"], status);
        assert_eq!(permit["fields"]["application_cost"], "0 €");
        assert!(!permit.to_string().contains("100%"));
        assert!(
            permit["not_rendered"]
                .as_array()
                .unwrap()
                .contains(&json!("required"))
        );
        let t = engine::execute("game_trial_read", &json!({"player":player})).unwrap();
        assert_eq!(t["fields"]["status"], trial);
        assert_eq!(t["fields"]["end"], end);
        assert!(engine::execute("game_trial_read", &json!({"player":"Someone else"})).is_err());
        assert_eq!(h.load(Ordering::SeqCst), 0)
    }
}
#[test]
fn no_fields_or_conflicting_status_is_not_no_trial_or_permit_denied() {
    for duplicate in [false, true] {
        let (s, _) = fixture(
            move |_| {
                let mut a = vec![
                    el("0", "PlayerReport", None, &[]),
                    el("0/0", "PlayerName", Some("A"), &[]),
                ];
                if duplicate {
                    a.extend([
                        el("0/1", "WorkPermitStatus", Some("Granted"), &[]),
                        el("0/2", "WorkPermitStatus", Some("Denied"), &[]),
                    ])
                }
                a
            },
            vec![],
        );
        let _e = BridgeEnv::set(s.addr());
        assert!(engine::execute("game_work_permit_read", &json!({"player":"A"})).is_err());
        assert!(engine::execute("game_trial_read", &json!({"player":"A"})).is_err())
    }
}
#[test]
fn switch_shortlist_is_guarded_by_positive_identity_and_postcondition() {
    for (wanted, old) in [("Formação", "Equipa A"), ("Youth targets", "First team")] {
        let (s, h) = fixture(
            move |n| {
                vec![
                    el("0", "RecruitmentShortlistTool", None, &[]),
                    el(
                        "0/0",
                        "shortlist-name",
                        Some(if n == 0 { old } else { wanted }),
                        &[],
                    ),
                    b("0/1"),
                    el("0/1/0", "caption", Some(wanted), &[]),
                    b("0/2"),
                    el("0/2/0", "caption", Some("unrelated"), &[]),
                ]
            },
            vec!["0/1"],
        );
        let _e = BridgeEnv::set(s.addr());
        assert_eq!(
            engine::execute("game_shortlists_list", &json!({})).unwrap()["selectable"],
            json!([wanted])
        );
        let args = |apply| json!({"name":wanted,"apply":apply});
        assert_eq!(
            engine::execute("game_shortlist_select", &args(false)).unwrap()["dry_run"],
            true
        );
        assert_eq!(
            engine::execute("game_shortlist_select", &args(true)).unwrap()["verified"],
            true
        );
        assert_eq!(
            engine::execute("game_shortlist_select", &args(true)).unwrap()["changed"],
            false
        );
        assert_eq!(h.load(Ordering::SeqCst), 1)
    }
}
#[test]
fn duplicate_missing_or_stale_shortlist_never_replays_a_write() {
    for bindings in [vec![], vec!["0/1", "0/2"], vec!["0/1"]] {
        let expected = usize::from(bindings.len() == 1);
        let (s, h) = fixture(
            |_| {
                vec![
                    el("0", "RecruitmentShortlistTool", None, &[]),
                    el("0/0", "shortlist-name", Some("First"), &[]),
                    b("0/1"),
                    el("0/1/0", "caption", Some("B"), &[]),
                    b("0/2"),
                    el("0/2/0", "caption", Some("B"), &[]),
                ]
            },
            bindings,
        );
        let _e = BridgeEnv::set(s.addr());
        assert!(
            engine::execute("game_shortlist_select", &json!({"name":"B","apply":true})).is_err()
        );
        assert_eq!(h.load(Ordering::SeqCst), expected)
    }
}
fn table(league: &str, own: &str, other: &str, dates: [&str; 5]) -> Vec<Value> {
    let t = "0/1";
    let mut ns = vec![
        el("0", "PlayerSearchReport", None, &[]),
        el(t, "playertable", None, &[]),
    ];
    for (ix, (name, club, div, expires)) in [
        ("Boundary", other, league, dates[0]),
        ("Own", own, league, dates[0]),
        ("Lower", other, league, dates[1]),
        ("Later", other, league, dates[2]),
        ("Another division", other, "Other", dates[0]),
        ("Already expired", other, league, dates[3]),
        ("Missing expiry", other, league, dates[4]),
    ]
    .into_iter()
    .enumerate()
    {
        let r = format!("{t}/2/0/0/{ix}");
        for (col, id, val, anc) in [
            (
                0,
                "primary-text",
                name,
                &["player-name-button-template"][..],
            ),
            (1, "ClubName", club, &[][..]),
            (2, "DivisionName", div, &[][..]),
            (
                3,
                if ix == 6 {
                    "LoanEndDate"
                } else {
                    "ContractEndDate"
                },
                expires,
                &[][..],
            ),
        ] {
            ns.push(el(&format!("{r}/{col}/text"), id, Some(val), anc));
        }
    }
    ns
}
#[test]
fn contracts_pt_en_excludes_own_other_divisions_expired_outside_and_loan_end() {
    for (league, own, other, order, dates) in [
        (
            "Liga Portugal",
            "Benfica",
            "Braga",
            "dmy",
            [
                "29/02/2028",
                "31/01/2028",
                "01/03/2028",
                "30/01/2028",
                "28/02/2028",
            ],
        ),
        (
            "Premier League",
            "Arsenal",
            "Forest",
            "mdy",
            [
                "02/29/2028",
                "01/31/2028",
                "03/01/2028",
                "01/30/2028",
                "02/28/2028",
            ],
        ),
    ] {
        let (s, _) = fixture(move |_| table(league, own, other, dates), vec![]);
        let _e = BridgeEnv::set(s.addr());
        let args = json!({"as_of":"2028-01-31","months":1,"league":league,"managed_club":own,"date_order":order});
        let r = engine::execute("game_expiring_contracts_read", &args).unwrap();
        assert_eq!(r["through"], "2028-02-29");
        assert_eq!(r["observed"], 7);
        assert_eq!(r["unclassified"], 1);
        assert_eq!(
            r["players"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["player"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["Boundary", "Lower"]
        );
        let mut no_order = args;
        no_order.as_object_mut().unwrap().remove("date_order");
        assert!(engine::execute("game_expiring_contracts_read", &no_order).is_err())
    }
}
#[test]
fn recycled_name_slot_rejects_instead_of_attaching_someone_elses_contract() {
    let mut identity_reads = 0;
    let s = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        assert_eq!(q["op"], "ui_find");
        let mut rows = table("Premier League", "Arsenal", "Forest", ["2027-02-01"; 5]);
        if q["name"] == "primary-text" {
            identity_reads += 1;
            if identity_reads > 1 {
                rows[2]["text"] = json!("Different Player")
            }
        }
        json!({"id":id_of(line),"ok":true,"result":fake::find(&rows,&q)}).to_string()
    });
    let _e = BridgeEnv::set(s.addr());
    let err = engine::execute(
        "game_expiring_contracts_read",
        &json!({"league":"Premier League","managed_club":"Arsenal","as_of":"2027-01-01"}),
    )
    .unwrap_err();
    assert!(err.message.contains("rows changed"))
}

fn report_shell(shown: &str, permit: &str, trial: &str) -> Vec<Value> {
    vec![
        el("0/3/0", "OverviewTitleBar", None, &[]),
        el(
            "0/3/0/0/0/0/2/0",
            "PlayerName",
            Some(shown),
            &["Player", "ViewedEntityTypeSwitch", "PhoneSwitch"],
        ),
        el("0/7/0", "PlayerReport", None, &[]),
        el("0/7/0/2", "WorkPermitStatus", Some(permit), &[]),
        el("0/7/0/3", "TrialStatus", Some(trial), &[]),
        // The name on a related player's row is not a profile heading.
        el(
            "0/7/0/5/1",
            "PlayerName",
            Some("Someone Else"),
            &["PlayerRow"],
        ),
        el(
            "0/3/0/1/1",
            "PlayerName",
            Some("Background Club"),
            &["Club", "ViewedEntityTypeSwitch"],
        ),
        el(
            "0/2/0",
            "WorkPermitChance",
            Some("not from the report"),
            &[],
        ),
    ]
}

#[test]
fn report_shell_reads_visible_player_without_claiming_an_initial_proves_identity() {
    for (want, title, observed, permit, trial, matched) in [
        (
            "Bukayo Saka",
            "<link=\"0\"><style=\"Norml\">B. Saka</style></link>",
            "B. Saka",
            "Under review",
            "On trial",
            "compatible_abbreviation",
        ),
        (
            "Diogo Costa",
            "<link=\"0\">D. Costa</link>",
            "D. Costa",
            "Em análise",
            "Em teste",
            "compatible_abbreviation",
        ),
        (
            "Bukayo Saka",
            "Bukayo Saka",
            "Bukayo Saka",
            "Granted",
            "Trial offered",
            "exact_title",
        ),
        (
            "D. Costa",
            "D. Costa",
            "D. Costa",
            "Em análise",
            "Em teste",
            "compatible_abbreviation",
        ),
    ] {
        let (s, hits) = fixture(move |_| report_shell(title, permit, trial), vec![]);
        let _e = BridgeEnv::set(s.addr());
        for (tool, value) in [
            ("game_work_permit_read", permit),
            ("game_trial_read", trial),
        ] {
            let r = engine::execute(tool, &json!({"player": want})).unwrap();
            assert_eq!(r["player"], observed);
            assert_eq!(r["requested_player"], want);
            assert_eq!(r["name_match"], matched);
            assert_eq!(r["fields"], json!({"status":value}));
        }
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn report_shell_rejects_mismatch_ambiguous_stale_or_non_player_headings() {
    for mode in [
        "wrong_initial",
        "compound_surname",
        "surname_only",
        "duplicates",
        "background",
        "hidden",
        "stale",
        "other_document",
        "conflict",
    ] {
        let mut reads = 0;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            assert_eq!(q["op"], "ui_find");
            if q["name"] == "PlayerReport" {
                reads += 1;
            }
            let mut rows = report_shell("B. Saka", "Granted", "On trial");
            match mode {
                "duplicates" => {
                    let mut duplicate = rows[1].clone();
                    duplicate["path"] = json!("0/3/0/0/0/0/2/1");
                    rows.push(duplicate);
                }
                "background" => rows[1]["ancestors"] = json!(["Club", "ViewedEntityTypeSwitch"]),
                "hidden" => rows[1]["shown"] = json!(false),
                // Both captions match Bukayo Saka but evidence changed during the read.
                "stale" if reads > 1 => rows[1]["text"] = json!("Bukayo Saka"),
                "other_document" => {
                    rows[0]["path"] = json!("1/3/0");
                    rows[1]["path"] = json!("1/3/0/0");
                }
                "conflict" => rows.push(el("0/7/0/1", "PlayerName", Some("Billy Jones"), &[])),
                _ => {}
            }
            json!({"id":id_of(line),"ok":true,"result":fake::find(&rows,&q)}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let want = match mode {
            "wrong_initial" => "Leo Saka",
            "compound_surname" => "Bukayo de Saka",
            "surname_only" => "Saka",
            _ => "Bukayo Saka",
        };
        assert!(
            engine::execute("game_trial_read", &json!({"player":want})).is_err(),
            "{mode}"
        );
    }
}

#[test]
fn contracts_reject_rebound_fields_even_when_name_and_slot_stay_the_same() {
    for (field, replacement) in [
        ("ClubName", "Arsenal"),
        ("DivisionName", "Other"),
        ("ContractEndDate", "2030-01-01"),
    ] {
        let mut reads = 0;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            assert_eq!(q["op"], "ui_find");
            let mut rows = table("Premier League", "Arsenal", "Forest", ["2027-02-01"; 5]);
            if q["name"] == field {
                reads += 1;
                if reads > 1 {
                    rows.iter_mut().find(|r| r["name"] == field).unwrap()["text"] =
                        json!(replacement);
                }
            }
            json!({"id":id_of(line),"ok":true,"result":fake::find(&rows,&q)}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let err = engine::execute(
            "game_expiring_contracts_read",
            &json!({"league":"Premier League","managed_club":"Arsenal","as_of":"2027-01-01"}),
        )
        .unwrap_err();
        assert!(err.message.contains("rows changed"));
    }
}

#[test]
fn contracts_treat_signs_as_unknown_and_exclude_same_club_despite_spacing_or_case() {
    let (s, _) = fixture(
        |_| {
            table(
                "Liga Portugal",
                "SPORTING\u{a0}CP",
                "Braga",
                [
                    "2027-02-01",
                    "2027-+2-01",
                    "+1/02/2027",
                    "01/+2/2027",
                    "2027-03-01",
                ],
            )
        },
        vec![],
    );
    let _e = BridgeEnv::set(s.addr());
    let args = json!({"league":"Liga Portugal","managed_club":"Sporting CP","as_of":"2027-01-01","date_order":"dmy"});
    let r = engine::execute("game_expiring_contracts_read", &args).unwrap();
    assert_eq!(r["unclassified"], 4);
    assert_eq!(r["players"].as_array().unwrap().len(), 1);
    assert_eq!(r["players"][0]["player"], "Boundary");
}

#[test]
fn contracts_empty_state_requires_no_visible_players() {
    for populated in [false, true] {
        let (s, _) = fixture(
            move |_| {
                let mut rows = table("Liga Portugal", "Benfica", "Braga", ["2027-02-01"; 5]);
                if !populated {
                    rows.truncate(2);
                }
                rows.push(el("0/1/9", "NoResults", None, &[]));
                rows
            },
            vec![],
        );
        let _e = BridgeEnv::set(s.addr());
        let r = engine::execute(
            "game_expiring_contracts_read",
            &json!({"league":"Liga Portugal","managed_club":"Benfica","as_of":"2027-01-01"}),
        );
        if populated {
            assert!(r.is_err());
        } else {
            assert_eq!(r.unwrap()["observed"], 0);
        }
    }
}

#[test]
fn shortlists_recheck_the_active_name_bound_choices_and_owner() {
    for case in [
        "repaint",
        "active",
        "title",
        "panel",
        "button",
        "caption",
        "event",
        "foreign button",
        "foreign caption",
    ] {
        let mut scanned = false;
        let mut events = 0;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "ui_find" => {
                    let mut nodes = vec![
                        el(
                            "0",
                            "RecruitmentShortlistTool",
                            None,
                            &["RecruitmentScreen"],
                        ),
                        el("0/0", "shortlist-name", Some("Formação"), &[]),
                        b("0/1"),
                        el("0/1/0", "caption", Some("First team"), &[]),
                    ];
                    if scanned {
                        match case {
                            "repaint" => {
                                nodes[0]["children"] = json!(9);
                                nodes[2]["classes"] = json!(["hover"]);
                            }
                            "active" => nodes[1]["text"] = json!("Another"),
                            "title" => nodes[1]["path"] = json!("0/2"),
                            "panel" => nodes[0]["ancestors"] = json!(["NationalPoolScreen"]),
                            "button" => nodes[2]["ancestors"] = json!(["OtherSelector"]),
                            "caption" => nodes[3]["path"] = json!("0/1/1"),
                            _ => {}
                        }
                    }
                    scanned |= q["type"] == "SIText";
                    let mut result = fake::find(&nodes, &q);
                    // Stale replies can violate the requested subtree on both reads.
                    if case == "foreign button" && q["type"] == "SIButton" {
                        result["matches"][0]["path"] = json!("2/1");
                        result["matches"][0]["text"] = json!("First team");
                    }
                    if case == "foreign caption" && q["type"] == "SIText" {
                        result["matches"][0]["path"] = json!("0/10/0");
                    }
                    result
                }
                "ui_bindings" => {
                    events += 1;
                    let binding = if case == "event" && events > 1 {
                        "EventFmxRenameShortlist"
                    } else {
                        SELECT[0]
                    };
                    json!({"items":[{"path":q["paths"][0],"events":[{"event_name":binding}]}]})
                }
                op => panic!("a shortlist read must not dispatch {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let reply = engine::execute("game_shortlists_list", &json!({}));
        if case == "repaint" {
            let data = reply.unwrap();
            assert_eq!(data["active"], "Formação");
            assert_eq!(data["selectable"], json!(["First team"]));
        } else {
            assert!(reply.is_err(), "accepted stale {case}");
        }
    }
}

#[test]
fn shortlists_keep_a_stable_active_only_picker() {
    let (s, hits) = fixture(
        |_| {
            vec![
                el("0", "RecruitmentShortlistTool", None, &[]),
                el("0/0", "shortlist-name", Some("Main"), &[]),
            ]
        },
        vec![],
    );
    let _e = BridgeEnv::set(s.addr());
    let data = engine::execute("game_shortlists_list", &json!({})).unwrap();
    assert_eq!(
        data,
        json!({"active":"Main", "selectable":[], "scope":"currently_rendered_selectors"})
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn contracts_recheck_the_report_and_table_even_on_empty_pages() {
    for empty in [true, false] {
        for case in ["repaint", "report", "table", "missing", "ambiguous"] {
            let mut scanned = false;
            let s = ScriptedServer::start(move |line| {
                let q: Value = serde_json::from_str(line).unwrap();
                assert_eq!(q["op"], "ui_find");
                let mut nodes = table("Liga", "Home", "Away", ["2027-02-01"; 5]);
                if empty {
                    nodes.truncate(2);
                    nodes.push(el("0/1/9", "EmptyState", None, &[]));
                }
                if scanned {
                    match case {
                        "repaint" => nodes[1]["children"] = json!(7),
                        "report" => nodes[0]["ancestors"] = json!(["AnotherScreen"]),
                        "table" => nodes[1]["ancestors"] = json!(["AnotherView"]),
                        "missing" => nodes[1]["name"] = json!("OtherTable"),
                        "ambiguous" => nodes.push(el("7", "PlayerSearchReport", None, &[])),
                        _ => unreachable!(),
                    }
                }
                scanned |= q["name"] == "primary-text";
                json!({"id":id_of(line),"ok":true,"result":fake::find(&nodes,&q)}).to_string()
            });
            let _e = BridgeEnv::set(s.addr());
            let reply = engine::execute(
                "game_expiring_contracts_read",
                &json!({"league":"Liga","managed_club":"Home","as_of":"2027-01-01"}),
            );
            if case == "repaint" {
                assert_eq!(reply.unwrap()["observed"], if empty { 0 } else { 7 });
            } else {
                assert!(reply.is_err(), "accepted stale {case}, empty={empty}");
            }
        }
    }
}

#[test]
fn shortlist_selectors_refuse_mixed_events_and_incomplete_bindings() {
    use crate::reply::Code;
    for case in ["mixed", "missing", "duplicate", "foreign"] {
        let hits = Arc::new(AtomicUsize::new(0));
        let pressed = hits.clone();
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => fake::find(
                    &[
                        el(
                            "0",
                            "RecruitmentShortlistTool",
                            None,
                            &["RecruitmentScreen"],
                        ),
                        el("0/0", "shortlist-name", Some("Principal"), &[]),
                        b("0/1"),
                        el("0/1/0", "caption", Some("Youth targets"), &[]),
                    ],
                    &q,
                ),
                "ui_bindings" => match case {
                    "mixed" => json!({"items":[{"path":"0/1","events":[
                        {"event_name":SELECT[0]},
                        {"event_name":"EventFmxDeleteShortlistConfirmed"}
                    ]}]}),
                    "missing" => json!({"items":[]}),
                    "duplicate" => json!({"items":[
                        {"path":"0/1","events":[{"event_name":SELECT[0]}]},
                        {"path":"0/1","events":[{"event_name":SELECT[0]}]}
                    ]}),
                    "foreign" => json!({"items":[
                        {"path":"0/1","events":[{"event_name":SELECT[0]}]},
                        {"path":"9/9","events":[{"event_name":SELECT[0]}]}
                    ]}),
                    _ => unreachable!(),
                },
                "ui_press" => {
                    pressed.fetch_add(1, Ordering::SeqCst);
                    json!({})
                }
                op => panic!("unexpected op: {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let list_err = engine::execute("game_shortlists_list", &json!({})).unwrap_err();
        assert_eq!(list_err.code, Code::PreconditionFailed, "{case}");
        let select_err = engine::execute(
            "game_shortlist_select",
            &json!({"name":"Youth targets","apply":true}),
        )
        .unwrap_err();
        assert_eq!(select_err.code, Code::PreconditionFailed, "{case}");
        assert_eq!(hits.load(Ordering::SeqCst), 0, "{case} dispatched ui_press");
    }
}

#[test]
fn shortlist_select_refuses_modal_and_lineage_drift_before_dispatch() {
    use crate::reply::Code;
    for case in [
        "repaint",
        "initial_modal",
        "mid_modal",
        "panel",
        "title",
        "button",
        "caption",
        "active",
        "idempotent_modal",
        "idempotent_panel",
    ] {
        let hits = Arc::new(AtomicUsize::new(0));
        let pressed = hits.clone();
        let mut saw_caption = false;
        let mut saw_title = false;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let switched = pressed.load(Ordering::SeqCst) > 0;
                    let active_name =
                        if switched || matches!(case, "idempotent_modal" | "idempotent_panel") {
                            "Formação"
                        } else {
                            "Equipa A"
                        };
                    let mut nodes = vec![
                        el(
                            "0",
                            "RecruitmentShortlistTool",
                            None,
                            &["RecruitmentScreen"],
                        ),
                        el("0/0", "shortlist-name", Some(active_name), &[]),
                        b("0/1"),
                        el("0/1/0", "caption", Some("Formação"), &[]),
                    ];
                    if case == "initial_modal" {
                        nodes.push(el("5", "GenericModalDialog", None, &[]));
                    }
                    if saw_title && case == "idempotent_modal" {
                        nodes.push(el("5", "GenericModalDialog", None, &[]));
                    }
                    if saw_title && case == "idempotent_panel" {
                        nodes[0]["ancestors"] = json!(["NationalPoolScreen"]);
                    }
                    if saw_caption && !switched {
                        match case {
                            "repaint" => {
                                nodes[0]["children"] = json!(8);
                                nodes[2]["classes"] = json!(["hover"]);
                            }
                            "mid_modal" => nodes.push(el("5", "GenericModalDialog", None, &[])),
                            "panel" => nodes[0]["ancestors"] = json!(["NationalPoolScreen"]),
                            "title" => nodes[1]["path"] = json!("0/2"),
                            "button" => nodes[2]["ancestors"] = json!(["OtherPicker"]),
                            "caption" => nodes[3]["path"] = json!("0/1/1"),
                            "active" => nodes[1]["text"] = json!("Outra"),
                            _ => {}
                        }
                    }
                    saw_title |= q["name"] == "shortlist-name";
                    saw_caption |= q["type"] == "SIText";
                    fake::find(&nodes, &q)
                }
                "ui_bindings" => {
                    json!({"items":[{"path":"0/1","events":[{"event_name":SELECT[0]}]}]})
                }
                "ui_press" => {
                    pressed.fetch_add(1, Ordering::SeqCst);
                    json!({})
                }
                op => panic!("unexpected op: {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let reply = engine::execute(
            "game_shortlist_select",
            &json!({"name":"Formação","apply":true}),
        );
        if case == "repaint" {
            let out = reply.unwrap();
            assert_eq!(out["verified"], true);
            assert_eq!(out["changed"], true);
            assert_eq!(hits.load(Ordering::SeqCst), 1);
        } else {
            let err = reply.unwrap_err();
            assert_eq!(err.code, Code::PreconditionFailed, "{case}: {err:?}");
            assert_eq!(hits.load(Ordering::SeqCst), 0, "{case} dispatched ui_press");
        }
    }
}

#[test]
fn shortlist_select_requires_two_stable_reads_on_same_panel_without_modal() {
    use crate::reply::Code;
    for case in ["late_stable", "transient", "panel", "title", "modal"] {
        let hits = Arc::new(AtomicUsize::new(0));
        let pressed = hits.clone();
        let mut post_title_reads = 0usize;
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let switched = pressed.load(Ordering::SeqCst) > 0;
                    if switched && q["name"] == "shortlist-name" {
                        post_title_reads += 1;
                    }
                    let active_name = if !switched {
                        "First team"
                    } else {
                        match case {
                            "late_stable" if post_title_reads <= 1 => "First team",
                            "transient" if post_title_reads == 1 => "Youth targets",
                            "transient" => "First team",
                            _ => "Youth targets",
                        }
                    };
                    let mut nodes = vec![
                        el(
                            "0",
                            "RecruitmentShortlistTool",
                            None,
                            &["RecruitmentScreen"],
                        ),
                        el("0/0", "shortlist-name", Some(active_name), &[]),
                        b("0/1"),
                        el("0/1/0", "caption", Some("Youth targets"), &[]),
                    ];
                    if switched {
                        match case {
                            "panel" => nodes[0]["ancestors"] = json!(["NationalPoolScreen"]),
                            "title" => nodes[1]["path"] = json!("0/9"),
                            "modal" => nodes.push(el("5", "GenericModalDialog", None, &[])),
                            _ => {}
                        }
                    }
                    fake::find(&nodes, &q)
                }
                "ui_bindings" => {
                    json!({"items":[{"path":"0/1","events":[{"event_name":SELECT[0]}]}]})
                }
                "ui_press" => {
                    pressed.fetch_add(1, Ordering::SeqCst);
                    json!({})
                }
                op => panic!("unexpected op: {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let reply = engine::execute(
            "game_shortlist_select",
            &json!({"name":"Youth targets","apply":true}),
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1, "{case} press count");
        if case == "late_stable" {
            let out = reply.unwrap();
            assert_eq!(out["verified"], true);
            assert_eq!(out["changed"], true);
            assert_eq!(out["previous"], "First team");
            assert_eq!(out["active"], "Youth targets");
        } else {
            let err = reply.unwrap_err();
            assert_eq!(err.code, Code::NotConfirmed, "{case}: {err:?}");
            assert!(!err.retryable, "{case} must not be retryable");
            assert!(
                err.next_step.contains("Do not repeat"),
                "{case}: {}",
                err.next_step
            );
        }
    }
}

fn dropdown_tree(active: &str, rows: &[&str], open: bool) -> Vec<Value> {
    let mut nodes = vec![
        el(
            "0/7/0",
            "RecruitmentShortlistTool",
            None,
            &["ReportBody", "MainUIDocument-container"],
        ),
        fake::element(
            "0/7/0/1",
            Some("shortlist-selection-dropdown"),
            "TemplateContainer",
            None,
            &["RecruitmentShortlistTool"],
        ),
        fake::element(
            "0/7/0/1/0",
            Some("inputs-combobox-default-default"),
            "SIDropdown",
            None,
            &["shortlist-selection-dropdown", "RecruitmentShortlistTool"],
        ),
        el(
            "0/7/0/1/0/0",
            "shortlist-name",
            Some(active),
            &[
                "SelectionField",
                "inputs-combobox-default-default",
                "shortlist-selection-dropdown",
            ],
        ),
    ];
    if open {
        for (idx, name) in rows.iter().enumerate() {
            let row = format!("0/22/0/0/1/0/0/0/0/{idx}");
            nodes.push(fake::element(
                &row,
                None,
                "DropdownRow",
                None,
                &["View", "floating-element-root", "FloatingElement"],
            ));
            nodes.push(el(
                &format!("{row}/1/0/0/0/0/0"),
                "shortlist-name",
                Some(name),
                &["View", "floating-element-root", "FloatingElement"],
            ));
        }
    }
    nodes
}

#[test]
fn shortlist_dropdown_lists_switches_and_closes_popup_in_pt_and_en() {
    use crate::reply::Code;
    use std::sync::{Mutex, atomic::AtomicBool};

    for (initial, target) in [
        ("(Predefinida)", "Alvos Sub-21"),
        ("(Default)", "Scoutr Live Test"),
    ] {
        let active = Arc::new(Mutex::new(initial.to_string()));
        let open = Arc::new(AtomicBool::new(false));
        let dd_presses = Arc::new(AtomicUsize::new(0));
        let row_presses = Arc::new(AtomicUsize::new(0));
        let rows_list: Vec<String> = vec![initial.into(), target.into()];

        let active_s = active.clone();
        let open_s = open.clone();
        let dd_s = dd_presses.clone();
        let row_s = row_presses.clone();
        let rows_s = rows_list.clone();

        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let cur = active_s.lock().unwrap().clone();
                    let refs: Vec<&str> = rows_s.iter().map(String::as_str).collect();
                    let nodes = dropdown_tree(&cur, &refs, open_s.load(Ordering::SeqCst));
                    fake::find(&nodes, &q)
                }
                "ui_bindings" => json!({"items":[]}),
                "ui_press" => {
                    let path = q["path"].as_str().unwrap();
                    if path == "0/7/0/1/0" {
                        dd_s.fetch_add(1, Ordering::SeqCst);
                        let was = open_s.load(Ordering::SeqCst);
                        open_s.store(!was, Ordering::SeqCst);
                    } else if let Some(idx) = path
                        .strip_prefix("0/22/0/0/1/0/0/0/0/")
                        .and_then(|s| s.parse::<usize>().ok())
                    {
                        row_s.fetch_add(1, Ordering::SeqCst);
                        *active_s.lock().unwrap() = rows_s[idx].clone();
                        open_s.store(false, Ordering::SeqCst);
                    } else {
                        panic!("unexpected ui_press path: {path}");
                    }
                    json!({})
                }
                op => panic!("unexpected op: {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());

        // 1. Listing from a closed dropdown opens, double-reads, and closes it.
        let listed = engine::execute("game_shortlists_list", &json!({})).unwrap();
        assert_eq!(listed["active"], initial);
        assert_eq!(listed["selectable"], json!([initial, target]));
        assert!(!open.load(Ordering::SeqCst), "list must close popup");
        assert_eq!(dd_presses.load(Ordering::SeqCst), 2);
        assert_eq!(row_presses.load(Ordering::SeqCst), 0);

        // 2. Idempotent selection never opens the dropdown.
        let noop = engine::execute(
            "game_shortlist_select",
            &json!({"name":initial,"apply":true}),
        )
        .unwrap();
        assert_eq!(
            noop,
            json!({"active":initial,"changed":false,"verified":true})
        );
        assert_eq!(dd_presses.load(Ordering::SeqCst), 2);

        // 3. Real switch opens dropdown, presses matching DropdownRow, confirms twice.
        let switched = engine::execute(
            "game_shortlist_select",
            &json!({"name":target,"apply":true}),
        )
        .unwrap();
        assert_eq!(
            switched,
            json!({"previous":initial,"active":target,"changed":true,"verified":true})
        );
        assert!(!open.load(Ordering::SeqCst));
        assert_eq!(dd_presses.load(Ordering::SeqCst), 3);
        assert_eq!(row_presses.load(Ordering::SeqCst), 1);

        // 4. Missing name closes the dropdown it opened and presses no row.
        let missing = engine::execute(
            "game_shortlist_select",
            &json!({"name":"Missing","apply":true}),
        )
        .unwrap_err();
        assert_eq!(missing.code, Code::PreconditionFailed);
        assert!(
            !open.load(Ordering::SeqCst),
            "failed select must close popup"
        );
        assert_eq!(row_presses.load(Ordering::SeqCst), 1);

        // 5. Pre-opened shortlist dropdown switches directly without toggling SIDropdown.
        open.store(true, Ordering::SeqCst);
        let dd_before = dd_presses.load(Ordering::SeqCst);
        let back = engine::execute(
            "game_shortlist_select",
            &json!({"name":initial,"apply":true}),
        )
        .unwrap();
        assert_eq!(
            back,
            json!({"previous":target,"active":initial,"changed":true,"verified":true})
        );
        assert_eq!(dd_presses.load(Ordering::SeqCst), dd_before);
        assert_eq!(row_presses.load(Ordering::SeqCst), 2);
        assert!(!open.load(Ordering::SeqCst));
    }
}

#[test]
fn shortlist_dropdown_refuses_foreign_menu_modal_layer_and_unclosed_popup() {
    use crate::reply::Code;
    use std::sync::atomic::AtomicBool;

    for case in ["foreign_menu", "create_dialog", "mid_modal", "popup_stuck"] {
        let open = Arc::new(AtomicBool::new(case == "foreign_menu"));
        let row_presses = Arc::new(AtomicUsize::new(0));
        let dd_presses = Arc::new(AtomicUsize::new(0));
        let open_s = open.clone();
        let row_s = row_presses.clone();
        let dd_s = dd_presses.clone();

        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => {
                    let is_open = open_s.load(Ordering::SeqCst);
                    let mut nodes = if case == "foreign_menu" {
                        let mut n = dropdown_tree("(Default)", &[], false);
                        n.push(fake::element(
                            "0/22/0/0/1/0/0/0/0/0",
                            None,
                            "DropdownRow",
                            None,
                            &["View", "FloatingElement"],
                        ));
                        n.push(el(
                            "0/22/0/0/1/0/0/0/0/0/1",
                            "text",
                            Some("Clear Shortlist"),
                            &["View", "FloatingElement"],
                        ));
                        n
                    } else {
                        let active = if case == "popup_stuck" && row_s.load(Ordering::SeqCst) > 0 {
                            "Scoutr Live Test"
                        } else {
                            "(Default)"
                        };
                        dropdown_tree(active, &["(Default)", "Scoutr Live Test"], is_open)
                    };
                    if case == "create_dialog" {
                        nodes.push(fake::element(
                            "0/15",
                            Some("ModalDialog"),
                            "VisualElement",
                            None,
                            &["MainUIDocument-container"],
                        ));
                        nodes.push(fake::element(
                            "0/15/0",
                            Some("CreateShortlistDialog"),
                            "Panel",
                            None,
                            &["ModalDialog", "MainUIDocument-container"],
                        ));
                    }
                    if case == "mid_modal" && dd_s.load(Ordering::SeqCst) > 0 {
                        nodes.push(el("0/15/0", "GenericModalDialog", None, &["ModalDialog"]));
                    }
                    fake::find(&nodes, &q)
                }
                "ui_bindings" => json!({"items":[]}),
                "ui_press" => {
                    let path = q["path"].as_str().unwrap();
                    if path == "0/7/0/1/0" {
                        dd_s.fetch_add(1, Ordering::SeqCst);
                        let was = open_s.load(Ordering::SeqCst);
                        open_s.store(!was, Ordering::SeqCst);
                    } else {
                        row_s.fetch_add(1, Ordering::SeqCst);
                        if case != "popup_stuck" {
                            open_s.store(false, Ordering::SeqCst);
                        }
                    }
                    json!({})
                }
                op => panic!("unexpected op: {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());

        if matches!(case, "foreign_menu" | "create_dialog") {
            let list_err = engine::execute("game_shortlists_list", &json!({})).unwrap_err();
            assert_eq!(list_err.code, Code::PreconditionFailed, "{case}");
        }
        let err = engine::execute(
            "game_shortlist_select",
            &json!({"name":"Scoutr Live Test","apply":true}),
        )
        .unwrap_err();
        if case == "popup_stuck" {
            assert_eq!(err.code, Code::NotConfirmed, "{case}: {err:?}");
            assert_eq!(row_presses.load(Ordering::SeqCst), 1);
        } else {
            assert_eq!(err.code, Code::PreconditionFailed, "{case}: {err:?}");
            assert_eq!(row_presses.load(Ordering::SeqCst), 0, "{case} clicked row");
            if case == "create_dialog" {
                assert_eq!(
                    err.details
                        .as_ref()
                        .and_then(|d| d["blocking_dialog"].as_str()),
                    Some("CreateShortlistDialog")
                );
            }
        }
    }
}
#[test]
fn work_permit_native_fallback_reads_typed_fields_in_en_and_pt() {
    for (want, heading, expected_match, native_name, status) in [
        (
            "Test Midfielder",
            "Test Midfielder",
            "exact_title",
            Some("Test Midfielder"),
            "Granted",
        ),
        (
            "Synthetic Striker",
            "<link=\"0\">S. Striker</link>",
            "compatible_abbreviation",
            Some("Synthetic Striker"),
            "Necessita de licença",
        ),
        (
            "S. Striker",
            "S. Striker",
            "compatible_abbreviation",
            Some("Synthetic Middle Striker"),
            "Em análise",
        ),
        (
            "Synthetic Striker",
            "Synthetic Striker",
            "exact_title",
            Some("Synthetic Middle Striker"),
            "Work Permit likely",
        ),
        (
            "Jose Pereira",
            "Jose Pereira",
            "exact_title",
            Some("<style=\"Norml\">José Álvares Pereira</style>"),
            "Licença de Trabalho provável",
        ),
        (
            "J. Pereira",
            "J. Pereira",
            "compatible_abbreviation",
            Some("<link=\"0\">José Álvares Pereira</link>"),
            "Em análise",
        ),
        (
            "Test Midfielder",
            "Test Midfielder",
            "exact_title",
            None,
            "No work permit required",
        ),
    ] {
        let native_hits = Arc::new(AtomicUsize::new(0));
        let hits = native_hits.clone();
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str().unwrap() {
                "ui_find" => fake::find(
                    &[
                        el("0/3/0", "OverviewTitleBar", None, &[]),
                        el(
                            "0/3/0/0/0/0/2/0",
                            "PlayerName",
                            Some(heading),
                            &["Player", "ViewedEntityTypeSwitch"],
                        ),
                        el("0/7/0", "PlayerReport", None, &[]),
                    ],
                    &q,
                ),
                "work_permit_read" => {
                    hits.fetch_add(1, Ordering::SeqCst);
                    json!({
                        "scope": "native_player_report_work_permit",
                        "person_identity": "opaque-person-token",
                        "person_name": native_name,
                        "fields": {
                            "required": false,
                            "non_playing_required": false,
                            "can_view": true,
                            "is_eu_national": true,
                            "gbe_points": 0,
                            "status": status,
                            "esc_slots_empty": 0
                        },
                        "supported_properties": [
                            "RequiresPlayingWorkPermit",
                            "RequiresNonPlayingWorkPermit",
                            "CanViewWorkPermitStatus",
                            "IsEuNational",
                            "BrexitWorkPermitPoints",
                            "WorkPermitStatus",
                            "WorkPermitEscSlotsEmpty"
                        ],
                        "missing_properties": ["eligible_to_sign", "chance", "application_cost", "end_date"],
                        "properties_truncated": false,
                        "verified": true
                    })
                }
                op => panic!("unexpected op: {op}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let out = engine::execute("game_work_permit_read", &json!({"player": want})).unwrap();
        crate::tools::assert_reply_declared("game_work_permit_read", &out);
        assert_eq!(native_hits.load(Ordering::SeqCst), 1);
        assert_eq!(out["requested_player"], want);
        assert_eq!(out["name_match"], expected_match);
        assert_eq!(out["scope"], "native_player_report_work_permit");
        assert_eq!(out["verified"], true);
        // Explicit false and 0 must be preserved as real observed values, not dropped.
        assert_eq!(out["fields"]["required"], json!(false));
        assert_eq!(out["fields"]["non_playing_required"], json!(false));
        assert_eq!(out["fields"]["gbe_points"], json!(0));
        assert_eq!(out["fields"]["esc_slots_empty"], json!(0));
        assert_eq!(out["fields"]["is_eu_national"], json!(true));
        assert_eq!(out["fields"]["status"], json!(status));
        assert_eq!(
            out["not_rendered"],
            json!(["eligible_to_sign", "chance", "application_cost", "end_date"])
        );
    }
}

#[test]
fn work_permit_native_fallback_handles_older_bridge_and_fails_closed_on_drift_or_mismatch() {
    use crate::reply::Code;

    for case in [
        "unknown_op",
        "report_changed",
        "name_mismatch",
        "abbreviated_collision",
        "conflicting_middle",
        "unverified",
        "empty_fields",
        "bridge_error",
    ] {
        let native_called = Arc::new(AtomicUsize::new(0));
        let called = native_called.clone();
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            match q["op"].as_str().unwrap() {
                "ui_find" => {
                    let after_native = called.load(Ordering::SeqCst) > 0;
                    let report_path = if case == "report_changed" && after_native {
                        "0/8/0"
                    } else {
                        "0/7/0"
                    };
                    let heading = match case {
                        "abbreviated_collision" => "S. Striker",
                        "conflicting_middle" => "Synthetic Alpha Striker",
                        _ => "Synthetic Striker",
                    };
                    let nodes = vec![
                        el("0/3/0", "OverviewTitleBar", None, &[]),
                        el(
                            "0/3/0/0/0/0/2/0",
                            "PlayerName",
                            Some(heading),
                            &["Player", "ViewedEntityTypeSwitch"],
                        ),
                        el(report_path, "PlayerReport", None, &[]),
                    ];
                    json!({"id":id,"ok":true,"result":fake::find(&nodes,&q)}).to_string()
                }
                "work_permit_read" => {
                    called.fetch_add(1, Ordering::SeqCst);
                    match case {
                        "unknown_op" => json!({
                            "id": id,
                            "ok": false,
                            "error": "NotSupportedException: unknown op 'work_permit_read'"
                        })
                        .to_string(),
                        "bridge_error" => json!({
                            "id": id,
                            "ok": false,
                            "error": "InvalidOperationException: ambiguous PlayerReport person reference"
                        })
                        .to_string(),
                        _ => {
                            let person_name = match case {
                                "name_mismatch" => Some("Other Defender"),
                                "abbreviated_collision" => Some("Sample Striker"),
                                "conflicting_middle" => Some("Synthetic Beta Striker"),
                                _ => Some("Synthetic Striker"),
                            };
                            let verified = case != "unverified";
                            let fields = if case == "empty_fields" {
                                json!({})
                            } else {
                                json!({"required": true, "gbe_points": 12})
                            };
                            json!({
                                "id": id,
                                "ok": true,
                                "result": {
                                    "scope": "native_player_report_work_permit",
                                    "person_identity": "opaque-person-token",
                                    "person_name": person_name,
                                    "fields": fields,
                                    "supported_properties": ["RequiresPlayingWorkPermit"],
                                    "missing_properties": ["status"],
                                    "properties_truncated": false,
                                    "verified": verified
                                }
                            })
                            .to_string()
                        }
                    }
                }
                op => panic!("unexpected op: {op}"),
            }
        });
        let _e = BridgeEnv::set(s.addr());
        let want = if case == "conflicting_middle" {
            "Synthetic Alpha Striker"
        } else {
            "Synthetic Striker"
        };
        let err = engine::execute("game_work_permit_read", &json!({"player": want})).unwrap_err();
        assert_eq!(native_called.load(Ordering::SeqCst), 1, "{case}");
        match case {
            "unknown_op" | "empty_fields" => {
                assert_eq!(err.code, Code::PreconditionFailed, "{case}");
                assert!(
                    err.message.contains("no visible evidence for this player"),
                    "{case}: {}",
                    err.message
                );
            }
            "report_changed" => {
                assert_eq!(err.code, Code::PreconditionFailed, "{case}");
                assert!(
                    err.message.contains("player report changed during read"),
                    "{case}: {}",
                    err.message
                );
            }
            "name_mismatch" | "abbreviated_collision" | "conflicting_middle" => {
                assert_eq!(err.code, Code::PreconditionFailed, "{case}");
                assert!(
                    err.message.contains("does not match the requested player"),
                    "{case}: {}",
                    err.message
                );
            }
            "unverified" => {
                assert_eq!(err.code, Code::PreconditionFailed, "{case}");
                assert!(
                    err.message.contains("not verified"),
                    "{case}: {}",
                    err.message
                );
            }
            "bridge_error" => {
                assert_eq!(err.code, Code::BackendError, "{case}");
                assert!(
                    err.message
                        .contains("ambiguous PlayerReport person reference"),
                    "{case}: {}",
                    err.message
                );
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn work_permit_refuses_modal_obscuration_before_native_fallback() {
    use crate::reply::Code;

    for case in ["generic_modal", "modal_panel"] {
        let native_called = Arc::new(AtomicUsize::new(0));
        let called = native_called.clone();
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            match q["op"].as_str().unwrap() {
                "ui_find" => {
                    let mut nodes = vec![
                        el("0/3/0", "OverviewTitleBar", None, &[]),
                        el(
                            "0/3/0/0/0/0/2/0",
                            "PlayerName",
                            Some("Synthetic Striker"),
                            &["Player", "ViewedEntityTypeSwitch"],
                        ),
                        el("0/7/0", "PlayerReport", None, &[]),
                    ];
                    if case == "generic_modal" {
                        nodes.push(el("0/15/0", "GenericModalDialog", None, &["ModalDialog"]));
                    } else {
                        nodes.push(fake::element(
                            "0/15",
                            Some("ModalDialog"),
                            "VisualElement",
                            None,
                            &["MainUIDocument-container"],
                        ));
                        nodes.push(fake::element(
                            "0/15/0",
                            Some("BlockingOverlayDialog"),
                            "Panel",
                            None,
                            &["ModalDialog", "MainUIDocument-container"],
                        ));
                    }
                    json!({"id":id,"ok":true,"result":fake::find(&nodes,&q)}).to_string()
                }
                "work_permit_read" => {
                    called.fetch_add(1, Ordering::SeqCst);
                    panic!("work_permit_read must not run while {case} obscures PlayerReport");
                }
                op => panic!("unexpected op: {op}"),
            }
        });
        let _e = BridgeEnv::set(s.addr());
        let err = engine::execute(
            "game_work_permit_read",
            &json!({"player": "Synthetic Striker"}),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::PreconditionFailed, "{case}");
        assert!(
            err.message.contains("modal obscures"),
            "{case}: {}",
            err.message
        );
        let expected_dialog = if case == "generic_modal" {
            "GenericModalDialog"
        } else {
            "BlockingOverlayDialog"
        };
        assert_eq!(
            err.details
                .as_ref()
                .and_then(|d| d["blocking_dialog"].as_str()),
            Some(expected_dialog),
            "{case}"
        );
        assert_eq!(native_called.load(Ordering::SeqCst), 0, "{case}");
    }
}

#[test]
fn work_permit_skips_native_fallback_on_visible_fields_identity_error_or_conflict() {
    for case in ["visible", "wrong_player", "conflicting_ui"] {
        let native_called = Arc::new(AtomicUsize::new(0));
        let called = native_called.clone();
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let id = id_of(line);
            match q["op"].as_str().unwrap() {
                "ui_find" => {
                    let mut nodes = vec![
                        el("0", "PlayerReport", None, &[]),
                        el("0/0", "PlayerName", Some("Synthetic Striker"), &[]),
                    ];
                    match case {
                        "visible" => {
                            nodes.push(el("0/1", "WorkPermitStatus", Some("Granted"), &[]));
                        }
                        "conflicting_ui" => {
                            nodes.push(el("0/1", "WorkPermitStatus", Some("Granted"), &[]));
                            nodes.push(el("0/2", "WorkPermitStatus", Some("Denied"), &[]));
                        }
                        _ => {}
                    }
                    json!({"id":id,"ok":true,"result":fake::find(&nodes,&q)}).to_string()
                }
                "work_permit_read" => {
                    called.fetch_add(1, Ordering::SeqCst);
                    panic!("work_permit_read must not be called for {case}");
                }
                op => panic!("unexpected op: {op}"),
            }
        });
        let _e = BridgeEnv::set(s.addr());
        let target = if case == "wrong_player" {
            "Other Defender"
        } else {
            "Synthetic Striker"
        };
        let res = engine::execute("game_work_permit_read", &json!({"player": target}));
        if case == "visible" {
            let out = res.unwrap();
            crate::tools::assert_reply_declared("game_work_permit_read", &out);
            assert_eq!(out["scope"], "visible_player_report");
            assert_eq!(out["fields"]["status"], "Granted");
        } else {
            assert!(res.is_err(), "{case}");
        }
        assert_eq!(native_called.load(Ordering::SeqCst), 0, "{case}");
    }
}

#[test]
fn expiring_contracts_scrolls_virtualised_table_beyond_first_page_and_reports_truncation() {
    use std::sync::Mutex;
    let offset = Arc::new(Mutex::new(0.0_f64));
    let off = offset.clone();
    let s = ScriptedServer::start(move |line| {
        let q: Value = serde_json::from_str(line).unwrap();
        let result = match q["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match": false}),
            "ui_find" => {
                let off = *off.lock().unwrap();
                let mut nodes = vec![
                    el("0", "PlayerSearchReport", None, &[]),
                    el("0/1", "playertable", None, &[]),
                    fake::element("0/1/scroll", None, "SIScrollView", None, &["playertable"]),
                ];
                let rows: &[(&str, &str, &str)] = if off < 300.0 {
                    &[("First Page", "Rival", "2027-02-01")]
                } else {
                    &[
                        ("First Page", "Rival", "2027-02-01"),
                        ("Second Page", "Other", "2027-03-01"),
                    ]
                };
                for (ix, (name, club, expiry)) in rows.iter().enumerate() {
                    for (col, id, val, anc) in [
                        (
                            0,
                            "primary-text",
                            *name,
                            &["player-name-button-template"][..],
                        ),
                        (1, "ClubName", *club, &[][..]),
                        (2, "DivisionName", "Liga", &[][..]),
                        (3, "ContractEndDate", *expiry, &[][..]),
                    ] {
                        nodes.push(el(
                            &format!("0/1/2/0/0/{ix}/{col}/text"),
                            id,
                            Some(val),
                            anc,
                        ));
                    }
                }
                fake::find(&nodes, &q)
            }
            "ui_set_value" => {
                assert_eq!(q["path"], "0/1/scroll");
                *offset.lock().unwrap() = q["value"].as_f64().unwrap();
                json!({"value": q["value"], "max": 900.0})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _e = BridgeEnv::set(s.addr());
    let out = engine::execute(
        "game_expiring_contracts_read",
        &json!({"league": "Liga", "managed_club": "Arsenal", "as_of": "2027-01-01", "max_pages": 2}),
    )
    .unwrap();
    assert_eq!(out["pages_scanned"], 2);
    assert_eq!(out["observed"], 3);
    assert_eq!(out["truncated"], true);
    assert_eq!(out["scroll_max"], 900.0);
    let names: Vec<_> = out["players"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["player"].clone())
        .collect();
    assert_eq!(names, vec![json!("First Page"), json!("Second Page")]);
}

#[test]
fn expiring_contracts_switches_to_fm27_contract_view_and_reads_club_link_and_end_date_text() {
    use std::sync::{Arc, Mutex};
    for (view_label, opt_lang) in [("Contract", "en"), ("Contrato", "pt")] {
        let state = Arc::new(Mutex::new((false, false)));
        let st = state.clone();
        let s = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let mut guard = st.lock().unwrap();
            let (dd_open, contract_view) = &mut *guard;
            let res = match q["op"].as_str().unwrap() {
                "ui_find" => {
                    let mut nodes = vec![
                        el("0/7", "PlayerSearchReport", None, &[]),
                        el("0/7/1", "ViewDropdown", None, &["PlayerSearchReport"]),
                        el("0/7/2", "playertable", None, &["PlayerSearchReport"]),
                        el(
                            "0/7/2/2/0/0/0/2/0",
                            "primary-text",
                            Some("Mauro Icardi"),
                            &["player-name-button-template", "playertable"],
                        ),
                        el(
                            "0/7/2/2/0/0/1/2/0",
                            "primary-text",
                            Some("Bukayo Saka"),
                            &["player-name-button-template", "playertable"],
                        ),
                    ];
                    if *contract_view {
                        nodes.extend([
                            el(
                                "0/7/2/2/0/0/0/3/0",
                                "primary-text",
                                Some("Boca Juniors"),
                                &["ClubLink", "playertable"],
                            ),
                            el(
                                "0/7/2/2/0/0/0/7/0",
                                "end-date-text",
                                Some("31/12/2027"),
                                &["hasenddate-visible", "playertable"],
                            ),
                            el(
                                "0/7/2/2/0/0/1/3/0",
                                "primary-text",
                                Some("Arsenal"),
                                &["ClubLink", "playertable"],
                            ),
                            el(
                                "0/7/2/2/0/0/1/7/0",
                                "end-date-text",
                                Some("31/12/2027"),
                                &["hasenddate-visible", "playertable"],
                            ),
                        ]);
                    }
                    if *dd_open {
                        nodes.push(el("0/22", "FloatingElement", None, &[]));
                        nodes.push(el("0/22/0", "text", Some(view_label), &["FloatingElement"]));
                    }
                    fake::find(&nodes, &q)
                }
                "ui_press" => {
                    match q["path"].as_str().unwrap() {
                        "0/7/1" => *dd_open = true,
                        "0/22/0" => {
                            *dd_open = false;
                            *contract_view = true;
                        }
                        other => panic!("unexpected press {other}"),
                    }
                    json!({})
                }
                "translations" => json!({"strings": {}}),
                other => panic!("unexpected op {other}"),
            };
            json!({"id": id_of(line), "ok": true, "result": res}).to_string()
        });
        let _e = BridgeEnv::set(s.addr());
        let out = engine::execute(
            "game_expiring_contracts_read",
            &json!({"managed_club": "Arsenal", "as_of": "2027-06-30", "months": 12, "date_order": "dmy"}),
        )
        .unwrap_or_else(|e| panic!("{opt_lang}: {e:?}"));
        assert_eq!(out["view_switched"], json!(true), "{opt_lang}");
        assert_eq!(out["observed"], json!(2), "{opt_lang}");
        assert_eq!(out["unclassified"], json!(0), "{opt_lang}");
        assert_eq!(out["players"].as_array().unwrap().len(), 1, "{opt_lang}");
        assert_eq!(
            out["players"][0]["player"],
            json!("Mauro Icardi"),
            "{opt_lang}"
        );
        assert_eq!(
            out["players"][0]["club"],
            json!("Boca Juniors"),
            "{opt_lang}"
        );
        assert_eq!(
            out["players"][0]["contract_end"],
            json!("2027-12-31"),
            "{opt_lang}"
        );
    }
}
