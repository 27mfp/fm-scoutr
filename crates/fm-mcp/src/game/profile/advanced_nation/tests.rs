use super::*;
use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
use crate::game::ui::fake::{element, find as find_fixture};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct State {
    tab: bool,
    popup: bool,
    button_row: bool,
    extra_button: bool,
    stale_continent: bool,
    europe: bool,
    selected: bool,
    stale_header: bool,
    duplicate: bool,
    missing_own_radio: bool,
    truncated: bool,
    quick: bool,
    stage: u8,
    presses: Vec<String>,
}
impl State {
    fn elements(&self, pt: bool) -> Vec<Value> {
        let el = element;
        if self.stage == 1 {
            let mut active = el("0/profile/0", None, "SIRadioButton", None, &[]);
            active["value"] = json!("true");
            return vec![
                active,
                el(
                    "0/profile/0/name",
                    Some(PROFILE_FIRST_NAME),
                    "SIText",
                    Some("Marta"),
                    &[],
                ),
                el(
                    "0/profile/start",
                    Some(NEXT_BUTTON),
                    "SIButton",
                    None,
                    &[START_GAME_ANCESTOR, START_CAREER_ANCESTOR],
                ),
            ];
        }
        let mut v = vec![
            el(
                "0/tab/n",
                Some("NationTabButton"),
                "SIButton",
                None,
                &["NationVisible", "TabButtons"],
            ),
            el(
                "0/tab/mixed",
                Some("ClubAndNationTabButton"),
                "SIButton",
                None,
                &["TabButtons"],
            ),
        ];
        if !self.tab {
            return v;
        }
        let country = if self.europe {
            "Portugal"
        } else if pt {
            "Marrocos"
        } else {
            "Morocco"
        };
        let continent = if self.europe {
            if pt { "Europa" } else { "Europe" }
        } else if pt {
            "África"
        } else {
            "Africa"
        };
        let table = "0/root/table";
        v.extend([
            el(
                "0/root",
                Some(VARIABLES),
                "VisualElement",
                None,
                &["IsUnemployed", "AdvancedSNationContent"],
            ),
            el(
                "0/root/drop",
                None,
                "SIDropdown",
                None,
                &["SelectedleagueDropdown", VARIABLES],
            ),
            el(
                "0/root/drop/text",
                Some("Continent"),
                "SIText",
                Some(continent),
                &["Label", "SelectionField"],
            ),
            el(table, None, "StreamedTable", None, &["Table", VARIABLES]),
            el(
                "0/next/n",
                Some("buttons-button-primary-default"),
                "SIButton",
                None,
                &["NationNext", "NavButtons"],
            ),
            el(
                "0/next/c",
                Some("buttons-button-primary-default"),
                "SIButton",
                None,
                &["ClubNext", "NavButtons"],
            ),
            el(
                "0/unrelated/text",
                Some("NationName"),
                "SIText",
                Some(country),
                &["ClubSelected"],
            ),
            el(
                "0/header/n",
                Some("NationName"),
                "SIText",
                Some(if self.selected && !self.stale_header {
                    country
                } else {
                    "-"
                }),
                &[
                    "NameAndRankContent",
                    "NameAndRank",
                    "NationIconAndName",
                    "IconAndName",
                    "Header",
                ],
            ),
        ]);
        if self.popup {
            for (i, c) in [
                if pt { "África" } else { "Africa" },
                if pt { "Europa" } else { "Europe" },
            ]
            .iter()
            .enumerate()
            {
                let r = format!("0/list/{i}");
                v.push(el(&r, None, "DropdownRow", None, &[]));
                let label_parent = if self.button_row {
                    let button = format!("{r}/control");
                    v.push(el(&button, None, "SIButton", None, &[]));
                    if i == 1 && self.extra_button {
                        v.push(el(&format!("{r}/other"), None, "SIButton", None, &[]));
                    }
                    button
                } else {
                    r
                };
                v.push(el(
                    &format!("{label_parent}/t"),
                    None,
                    "SIText",
                    Some(c),
                    &[],
                ));
            }
        }
        for (i, c) in [country, if self.duplicate { country } else { "Other" }]
            .iter()
            .enumerate()
        {
            let p = format!("{table}/rows/{i}");
            v.push(el(
                &format!("{p}/nation/text"),
                Some("text"),
                "SIText",
                Some(&format!("<link=\"0\"><style=\"Norml\">{c}</style></link>")),
                &["Nation", "View"],
            ));
            if i == 0 && self.missing_own_radio {
                continue;
            }
            v.push(el(&format!("{p}/sel"), None, "SelectionCell", None, &[]));
            let mut toggle = el(&format!("{p}/sel/t"), None, "ExpandedToggle", None, &[]);
            // Selected radios may be disabled: their value still confirms the read-back.
            toggle["enabled"] = json!(!(i == 0 && self.selected));
            toggle["value"] = json!(if i == 0 && self.selected {
                "true"
            } else {
                "false"
            });
            v.push(toggle);
        }
        v
    }
}

fn server(state: Arc<Mutex<State>>, pt: bool) -> ScriptedServer {
    ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let mut s = state.lock().unwrap();
        let reply = match req["op"].as_str().unwrap() {
            "game_state" => {
                json!({"phase":"in_game","flow_state":"AddingHumanManager","open_panels":[if s.quick {TEAM_CHOICE} else {[ADVANCED_CHOOSE_TEAM,PROFILES,WORLD_CREATION][s.stage as usize]}]})
            }
            "ui_find" => {
                let mut reply = find_fixture(&s.elements(pt), &req);
                if s.truncated && req["name"] == "text" && req["under"] == "0/root/table" {
                    reply["complete"] = json!(false);
                }
                reply
            }
            "ui_press" => {
                let p = req["path"].as_str().unwrap();
                s.presses.push(p.into());
                match p {
                    "0/tab/n" => s.tab = true,
                    "0/root/drop" => s.popup = true,
                    "0/list/1" if s.button_row => {} // A navigation submit need not select its option.
                    "0/list/1" | "0/list/1/control" => {
                        s.europe = !s.stale_continent;
                        s.popup = false;
                        s.selected = false;
                    }
                    "0/root/table/rows/0/sel/t" => s.selected = true,
                    "0/next/n" => s.stage = 1,
                    "0/profile/start" => s.stage = 2,
                    _ => panic!("unsafe or unrecognised press: {p}"),
                }
                json!({"pressed":true})
            }
            other => panic!("unexpected op {other}"),
        };
        json!({"id":id_of(line),"ok":true,"result":reply}).to_string()
    })
}

#[test]
fn national_team_selection_uses_the_rendered_row_and_header_without_starting_a_world() {
    for pt in [false, true] {
        let state = Arc::new(Mutex::new(State::default()));
        let srv = server(state.clone(), pt);
        let _env = BridgeEnv::set(srv.addr());
        let target = if pt { "Marrocos" } else { "Morocco" };
        let mut args = json!({"team_type":"nation","nation":target});
        let run = |a: &Value| crate::engine::execute("game_new_career_club", a);
        for preview in [
            args.clone(),
            json!({"team_type":"nation","nation":target,"start_world":true,"apply":false}),
        ] {
            assert_eq!(run(&preview).unwrap()["dry_run"], true);
        }
        assert!(state.lock().unwrap().presses.is_empty());
        args["apply"] = json!(true);
        let out = run(&args).unwrap();
        assert_eq!(out["nation"]["nation"], target);
        assert_eq!(out["verified"], true);
        assert_eq!(out["screen"], ADVANCED_CHOOSE_TEAM);
        assert_eq!(
            state.lock().unwrap().presses,
            ["0/tab/n", "0/root/table/rows/0/sel/t"]
        );
        let out = run(&args).unwrap();
        assert_eq!(out["verified"], true);
        assert_eq!(state.lock().unwrap().presses.len(), 2, "already selected");
        args["continent"] = json!(if pt { "Europa" } else { "Europe" });
        args["nation"] = json!("Portugal");
        args["start_world"] = json!(true);
        let out = run(&args).unwrap();
        assert_eq!(out["nation"]["nation"], "Portugal");
        assert_eq!(out["screen"], WORLD_CREATION);
        assert_eq!(out["profile"], "Marta");
        assert_eq!(
            state.lock().unwrap().presses,
            [
                "0/tab/n",
                "0/root/table/rows/0/sel/t",
                "0/root/drop",
                "0/list/1",
                "0/root/table/rows/0/sel/t",
                "0/next/n",
                "0/profile/start"
            ]
        );
    }
}

#[test]
fn ambiguous_missing_or_unconfirmed_nations_never_advance_the_career() {
    let args = json!({"team_type":"nation","nation":"Morocco","start_world":true,"apply":true});
    for (state, expected_nation_presses) in [
        (
            State {
                tab: true,
                truncated: true,
                ..Default::default()
            },
            0,
        ),
        (
            State {
                tab: true,
                duplicate: true,
                ..Default::default()
            },
            0,
        ),
        (
            State {
                tab: true,
                missing_own_radio: true,
                ..Default::default()
            },
            0,
        ),
        (
            State {
                tab: true,
                stale_header: true,
                ..Default::default()
            },
            1,
        ),
        (
            State {
                quick: true,
                ..Default::default()
            },
            0,
        ),
    ] {
        let state = Arc::new(Mutex::new(state));
        let srv = server(state.clone(), false);
        let _env = BridgeEnv::set(srv.addr());
        assert!(crate::engine::execute("game_new_career_club", &args).is_err());
        let s = state.lock().unwrap();
        assert_eq!(s.presses.len(), expected_nation_presses);
        assert_eq!(s.stage, 0);
    }
}

#[test]
fn continent_switch_presses_the_matching_option_button_and_requires_readback() {
    for pt in [false, true] {
        let continent = if pt { "Europa" } else { "Europe" };
        let args =
            json!({"team_type":"nation","nation":"Portugal","continent":continent,"apply":true});
        for (extra_button, stale_continent) in [(false, false), (true, false), (false, true)] {
            let state = Arc::new(Mutex::new(State {
                tab: true,
                button_row: true,
                extra_button,
                stale_continent,
                ..Default::default()
            }));
            let srv = server(state.clone(), pt);
            let _env = BridgeEnv::set(srv.addr());
            let result = crate::engine::execute("game_new_career_club", &args);
            let state = state.lock().unwrap();
            let mut expected = vec!["0/root/drop"];
            if !extra_button {
                expected.push("0/list/1/control");
            }
            if extra_button || stale_continent {
                assert!(result.is_err());
            } else {
                let output = result.unwrap();
                assert_eq!(
                    output["nation"],
                    json!({"nation":"Portugal","continent":continent})
                );
                assert_eq!(output["verified"], true);
                expected.push("0/root/table/rows/0/sel/t");
            }
            assert_eq!(state.presses, expected);
            assert_eq!(state.stage, 0);
        }
    }
}
