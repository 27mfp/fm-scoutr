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
