//! Bilingual, synthetic UI protocol fixtures. The game is not needed or contacted.
use crate::{
    engine,
    game::{
        bridge::tests::{BridgeEnv, ScriptedServer, id_of},
        ui::fake,
    },
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
fn node(path: &str, name: &str, text: Option<&str>) -> Value {
    fake::element(
        path,
        Some(name),
        if text.is_some() {
            "SIText"
        } else {
            "VisualElement"
        },
        text,
        &[],
    )
}
fn btn(path: &str, id: &str) -> Value {
    fake::element(path, Some(id), "SIButton", None, &[])
}
fn fx(
    build: impl Fn(usize) -> Vec<Value> + Send + 'static,
    press: Vec<(&'static str, &'static str)>,
) -> (ScriptedServer, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let ct = hits.clone();
    (
        ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let step = ct.load(Ordering::SeqCst);
            let result = match q["op"].as_str().unwrap() {
                "game_state" => json!({"is_live_match":false}),
                "ui_find" => fake::find(&build(step), &q),
                "ui_bindings" => json!({"items":q["paths"].as_array().unwrap().iter().map(|p|{
                let es=press.iter().filter(|(path,e)|!e.is_empty()&&p==path).map(|(_,ev)|json!({"event_name":ev})).collect::<Vec<_>>();
                json!({"path":p,"events":es})
            }).collect::<Vec<_>>()}),
                "ui_press" => {
                    assert!(step < press.len());
                    assert_eq!(q["path"], press[step].0);
                    ct.fetch_add(1, Ordering::SeqCst);
                    json!({})
                }
                other => panic!("unexpected operation: {other}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        }),
        hits,
    )
}
fn call(name: &str, args: Value) -> crate::reply::ToolResult {
    engine::execute(name, &args)
}
#[test]
fn follow_reads_same_profile_on_both_sides_and_skips_idempotently() {
    for (name, follow) in [("João Silva", true), ("Lee Smith", false)] {
        let (s, n) = fx(
            move |step| {
                vec![
                    node("0", "PlayerReport", None),
                    node("0/1", "PlayerName", Some(name)),
                    node("0/4", "FrameActions", None),
                    btn(
                        "0/4/2",
                        if (step == 0) == follow {
                            "FollowPlayerButton"
                        } else {
                            "UnfollowPlayerButton"
                        },
                    ),
                ]
            },
            vec![("0/4/2", "")],
        );
        let _e = BridgeEnv::set(s.addr());
        let args = |apply| json!({"player":name,"action":if follow{"follow"}else{"unfollow"},"apply":apply});
        assert_eq!(
            call("game_player_follow", args(false)).unwrap()["dry_run"],
            true
        );
        assert_eq!(
            call("game_player_follow", args(true)).unwrap()["changed"],
            true
        );
        assert_eq!(
            call("game_player_follow", args(true)).unwrap()["changed"],
            false
        );
        assert_eq!(n.load(Ordering::SeqCst), 1);
    }
}
#[test]
fn missing_wrong_hidden_or_duplicate_profile_never_clicks() {
    for variant in 0..4 {
        let (s, ct) = fx(
            move |_| {
                let mut ns = vec![
                    node("0", "PlayerReport", None),
                    node("0/1", "PlayerName", Some("Miguel")),
                    btn("0/4/2", "FollowPlayerButton"),
                    node("0/4", "FrameActions", None),
                ];
                if variant == 0 {
                    ns.clear()
                } else if variant == 1 {
                    ns[1]["text"] = json!("Alex")
                } else if variant == 2 {
                    ns[2]["shown"] = json!(false)
                } else {
                    ns.push(node("0/3", "PlayerName", Some("Miguel")))
                }
                ns
            },
            vec![],
        );
        let _e = BridgeEnv::set(s.addr());
        assert!(
            call(
                "game_player_follow",
                json!({"action":"follow","player":"Miguel","apply":true})
            )
            .is_err()
        );
        assert_eq!(ct.load(Ordering::SeqCst), 0)
    }
}
fn row(ns: &mut Vec<Value>, base: &str, entity: &str, name: &str) {
    ns.push(node(base, "TableRow", None));
    ns.push(node(&format!("{base}/0"), entity, Some(name)));
}
#[test]
fn affiliate_propose_is_not_reported_as_an_active_partnership() {
    for club in ["Estrela", "Forest"] {
        let (s, ct) = fx(
            move |n| {
                let mut ns = vec![
                    node("0", "ClubAffiliatesCard", None),
                    node("0/1", "AffiliateCandidates", None),
                    node("0/2", "PendingAffiliates", None),
                ];
                row(&mut ns, "0/1/0", "ClubName", club);
                ns.push(btn("0/1/0/1", "action"));
                if n > 0 {
                    row(&mut ns, "0/2/1", "ClubName", club)
                }
                ns
            },
            vec![("0/1/0/1", "EventFmxProposeAffiliateLink")],
        );
        let _e = BridgeEnv::set(s.addr());
        let a = json!({"action":"propose","club":club,"apply":true});
        assert_eq!(
            call("game_affiliates_manage", a.clone()).unwrap()["state"],
            "proposed"
        );
        assert_eq!(call("game_affiliates_manage", a).unwrap()["changed"], false);
        assert_eq!(ct.load(Ordering::SeqCst), 1)
    }
}
#[test]
fn cancellation_needs_explicit_ack_and_dialog_names_same_club() {
    for (club, other, wrong) in [
        ("Braga", "Porto", false),
        ("Braga", "Porto", true),
        ("Leeds", "Hull", false),
    ] {
        let (s, ct) = fx(
            move |n| {
                let mut ns = vec![
                    node("0", "ClubAffiliatesCard", None),
                    node("0/1", "ActiveAffiliates", None),
                    node(
                        "0/1/5",
                        "AffiliateCount",
                        Some(if n < 2 { "2" } else { "1" }),
                    ),
                ];
                row(&mut ns, "0/1/1", "ClubName", other);
                if n < 2 {
                    row(&mut ns, "0/1/0", "ClubName", club);
                    ns.push(btn("0/1/0/1", "cancel"))
                }
                if n == 1 {
                    ns.extend([
                        node("1", "CancelAffiliateLinkDialog", None),
                        node("1/0", "TargetName", Some(if wrong { other } else { club })),
                        btn("1/1", "confirm"),
                    ]);
                }
                ns
            },
            vec![
                ("0/1/0/1", "EventFmxAffiliateCancelLink"),
                ("1/1", "EventFmxAffiliateCancelLinkConfirm"),
            ],
        );
        let _e = BridgeEnv::set(s.addr());
        assert_eq!(
            call("game_affiliates_manage", json!({})).unwrap()["affiliates"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let mut a = json!({"action":"cancel","club":club,"apply":true});
        assert!(call("game_affiliates_manage", a.clone()).is_err());
        assert_eq!(ct.load(Ordering::SeqCst), 0);
        a["confirm_cancel"] = json!(true);
        assert_eq!(call("game_affiliates_manage", a).is_ok(), !wrong);
        assert_eq!(ct.load(Ordering::SeqCst), if wrong { 1 } else { 2 });
    }
}
#[test]
fn staged_league_requires_exclusive_batch_and_positive_schedule() {
    for (league, pending_other) in [
        ("Liga Portugal", false),
        ("Championship", false),
        ("Championship", true),
    ] {
        let (s, ct) = fx(
            move |n| {
                let mut ns = vec![
                    node("0", "AddRemoveLeaguesCard", None),
                    node("0/0", "AvailableLeagues", None),
                    node("0/1", "PendingLeagueChanges", None),
                    node(
                        "0/1/4",
                        "PendingCount",
                        Some(if n == 1 || pending_other { "1" } else { "0" }),
                    ),
                    node("0/2", "ScheduledLeagues", None),
                    btn("0/3", "confirm"),
                ];
                row(&mut ns, "0/0/0", "LeagueName", league);
                ns.push(btn("0/0/0/1", "add"));
                if pending_other || n == 1 {
                    row(
                        &mut ns,
                        "0/1/0",
                        "LeagueName",
                        if pending_other { "Other" } else { league },
                    );
                    ns.push(node("0/1/0/1", "PendingAddition", None))
                }
                if n == 2 {
                    row(&mut ns, "0/2/0", "LeagueName", league)
                } else {
                    ns.push(node("0/2/0", "EmptyState", None))
                }
                ns
            },
            vec![
                ("0/0/0/1", "EventFmxAddLeague"),
                ("0/3", "EventFmxConfirmAddRemoveLeagues"),
            ],
        );
        let _e = BridgeEnv::set(s.addr());
        assert_eq!(
            call("game_playable_leagues_manage", json!({})).unwrap()["available"],
            json!([league])
        );
        let a = json!({"action":"add","league":league,"apply":true});
        assert_eq!(
            call("game_playable_leagues_manage", a.clone()).is_ok(),
            !pending_other
        );
        if !pending_other {
            assert_eq!(
                call("game_playable_leagues_manage", a).unwrap()["changed"],
                false
            )
        }
        assert_eq!(ct.load(Ordering::SeqCst), if pending_other { 0 } else { 2 })
    }
}

#[test]
fn visible_opponent_report_preserves_rows_and_excludes_hidden_and_unrelated_text() {
    for (player, role, style) in [
        ("Gonçalo", "Avançado", "Pressão alta"),
        ("Harry", "Forward", "High press"),
    ] {
        let (s, _) = fx(
            move |_| {
                let mut ns = vec![
                    node("0", "TeamReportSite", None),
                    node("0/2/7", "PlayerRow", None),
                    fake::element(
                        "0/2/7/0/4",
                        Some("Name"),
                        "SIText",
                        Some(player),
                        &["PlayerRow", "ExpectedXI"],
                    ),
                    fake::element(
                        "0/2/7/3/5/0",
                        Some("Role"),
                        "SIText",
                        Some(role),
                        &["PlayerRow", "ExpectedXI"],
                    ),
                    fake::element(
                        "0/3",
                        Some("ExpectedTacticalStyle"),
                        "SIText",
                        Some(style),
                        &[],
                    ),
                    fake::element(
                        "0/7",
                        Some("FormationAnalysis"),
                        "SIText",
                        Some("secret"),
                        &[],
                    ),
                ];
                ns.last_mut().unwrap()["shown"] = json!(false);
                ns
            },
            vec![],
        );
        let _e = BridgeEnv::set(s.addr());
        let v = call("game_opponent_report_read", json!({})).unwrap();
        let xi = &v["sections"]["expected_xi"];
        assert_eq!(xi.as_array().unwrap().len(), 1);
        assert_eq!(xi[0]["cells"][0]["value"], player);
        assert_eq!(xi[0]["observed"]["player"], player);
        assert_eq!(xi[0]["observed"]["role"], role);
        assert_eq!(xi[0]["cells"][1]["value"], role);
        assert_eq!(
            v["sections"]["tactical_style"][0]["cells"][0]["value"],
            style
        );
        assert!(!v.to_string().contains("secret"));
        assert!(
            v["not_rendered"]
                .as_array()
                .unwrap()
                .contains(&json!("formations"))
        );
    }
}
#[test]
fn projections_distinguish_five_years_partial_and_unknown_debt() {
    for (n, amount, net, gap) in [
        (5, "2,4 M €", Some("0 €"), false),
        (2, "£2.4M", None, false),
        (5, "£7M", None, true),
    ] {
        let (s, _) = fx(
            move |_| {
                let mut ns = vec![node("0", "ClubFinancesCard", None)];
                for y in 0..n {
                    let r = format!("0/1/{y}");
                    ns.push(node(&r, "ProjectionRow", None));
                    for (suffix, id, value) in [
                        (
                            "0/2",
                            "Year",
                            format!("{}", 2027 + y + usize::from(gap && y >= 2)),
                        ),
                        ("1/2/3", "ProjectedBalance", amount.into()),
                    ] {
                        ns.push(fake::element(
                            &format!("{r}/{suffix}"),
                            Some(id),
                            "SIText",
                            Some(&value),
                            &["ProjectionRow", "FinanceProjectionsTable"],
                        ));
                    }
                }
                if let Some(debt) = net {
                    ns.push(node("0/7", "NetDebtValue", Some(debt)))
                }
                ns
            },
            vec![],
        );
        let _e = BridgeEnv::set(s.addr());
        let v = call("game_finances_projection_read", json!({})).unwrap();
        assert_eq!(v["annual"].as_array().unwrap().len(), n);
        assert_eq!(v["annual"][0]["year"], "2027");
        assert_eq!(v["annual"][0]["balance"], amount);
        assert_eq!(v["complete_five_years"], n == 5 && !gap);
        assert_eq!(v["net_debt"], json!(net));
        assert!(v["transfer_debt"].is_null())
    }
}
#[test]
fn absent_or_ambiguous_reports_fail_without_any_dispatch() {
    for second in [false, true] {
        let (s, ct) = fx(
            move |_| {
                let mut ns = vec![
                    node("1", "ClubFinancesCard", None),
                    node("1/1", "NetDebtValue", Some("0")),
                    node("1/2", "NetDebtValue", Some("5")),
                ];
                if second {
                    ns.extend([
                        node("0", "TeamReportSite", None),
                        node("2", "TeamReportSite", None),
                    ])
                }
                ns
            },
            vec![],
        );
        let _e = BridgeEnv::set(s.addr());
        for name in ["game_opponent_report_read", "game_finances_projection_read"] {
            assert!(call(name, json!({})).is_err())
        }
        assert_eq!(ct.load(Ordering::SeqCst), 0)
    }
}

#[test]
fn report_content_uses_its_detached_title_bar_not_a_roster_name() {
    for (want, other, follow) in [
        ("Diogo Costa", "Diogo Jota", true),
        ("John Smith", "John Doe", false),
    ] {
        let (s, n) = fx(
            move |step| {
                vec![
                    node("0/6/0", "PlayerReport", None),
                    node("0/3", "TitleBar", None),
                    node("0/6/0/1", "PlayerHeaderName", Some(want)),
                    node("0/3/0", "PlayerName", Some(want)),
                    node("0/3/1", "FrameActions", None),
                    btn(
                        "0/3/1/1",
                        if (step == 0) == follow {
                            "FollowPlayerButton"
                        } else {
                            "UnfollowPlayerButton"
                        },
                    ),
                    node("0/7/2", "PlayerName", Some(other)),
                ]
            },
            vec![("0/3/1/1", "")],
        );
        let _env = BridgeEnv::set(s.addr());
        let action = if follow { "follow" } else { "unfollow" };
        let wrong = call(
            "game_player_follow",
            json!({"player":other,"action":action,"apply":true}),
        )
        .unwrap_err();
        assert_eq!(wrong.code, crate::reply::Code::PreconditionFailed);
        assert_eq!(n.load(Ordering::SeqCst), 0);
        let ok = call(
            "game_player_follow",
            json!({"player":want,"action":action,"apply":true}),
        )
        .unwrap();
        assert_eq!(ok["verified"], true);
        assert_eq!(n.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn ambiguous_detached_profile_headers_do_not_dispatch() {
    let (s, hits) = fx(
        |_| {
            vec![
                node("0/6/0", "PlayerReport", None),
                node("0/3", "TitleBar", None),
                node("0/3/0", "PlayerName", Some("Diogo Costa")),
                node("0/3/1", "FrameActions", None),
                btn("0/3/1/0", "FollowPlayerButton"),
                node("0/4", "TitleBar", None),
                node("0/4/0", "PlayerName", Some("Diogo Costa")),
            ]
        },
        vec![],
    );
    let _env = BridgeEnv::set(s.addr());
    assert!(
        call(
            "game_player_follow",
            json!({"player":"Diogo Costa","action":"follow","apply":true})
        )
        .is_err()
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

// #286 reported these two panels, but not the title child; exercise supported
// structural forms without claiming the fixtures are game captures.
#[test]
fn overview_title_bar_resolves_subject_and_reads_back_once_pt_en() {
    for (want, other, label, title_name, follow) in [
        ("Diogo Costa", "Rui Silva", "Continuar", "text", true),
        (
            "Jordan Pickford",
            "Dean Henderson",
            "Continue",
            "title",
            false,
        ),
    ] {
        let (server, hits) = fx(
            move |step| {
                vec![
                    node("0/8", "PlayerReport", None),
                    node("0/8/1", "PlayerHeaderName", Some(want)),
                    node("0/2", "OverviewTitleBar", None),
                    fake::element(
                        "0/2/0/1",
                        Some(title_name),
                        "SIText",
                        Some(&format!("<b>{want}</b>")),
                        &["title", "OverviewTitleBar"],
                    ),
                    btn("0/2/3", "ContinueButton"),
                    node("0/2/3/0", "title", Some(label)),
                    node("0/2/7", "FrameActions", None),
                    btn(
                        "0/2/7/0",
                        if (step == 0) == follow {
                            "FollowPlayerButton"
                        } else {
                            "UnfollowPlayerButton"
                        },
                    ),
                    node("0/9/0", "PlayerName", Some(other)),
                ]
            },
            vec![("0/2/7/0", "")],
        );
        let _env = BridgeEnv::set(server.addr());
        let action = if follow { "follow" } else { "unfollow" };
        let request = |player, apply| json!({"player":player,"action":action,"apply":apply});
        assert_eq!(
            call("game_player_follow", request(want, false)).unwrap()["dry_run"],
            true
        );
        assert!(call("game_player_follow", request(other, true)).is_err());
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        let result = call("game_player_follow", request(want, true)).unwrap();
        assert_eq!(result["verified"], true);
        assert_eq!(result["following"], follow);
        assert_eq!(
            call("game_player_follow", request(want, true)).unwrap()["changed"],
            false
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn unproven_detached_overview_identity_never_dispatches() {
    for variant in [
        "generic",
        "ambiguous",
        "hidden",
        "conflicting",
        "another-document",
        "breadcrumb",
        "detached-only",
    ] {
        let (server, hits) = fx(
            move |_| {
                let mut title = node("0/2/0", "title", Some("Diogo Costa"));
                let mut nodes = vec![
                    node("0/8", "PlayerReport", None),
                    node("0/2", "OverviewTitleBar", None),
                    node("0/8/1", "FrameActions", None),
                    btn("0/8/1/0", "FollowPlayerButton"),
                ];
                match variant {
                    "generic" => title["name"] = json!("text"),
                    "ambiguous" => nodes.push(node("0/2/6", "title", Some("Diogo Jota"))),
                    "hidden" => title["shown"] = json!(false),
                    "conflicting" => {
                        nodes.push(node("0/8/2", "PlayerHeaderName", Some("Diogo Jota")))
                    }
                    "another-document" => nodes[1]["path"] = json!("1/2"),
                    "detached-only" => {}
                    "breadcrumb" => title["ancestors"] = json!(["Breadcrumb", "OverviewTitleBar"]),
                    _ => unreachable!(),
                }
                nodes.push(title);
                nodes
            },
            vec![],
        );
        let _env = BridgeEnv::set(server.addr());
        assert!(
            call(
                "game_player_follow",
                json!({"player":"Diogo Costa","action":"follow","apply":true})
            )
            .is_err(),
            "{variant}"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 0, "{variant}");
    }
}

#[test]
fn report_owned_full_identity_and_control_outweigh_an_unrelated_bar_in_pt_and_en() {
    for (name, background, use_container) in [
        ("Diogo Costa", "National Pool", false),
        ("Diogo Costa", "D. Costa", true),
        ("Rui Silva", "Portal", true),
    ] {
        let (s, hits) = fx(
            move |step| {
                let mut xs = vec![
                    node("0/8", "PlayerReport", None),
                    node("0/2", "OverviewTitleBar", None),
                    node("0/2/0", "title", Some(background)),
                    node("0/2/1", "FrameActions", None),
                    btn("0/2/1/0", "FollowPlayerButton"),
                    node("0/8/3", "PlayerHeaderActions", None),
                    btn(
                        "0/8/3/0",
                        if step == 0 {
                            "FollowPlayerButton"
                        } else {
                            "UnfollowPlayerButton"
                        },
                    ),
                ];
                if use_container {
                    xs.push(node("0/8/2", "PlayerName", None));
                    xs.push(node("0/8/2/0", "text", Some(name)));
                } else {
                    xs.push(node("0/8/2", "PlayerReportHeader", None));
                    xs.push(node("0/8/2/0", "title", Some(name)));
                }
                xs
            },
            vec![("0/8/3/0", "")],
        );
        let _env = BridgeEnv::set(s.addr());
        let args = |p, apply| json!({"player":p,"action":"follow","apply":apply});
        assert_eq!(
            call("game_player_follow", args(name, false)).unwrap()["dry_run"],
            true
        );
        assert!(call("game_player_follow", args("Daniel Costa", true)).is_err());
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        let done = call("game_player_follow", args(name, true)).unwrap();
        assert_eq!(done["verified"], true);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn initials_or_another_players_row_are_not_a_report_identity() {
    for (initial, roster) in [(true, false), (false, true), (true, true)] {
        let (s, hits) = fx(
            move |_| {
                let mut xs = vec![
                    node("0/8", "PlayerReport", None),
                    node("0/2", "OverviewTitleBar", None),
                    node("0/2/0", "title", Some("Diogo Costa")),
                    node("0/8/3", "PlayerHeaderActions", None),
                    btn("0/8/3/0", "FollowPlayerButton"),
                ];
                if initial {
                    xs.push(node("0/8/1", "PlayerName", Some("D. Costa")));
                }
                if roster {
                    xs.push(node("0/8/6", "TableRow", None));
                    xs.push(node("0/8/6/0", "PlayerName", Some("Diogo Costa")));
                }
                xs
            },
            vec![],
        );
        let _env = BridgeEnv::set(s.addr());
        assert!(
            call(
                "game_player_follow",
                json!({"player":"Diogo Costa","action":"follow","apply":true})
            )
            .is_err()
        );
        assert!(
            call(
                "game_player_follow",
                json!({"player":"D. Costa","action":"follow","apply":true})
            )
            .is_err()
        );
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn captured_short_overview_name_and_bookmark_cannot_follow_or_unfollow() {
    for (name, short) in [("Diogo Costa", "D. Costa"), ("Daniel Costa", "D. Costa")] {
        let (s, hits) = fx(
            move |_| {
                vec![
                    node("0/7/0", "PlayerReport", None),
                    node("0/3/0", "OverviewTitleBar", None),
                    fake::element(
                        "0/3/0/0/0/0/2/0",
                        Some("PlayerName"),
                        "SIText",
                        Some(short),
                        &["Player", "ViewedEntityTypeSwitch", "PhoneSwitch"],
                    ),
                    btn("0/3/0/0/0/0/2/1", "BookmarkButton"),
                    node(
                        "0/7/0/2/0",
                        "title",
                        Some(if name == "Diogo Costa" {
                            "Posições"
                        } else {
                            "Positions"
                        }),
                    ),
                ]
            },
            vec![],
        );
        let _env = BridgeEnv::set(s.addr());
        for action in ["follow", "unfollow"] {
            let err = call(
                "game_player_follow",
                json!({
                    "player":name,"action":action,"apply":true
                }),
            )
            .unwrap_err();
            assert!(
                err.message
                    .contains("does not show a unique full player identity")
            );
            assert!(err.next_step.contains("BookmarkButton"));
        }
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn report_switched_after_click_is_not_a_follow_receipt() {
    let (s, hits) = fx(
        |step| {
            vec![
                node("0/8", "PlayerReport", None),
                node(
                    "0/8/1",
                    "PlayerHeaderName",
                    Some(if step == 0 {
                        "Diogo Costa"
                    } else {
                        "Daniel Costa"
                    }),
                ),
                node("0/8/3", "PlayerHeaderActions", None),
                btn(
                    "0/8/3/0",
                    if step == 0 {
                        "FollowPlayerButton"
                    } else {
                        "UnfollowPlayerButton"
                    },
                ),
            ]
        },
        vec![("0/8/3/0", "")],
    );
    let _env = BridgeEnv::set(s.addr());
    assert!(
        call(
            "game_player_follow",
            json!({"player":"Diogo Costa","action":"follow","apply":true})
        )
        .is_err()
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}
