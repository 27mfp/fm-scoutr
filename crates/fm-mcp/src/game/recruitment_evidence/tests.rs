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
