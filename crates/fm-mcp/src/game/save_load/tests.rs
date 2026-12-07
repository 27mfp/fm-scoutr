use serde_json::json;

use super::*;

fn element(path: &str, text: Option<&str>, ancestors: &[&str]) -> Element {
    Element {
        path: path.into(),
        name: None,
        text: text.map(str::to_string),
        value: None,
        enabled: true,
        shown: true,
        children: 0,
        ancestors: ancestors.iter().map(|name| name.to_string()).collect(),
        classes: Vec::new(),
    }
}

/// The load list as the game binds it: row `i` is `T/i`, its selection cell `T/i/0` and its
/// name `T/i/1/0/0/0`.
fn load_list(names: &[&str]) -> (Vec<Element>, Vec<Element>) {
    let labels = names
        .iter()
        .enumerate()
        .map(|(row, name)| {
            element(
                &format!("0/8/T/{row}/1/0/0/0"),
                Some(name),
                &["View", LOAD_TABLE],
            )
        })
        .collect();
    let cells = (0..names.len())
        .map(|row| element(&format!("0/8/T/{row}/0"), None, &["View", LOAD_TABLE]))
        .collect();
    (labels, cells)
}

#[test]
fn a_save_is_picked_by_its_whole_name() {
    let (labels, cells) = load_list(&[
        "Tiago Ramos - Houston teste",
        "auto save",
        "auto save (v02)",
        "Tiago Ramos - Houston",
    ]);
    let pick = |name: &str| pick_row(&labels, cells.clone(), name).map(|cell| cell.path);
    assert_eq!(pick("Tiago Ramos - Houston").as_deref(), Some("0/8/T/3/0"));
    assert_eq!(pick("auto save (v02)").as_deref(), Some("0/8/T/2/0"));
    assert_eq!(pick("auto save").as_deref(), Some("0/8/T/1/0"));
    assert_eq!(pick("Tiago Ramos"), None);
}

#[test]
fn a_row_ten_does_not_pass_for_row_one() {
    let names: Vec<String> = (0..12).map(|row| format!("save {row}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (labels, cells) = load_list(&names);
    assert_eq!(
        pick_row(&labels, cells, "save 10")
            .map(|cell| cell.path)
            .as_deref(),
        Some("0/8/T/10/0")
    );
}

#[test]
fn a_name_outside_the_table_is_not_a_row() {
    let (_, cells) = load_list(&["auto save"]);
    let details = [element("0/8/D/0", Some("auto save"), &[DETAILS])];
    assert_eq!(pick_row(&details, cells, "auto save"), None);
}

#[test]
fn the_name_is_a_plain_file_name() {
    assert_eq!(
        name_arg(&json!({ "name": "  Tiago Ramos - Houston teste.fm " })).unwrap(),
        "Tiago Ramos - Houston teste"
    );
    for bad in [
        json!({}),
        json!({ "name": " " }),
        json!({ "name": "../x" }),
        json!({ "name": "a:b" }),
    ] {
        let error = name_arg(&bad).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument, "{bad}");
    }
}

#[test]
fn a_load_is_done_only_after_the_phase_left_in_game() {
    let mut watch = LoadWatch::default();
    let phases = [
        Some("in_game"),
        Some("in_game"),
        Some("main_menu"),
        Some("in_game"),
    ];
    let done: Vec<bool> = phases.iter().map(|phase| watch.done(*phase)).collect();
    assert_eq!(done, [false, false, false, true]);
}

#[test]
fn a_name_in_another_case_is_the_same_save() {
    assert!(same_file(
        "Tiago Ramos - Houston fixture",
        "tiago ramos - HOUSTON fixture"
    ));
    assert!(!same_file(
        "Tiago Ramos - Houston",
        "Tiago Ramos - Houston teste"
    ));
    let error = name_arg(&json!({ "name": "fixture." })).unwrap_err();
    assert_eq!(error.code, Code::InvalidArgument);
}

#[test]
fn fm_menu_rows_and_browser_primary_buttons_are_structural() {
    let rows: Vec<Element> = ["Sauvegarder", "Sauvegarder sous", "Charger une partie"]
        .into_iter()
        .enumerate()
        .map(|(i, t)| element(&format!("0/menu/{i}"), Some(t), &[]))
        .collect();
    assert_eq!(
        pick_fm_menu_row(&rows, SAVE_ROW_INDEX).unwrap().path,
        "0/menu/0"
    );
    assert_eq!(
        pick_fm_menu_row(&rows, SAVE_AS_ROW_INDEX).unwrap().path,
        "0/menu/1"
    );
    assert_eq!(
        pick_fm_menu_row(&rows, LOAD_ROW_INDEX).unwrap().path,
        "0/menu/2"
    );
    assert!(pick_fm_menu_row(&rows[..2], SAVE_AS_ROW_INDEX).is_none());

    let mut save_btn = element("0/bar/2", None, &["Frame", SAVE_BAR]);
    save_btn.name = Some(PRIMARY_BAR_BUTTON.into());
    let mut cancel_btn = element("0/bar/1", None, &["Frame", SAVE_BAR]);
    cancel_btn.name = Some("button-base-leading-icon-label".into());
    assert_eq!(
        pick_primary_bar_button(&[cancel_btn, save_btn], SAVE_BAR)
            .unwrap()
            .path,
        "0/bar/2"
    );
}

#[test]
fn save_game_presses_fm_menu_slot_zero_and_waits_for_progress_to_clear() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{Arc, Mutex};

    let pressed = Arc::new(Mutex::new(Vec::<String>::new()));
    let pressed_srv = Arc::clone(&pressed);
    let state_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let state_srv = Arc::clone(&state_calls);
    let server = ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let result = match req["op"].as_str().unwrap() {
            "game_state" => {
                let n = state_srv.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let panels = if n == 2 {
                    json!(["PortalScreen", PROGRESS])
                } else {
                    json!(["PortalScreen"])
                };
                json!({"phase": "in_game", "is_processing": false, "open_panels": panels})
            }
            "ui_find" => match (
                req.get("type").and_then(Value::as_str),
                req.get("name").and_then(Value::as_str),
            ) {
                (Some("SIDropdown"), None) => json!({"matches": [{
                    "path": "0/bar/fm_menu",
                    "type": "SIDropdown",
                    "shown": true,
                    "enabled": true,
                    "ancestors": [MENU]
                }]}),
                (None, Some(MENU_ROW)) => json!({"matches": [
                    {"path": "0/m/0", "name": MENU_ROW, "shown": true, "enabled": true, "ancestors": []},
                    {"path": "0/m/1", "name": MENU_ROW, "shown": true, "enabled": true, "ancestors": []},
                    {"path": "0/m/2", "name": MENU_ROW, "shown": true, "enabled": true, "ancestors": []}
                ]}),
                (Some("SIText"), None) => json!({"matches": [{
                    "path": "0/m/0/label",
                    "type": "SIText",
                    "text": "Gravar Jogo",
                    "shown": true,
                    "enabled": true,
                    "ancestors": [MENU_ROW]
                }]}),
                _ => json!({"matches": []}),
            },
            "ui_press" => {
                pressed_srv
                    .lock()
                    .unwrap()
                    .push(req["path"].as_str().unwrap_or_default().to_string());
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let out = save_game(&json!({})).unwrap();
    assert_eq!(out["saved"], json!(true));
    assert_eq!(out["method"], json!("fm_menu"));
    assert_eq!(
        *pressed.lock().unwrap(),
        vec!["0/bar/fm_menu".to_string(), "0/m/0/label".to_string()]
    );
}
