use crate::engine;
use crate::game::bridge::tests::{BridgeEnv, ScriptedServer};
use crate::game::ui::fake;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, PartialEq)]
enum Menu {
    None,
    Selection,
    Options,
}

struct MockState {
    pt: bool,
    default_name: String,
    active: String,
    lists: Vec<String>,
    players: BTreeMap<String, Vec<String>>,
    menu: Menu,
    create_dialog: bool,
    create_text: String,
    reject_text_write: bool,
    disable_create_confirm: bool,
    delete_modal: bool,
    delete_label: String,
    delete_modal_title: String,
    clear_modal: bool,
    clear_label: String,
    clear_modal_title: String,
    offer_clear_option: bool,
    disable_clear_option: bool,
    fail_clear_mutation: bool,
    render_table: bool,
    render_count_label: bool,
    obscured_by_generic_modal: bool,
    presses: Vec<String>,
}

impl MockState {
    fn new(pt: bool) -> Self {
        let default_name = if pt { "(Predefinida)" } else { "(Default)" }.to_string();
        let delete_label = if pt {
            "Apagar Lista Preferencial"
        } else {
            "Delete Shortlist"
        }
        .to_string();
        let clear_label = if pt {
            "Limpar Lista Preferencial"
        } else {
            "Clear Shortlist"
        }
        .to_string();
        let clear_modal_title = format!("{clear_label}?");
        Self {
            pt,
            active: default_name.clone(),
            lists: vec![default_name.clone()],
            players: BTreeMap::new(),
            default_name,
            menu: Menu::None,
            create_dialog: false,
            create_text: String::new(),
            reject_text_write: false,
            disable_create_confirm: false,
            delete_modal: false,
            delete_label: delete_label.clone(),
            delete_modal_title: delete_label,
            clear_modal: false,
            clear_label,
            clear_modal_title,
            offer_clear_option: true,
            disable_clear_option: false,
            fail_clear_mutation: false,
            render_table: true,
            render_count_label: true,
            obscured_by_generic_modal: false,
            presses: Vec::new(),
        }
    }

    fn elements(&self) -> Vec<Value> {
        let mut nodes = vec![
            fake::element(
                "0/7/0",
                Some("RecruitmentShortlistTool"),
                "Panel",
                None,
                &[],
            ),
            fake::element(
                "0/7/0/1",
                Some("shortlist-title-and-options"),
                "VisualElement",
                None,
                &["RecruitmentShortlistTool"],
            ),
            fake::element(
                "0/7/0/1/0",
                Some("create-shortlist-button"),
                "SIButton",
                None,
                &["shortlist-title-and-options", "RecruitmentShortlistTool"],
            ),
            fake::element(
                "0/7/0/1/1",
                Some("shortlist-options-dropdown"),
                "VisualElement",
                None,
                &["shortlist-title-and-options", "RecruitmentShortlistTool"],
            ),
            fake::element(
                "0/7/0/1/1/0",
                Some("inputs-combobox-default-default"),
                "SIDropdown",
                None,
                &[
                    "shortlist-options-dropdown",
                    "shortlist-title-and-options",
                    "RecruitmentShortlistTool",
                ],
            ),
            fake::element(
                "0/7/0/2",
                Some("shortlist-selection-dropdown"),
                "VisualElement",
                None,
                &["RecruitmentShortlistTool"],
            ),
            fake::element(
                "0/7/0/2/0",
                Some("inputs-combobox-default-default"),
                "SIDropdown",
                None,
                &["shortlist-selection-dropdown", "RecruitmentShortlistTool"],
            ),
            fake::element(
                "0/7/0/2/0/0",
                Some("shortlist-name"),
                "SIText",
                Some(&self.active),
                &[
                    "inputs-combobox-default-default",
                    "shortlist-selection-dropdown",
                    "RecruitmentShortlistTool",
                ],
            ),
        ];

        let active_players = self.players.get(&self.active).cloned().unwrap_or_default();
        if self.render_count_label {
            let count_label = if self.pt {
                format!("{} Jogadores", active_players.len())
            } else {
                format!("{} Players", active_players.len())
            };
            nodes.push(fake::element(
                "0/7/0/1/2",
                Some("shortlist-numbers"),
                "SIText",
                Some(&count_label),
                &["shortlist-title-and-options", "RecruitmentShortlistTool"],
            ));
        }
        if self.render_table {
            nodes.push(fake::element(
                "0/7/0/3",
                Some("playertableshortlist"),
                "VisualElement",
                None,
                &["RecruitmentShortlistTool"],
            ));
            for (row_idx, player_name) in active_players.iter().enumerate() {
                nodes.push(fake::element(
                    &format!("0/7/0/3/2/0/0/{row_idx}/2/0"),
                    Some("primary-text"),
                    "SIText",
                    Some(player_name),
                    &[
                        "player-name-button-template",
                        "playertableshortlist",
                        "RecruitmentShortlistTool",
                    ],
                ));
            }
        }

        match self.menu {
            Menu::Selection => {
                for (i, label) in self.lists.iter().enumerate() {
                    let rp = format!("0/22/0/{i}");
                    nodes.push(fake::element(
                        &rp,
                        None,
                        "DropdownRow",
                        None,
                        &["FloatingElement"],
                    ));
                    nodes.push(fake::element(
                        &format!("{rp}/0"),
                        Some("shortlist-name"),
                        "SIText",
                        Some(label),
                        &["DropdownRow", "FloatingElement"],
                    ));
                }
            }
            Menu::Options => {
                let mut opts: Vec<(&str, bool)> = vec![
                    ("Save Shortlist...", true),
                    ("Load Shortlist...", true),
                    ("Load Into Current Shortlist...", true),
                ];
                if self.offer_clear_option {
                    opts.push((&self.clear_label, !self.disable_clear_option));
                }
                if self.active != self.default_name {
                    opts.push((&self.delete_label, true));
                }
                for (i, (label, enabled)) in opts.iter().enumerate() {
                    let rp = format!("0/22/0/{i}");
                    let mut row =
                        fake::element(&rp, None, "DropdownRow", None, &["FloatingElement"]);
                    if !*enabled {
                        row["enabled"] = json!(false);
                    }
                    nodes.push(row);
                    nodes.push(fake::element(
                        &format!("{rp}/0"),
                        Some("text"),
                        "SIText",
                        Some(label),
                        &["DropdownRow", "FloatingElement"],
                    ));
                }
            }
            Menu::None => {}
        }

        if self.create_dialog {
            nodes.push(fake::element(
                "0/15",
                Some("ModalDialog"),
                "VisualElement",
                None,
                &[],
            ));
            nodes.push(fake::element(
                "0/15/0",
                Some("CreateShortlistDialog"),
                "Panel",
                None,
                &["ModalDialog"],
            ));
            let mut tf = fake::element(
                "0/15/0/1",
                None,
                "TextField",
                None,
                &["CreateShortlistDialog", "ModalDialog"],
            );
            tf["value"] = json!(self.create_text);
            nodes.push(tf);
            nodes.push(fake::element(
                "0/15/0/2",
                Some("button-secondary-label"),
                "SIButton",
                Some("Cancel"),
                &["CreateShortlistDialog", "ModalDialog"],
            ));
            let mut ok = fake::element(
                "0/15/0/3",
                Some("button-primary-label"),
                "SIButton",
                Some("Ok"),
                &["CreateShortlistDialog", "ModalDialog"],
            );
            if self.disable_create_confirm {
                ok["enabled"] = json!(false);
            }
            nodes.push(ok);
        }

        if self.delete_modal || self.clear_modal || self.obscured_by_generic_modal {
            let modal_title = if self.clear_modal {
                &self.clear_modal_title
            } else {
                &self.delete_modal_title
            };
            nodes.push(fake::element(
                "0/15/0",
                Some("GenericModalDialog"),
                "Panel",
                None,
                &["ModalDialog"],
            ));
            nodes.push(fake::element(
                "0/15/0/0",
                Some("dialog-title"),
                "SIText",
                Some(modal_title),
                &["GenericModalDialog", "ModalDialog"],
            ));
            nodes.push(fake::element(
                "0/15/0/2",
                Some("buttons-button-secondary-default"),
                "SIButton",
                Some("No"),
                &["GenericModalDialog", "ModalDialog"],
            ));
            nodes.push(fake::element(
                "0/15/0/3",
                Some("buttons-button-primary-default"),
                "SIButton",
                Some("Yes"),
                &["GenericModalDialog", "ModalDialog"],
            ));
        }

        nodes
    }
}

fn id_of(line: &str) -> u64 {
    serde_json::from_str::<Value>(line).unwrap()["id"]
        .as_u64()
        .unwrap()
}

fn start_server(state: Arc<Mutex<MockState>>) -> ScriptedServer {
    ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let op = req["op"].as_str().unwrap();
        let reply = match op {
            "game_state" => {
                json!({"is_live_match": false, "open_panels": ["RecruitmentScreen", "RecruitmentShortlistTool"]})
            }
            "ui_find" => {
                let nodes = state.lock().unwrap().elements();
                fake::find(&nodes, &req)
            }
            "ui_bindings" => {
                let items: Vec<Value> = req["paths"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| json!({"path": p, "events": []}))
                    .collect();
                json!({"items": items})
            }
            "ui_set_value" => {
                let mut st = state.lock().unwrap();
                if req["path"] == "0/15/0/1" && !st.reject_text_write {
                    st.create_text = req["value"].as_str().unwrap_or_default().to_string();
                }
                json!({"ok": true})
            }
            "ui_press" => {
                let mut st = state.lock().unwrap();
                let path = req["path"].as_str().unwrap().to_string();
                st.presses.push(path.clone());
                match path.as_str() {
                    "0/7/0/2/0" => {
                        st.menu = if st.menu == Menu::Selection {
                            Menu::None
                        } else {
                            Menu::Selection
                        };
                    }
                    "0/7/0/1/1/0" => {
                        st.menu = if st.menu == Menu::Options {
                            Menu::None
                        } else {
                            Menu::Options
                        };
                    }
                    "0/7/0/1/0" => {
                        st.create_dialog = true;
                        st.create_text.clear();
                    }
                    "0/15/0/2" => {
                        st.create_dialog = false;
                        st.delete_modal = false;
                        st.clear_modal = false;
                    }
                    "0/15/0/3" => {
                        if st.create_dialog {
                            let created = st.create_text.clone();
                            st.lists.push(created.clone());
                            st.active = created;
                            st.create_dialog = false;
                        } else if st.delete_modal {
                            let doomed = st.active.clone();
                            st.lists.retain(|s| s != &doomed);
                            st.players.remove(&doomed);
                            st.active = st.default_name.clone();
                            st.delete_modal = false;
                        } else if st.clear_modal {
                            if !st.fail_clear_mutation {
                                let target = st.active.clone();
                                st.players.insert(target, Vec::new());
                            }
                            st.clear_modal = false;
                        }
                    }
                    p if p.starts_with("0/22/0/") => {
                        let idx: usize = p.rsplit('/').next().unwrap().parse().unwrap();
                        match st.menu {
                            Menu::Selection => {
                                if let Some(chosen) = st.lists.get(idx).cloned() {
                                    st.active = chosen;
                                }
                                st.menu = Menu::None;
                            }
                            Menu::Options => {
                                let clear_idx = if st.offer_clear_option { Some(3) } else { None };
                                let delete_idx = if st.active != st.default_name {
                                    Some(if st.offer_clear_option { 4 } else { 3 })
                                } else {
                                    None
                                };
                                if clear_idx == Some(idx) {
                                    st.clear_modal = true;
                                } else if delete_idx == Some(idx) {
                                    st.delete_modal = true;
                                }
                                st.menu = Menu::None;
                            }
                            Menu::None => {}
                        }
                    }
                    _ => {}
                }
                json!({"pressed": true})
            }
            other => panic!("unexpected op {other}"),
        };
        json!({"id": id_of(line), "ok": true, "result": reply}).to_string()
    })
}

#[test]
fn create_and_delete_named_shortlists_work_in_en_and_pt_and_verify_lists() {
    for (pt, target) in [(false, "Scoutr Targets"), (true, "Alvos Sub-21")] {
        let state = Arc::new(Mutex::new(MockState::new(pt)));
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());

        // Default dry-run previews without touching the game.
        let preview = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "create", "name": target}),
        )
        .unwrap();
        assert_eq!(preview["dry_run"], true);
        assert!(state.lock().unwrap().presses.is_empty());

        // Create named shortlist.
        let created = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "create", "name": target, "apply": true}),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlists_manage", &created);
        assert_eq!(created["action"], "create");
        assert_eq!(created["active"], target);
        assert_eq!(created["verified"], true);
        assert_eq!(created["changed"], true);
        assert_eq!(created["selectable"].as_array().unwrap().len(), 2);

        // Duplicate create (case-insensitive) fails closed before opening modal.
        let dup = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "create", "name": target.to_lowercase(), "apply": true}),
        );
        assert!(dup.is_err());

        // Switch back to default so delete must select the custom shortlist first.
        let def = state.lock().unwrap().default_name.clone();
        engine::execute(
            "game_shortlist_select",
            &json!({"name": def, "apply": true}),
        )
        .unwrap();

        // Delete without confirm_delete:true fails closed.
        let no_confirm = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "delete", "name": target, "apply": true}),
        );
        assert!(no_confirm.is_err());

        // Delete with confirm_delete:true switches, deletes, confirms modal, and verifies.
        let deleted = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "delete", "name": target, "confirm_delete": true, "apply": true}),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlists_manage", &deleted);
        assert_eq!(deleted["action"], "delete");
        assert_eq!(deleted["name"], target);
        assert_eq!(deleted["previous"], def);
        assert_eq!(deleted["active"], def);
        assert_eq!(deleted["selectable"], json!([def]));
        assert_eq!(deleted["verified"], true);
    }
}

#[test]
fn delete_refuses_default_shortlist_closes_dropdown_and_restores_previous_active() {
    let state = Arc::new(Mutex::new(MockState::new(false)));
    {
        let mut s = state.lock().unwrap();
        s.lists.push("Custom".into());
        s.active = "Custom".into();
    }
    let srv = start_server(state.clone());
    let _env = BridgeEnv::set(srv.addr());

    let err = engine::execute(
        "game_shortlists_manage",
        &json!({"action": "delete", "name": "(Default)", "confirm_delete": true, "apply": true}),
    );
    assert!(err.is_err());
    let st = state.lock().unwrap();
    assert!(st.menu == Menu::None, "dropdown must be closed");
    assert!(!st.delete_modal);
    assert_eq!(st.active, "Custom", "previous active shortlist restored");
}

#[test]
fn validate_mode_and_preconditions_refuse_invalid_args_nonexistent_target_and_open_dropdown() {
    // Unknown action is rejected even in dry-run, and confirm_delete on create is rejected unless null.
    assert!(
        engine::execute(
            "game_shortlists_manage",
            &json!({"action": "rename", "name": "Foo"}),
        )
        .is_err()
    );
    assert!(
        engine::execute(
            "game_shortlists_manage",
            &json!({"action": "create", "name": "Foo", "confirm_delete": true}),
        )
        .is_err()
    );
    assert!(
        engine::execute(
            "game_shortlists_manage",
            &json!({"action": "create", "name": "Foo", "confirm_delete": false}),
        )
        .is_err()
    );
    assert!(
        crate::game::visible_actions::validate_mode(
            "game_shortlists_manage",
            &json!({"action": "rename", "name": "Foo"}),
        )
        .is_err()
    );
    assert!(
        crate::game::visible_actions::validate_mode(
            "game_shortlists_manage",
            &json!({"action": "create", "name": "Foo", "confirm_delete": null}),
        )
        .is_ok()
    );
    let delete_preview = engine::execute(
        "game_shortlists_manage",
        &json!({"action": "delete", "name": "Foo"}),
    )
    .unwrap();
    assert_eq!(delete_preview["dry_run"], true);

    // Nonexistent delete target fails without pressing anything.
    {
        let state = Arc::new(Mutex::new(MockState::new(false)));
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "delete", "name": "Missing List", "confirm_delete": true, "apply": true}),
            )
            .is_err()
        );
        // Only lists() toggled the selection dropdown; neither options dropdown nor modal was touched.
        assert!(!state.lock().unwrap().delete_modal);
        assert!(state.lock().unwrap().menu == Menu::None);
    }

    // Create refuses when a floating dropdown is already open, with zero presses.
    {
        let state = Arc::new(Mutex::new(MockState::new(false)));
        state.lock().unwrap().menu = Menu::Options;
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "create", "name": "New List", "apply": true}),
            )
            .is_err()
        );
        assert!(state.lock().unwrap().presses.is_empty());
    }
}

#[test]
fn refuses_obscured_modal_unexpected_delete_title_and_cancels_create_dialog_on_failure() {
    // 1. Obscured panel refuses without pressing anything.
    {
        let state = Arc::new(Mutex::new(MockState::new(false)));
        state.lock().unwrap().obscured_by_generic_modal = true;
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "create", "name": "New List", "apply": true}),
            )
            .is_err()
        );
        assert!(state.lock().unwrap().presses.is_empty());
    }

    // 2. Unverified TextField write cancels CreateShortlistDialog cleanly.
    {
        let state2 = Arc::new(Mutex::new(MockState::new(false)));
        state2.lock().unwrap().reject_text_write = true;
        let srv2 = start_server(state2.clone());
        let _env2 = BridgeEnv::set(srv2.addr());
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "create", "name": "New List", "apply": true}),
            )
            .is_err()
        );
        assert!(
            !state2.lock().unwrap().create_dialog,
            "must cancel modal cleanly on text mismatch"
        );
    }

    // 3. Disabled confirm button also cancels CreateShortlistDialog cleanly.
    {
        let state_dis = Arc::new(Mutex::new(MockState::new(false)));
        state_dis.lock().unwrap().disable_create_confirm = true;
        let srv_dis = start_server(state_dis.clone());
        let _env_dis = BridgeEnv::set(srv_dis.addr());
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "create", "name": "New List", "apply": true}),
            )
            .is_err()
        );
        assert!(
            !state_dis.lock().unwrap().create_dialog,
            "must cancel modal cleanly when confirm button is disabled"
        );
    }

    // 4. Unexpected GenericModalDialog title refuses to press Yes.
    {
        let state3 = Arc::new(Mutex::new(MockState::new(false)));
        {
            let mut s = state3.lock().unwrap();
            s.lists.push("Custom".into());
            s.active = "Custom".into();
            s.delete_modal_title = "Clear Shortlist".into();
        }
        let srv3 = start_server(state3.clone());
        let _env3 = BridgeEnv::set(srv3.addr());
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "delete", "name": "Custom", "confirm_delete": true, "apply": true}),
            )
            .is_err()
        );
        assert!(state3.lock().unwrap().lists.contains(&"Custom".to_string()));
    }
}

#[test]
fn clear_named_shortlist_works_in_en_and_pt_switches_if_needed_and_verifies_empty_table() {
    for (pt, target, trim_q) in [
        (false, "Synthetic Targets", false),
        (true, "Alvos Sinteticos", false),
        (false, "Synthetic NoQ", true),
    ] {
        let state = Arc::new(Mutex::new(MockState::new(pt)));
        let def = {
            let mut st = state.lock().unwrap();
            let def = st.default_name.clone();
            st.lists.push(target.to_string());
            st.players.insert(
                target.to_string(),
                vec![
                    "Synthetic Striker".to_string(),
                    "Synthetic Midfielder".to_string(),
                ],
            );
            st.players
                .insert(def.clone(), vec!["Synthetic Keeper".to_string()]);
            if trim_q {
                st.clear_modal_title = st.clear_label.clone();
            }
            def
        };
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());

        // Dry-run previews without pressing anything.
        let preview = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "clear", "name": target}),
        )
        .unwrap();
        assert_eq!(preview["dry_run"], true);
        assert!(state.lock().unwrap().presses.is_empty());

        // apply:true without confirm_clear or with confirm_clear:false fails closed.
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "clear", "name": target, "apply": true}),
            )
            .is_err()
        );
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "clear", "name": target, "confirm_clear": false, "apply": true}),
            )
            .is_err()
        );
        assert!(state.lock().unwrap().presses.is_empty());

        // Confirmed clear switches from default to target, confirms modal, and verifies 0 rows.
        let cleared = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "clear", "name": target, "confirm_clear": true, "apply": true}),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlists_manage", &cleared);
        assert_eq!(cleared["action"], "clear");
        assert_eq!(cleared["name"], target);
        assert_eq!(cleared["previous"], def);
        assert_eq!(cleared["active"], target);
        assert_eq!(cleared["cleared"], true);
        assert_eq!(cleared["changed"], true);
        assert_eq!(cleared["verified"], true);
        assert_eq!(cleared["scope"], "recruitment_shortlist_tool");
        assert_eq!(cleared["selectable"].as_array().unwrap().len(), 2);
        assert!(state.lock().unwrap().players[target].is_empty());
        assert_eq!(state.lock().unwrap().players[&def].len(), 1);
    }
}

#[test]
fn clear_refuses_invalid_flags_missing_or_disabled_option_wrong_modal_and_unconfirmed_rows() {
    // confirm_clear is rejected on create/delete unless null; confirm_delete rejected on clear.
    assert!(
        engine::execute(
            "game_shortlists_manage",
            &json!({"action": "create", "name": "Foo", "confirm_clear": true}),
        )
        .is_err()
    );
    assert!(
        engine::execute(
            "game_shortlists_manage",
            &json!({"action": "delete", "name": "Foo", "confirm_clear": false}),
        )
        .is_err()
    );
    assert!(
        engine::execute(
            "game_shortlists_manage",
            &json!({"action": "clear", "name": "Foo", "confirm_delete": true}),
        )
        .is_err()
    );
    assert!(
        crate::game::visible_actions::validate_mode(
            "game_shortlists_manage",
            &json!({"action": "create", "name": "Foo", "confirm_clear": null}),
        )
        .is_ok()
    );

    // 1. Missing Clear Shortlist option closes dropdown and restores previous active shortlist.
    {
        let state = Arc::new(Mutex::new(MockState::new(false)));
        {
            let mut s = state.lock().unwrap();
            s.lists.push("Custom".into());
            s.active = "Custom".into();
            s.offer_clear_option = false;
        }
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "clear", "name": "(Default)", "confirm_clear": true, "apply": true}),
            )
            .is_err()
        );
        let st = state.lock().unwrap();
        assert!(st.menu == Menu::None, "dropdown must be closed");
        assert_eq!(st.active, "Custom", "previous active shortlist restored");
    }

    // 2. Disabled Clear Shortlist option closes dropdown and restores previous active shortlist.
    {
        let state = Arc::new(Mutex::new(MockState::new(false)));
        {
            let mut s = state.lock().unwrap();
            s.lists.push("Custom".into());
            s.active = "Custom".into();
            s.disable_clear_option = true;
        }
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "clear", "name": "(Default)", "confirm_clear": true, "apply": true}),
            )
            .is_err()
        );
        let st = state.lock().unwrap();
        assert!(st.menu == Menu::None, "dropdown must be closed");
        assert_eq!(st.active, "Custom", "previous active shortlist restored");
    }

    // 3. Unexpected modal title refuses to press Yes and preserves rows.
    {
        let state = Arc::new(Mutex::new(MockState::new(false)));
        {
            let mut s = state.lock().unwrap();
            s.lists.push("Custom".into());
            s.active = "Custom".into();
            s.players
                .insert("Custom".into(), vec!["Synthetic Forward".into()]);
            s.clear_modal_title = "Delete Shortlist".into();
        }
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());
        assert!(
            engine::execute(
                "game_shortlists_manage",
                &json!({"action": "clear", "name": "Custom", "confirm_clear": true, "apply": true}),
            )
            .is_err()
        );
        assert_eq!(state.lock().unwrap().players["Custom"].len(), 1);
    }

    // 4. Unconfirmed clear (rows stay rendered after modal closes) returns NotConfirmed.
    {
        let state = Arc::new(Mutex::new(MockState::new(false)));
        {
            let mut s = state.lock().unwrap();
            s.lists.push("Custom".into());
            s.active = "Custom".into();
            s.players
                .insert("Custom".into(), vec!["Synthetic Forward".into()]);
            s.fail_clear_mutation = true;
        }
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());
        let err = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "clear", "name": "Custom", "confirm_clear": true, "apply": true}),
        )
        .unwrap_err();
        assert_eq!(err.code, crate::reply::Code::NotConfirmed);
    }

    // 5. Missing playertableshortlist without positive zero shortlist-numbers fails closed.
    {
        let state = Arc::new(Mutex::new(MockState::new(false)));
        {
            let mut s = state.lock().unwrap();
            s.lists.push("Custom".into());
            s.active = "Custom".into();
            s.render_table = false;
            s.render_count_label = false;
        }
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());
        let err = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "clear", "name": "Custom", "confirm_clear": true, "apply": true}),
        )
        .unwrap_err();
        assert_eq!(err.code, crate::reply::Code::NotConfirmed);
    }

    // 6. Missing playertableshortlist WITH positive zero shortlist-numbers confirms empty.
    {
        let state = Arc::new(Mutex::new(MockState::new(false)));
        {
            let mut s = state.lock().unwrap();
            s.lists.push("Custom".into());
            s.active = "Custom".into();
            s.players
                .insert("Custom".into(), vec!["Synthetic Forward".into()]);
            s.render_table = false;
            s.render_count_label = true;
        }
        let srv = start_server(state.clone());
        let _env = BridgeEnv::set(srv.addr());
        let cleared = engine::execute(
            "game_shortlists_manage",
            &json!({"action": "clear", "name": "Custom", "confirm_clear": true, "apply": true}),
        )
        .unwrap();
        crate::tools::assert_reply_declared("game_shortlists_manage", &cleared);
        assert_eq!(cleared["cleared"], true);
        assert_eq!(cleared["verified"], true);
    }
}
