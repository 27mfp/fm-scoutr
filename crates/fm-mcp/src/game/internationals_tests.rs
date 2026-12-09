//! Mock-bridge tests for the internationals flows: a scripted `SquadInternationalsTool` whose
//! competition tables are the recycled items of a virtualised list, as FM27 draws them.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::{column_of, internationals_manage, internationals_read, list_item};
use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
use crate::game::ui::fake;
use crate::reply::Code;

const ROOT: &str = "0/6/0";
const LIST: &str = "0/6/0/hf/1/list";
const DROPDOWN: &str = "0/6/0/hf/2/dm/dd";
const MENU: &str = "0/19";
const CHILD: &str = "0/19/0/r0/cd";
/// Items the list keeps alive at once, and the scroll distance between two items.
const WINDOW: usize = 3;
const ITEM_HEIGHT: f64 = 300.0;
const OPTIONS: [&str; 3] = ["Nenhum", "45 mins por jogo", "Retirar dos plantel"];
const CELLS: [&str; 3] = ["---", "45 mins", "Retirar"];

struct Player {
    name: &'static str,
    nation: &'static str,
    eligible: bool,
    option: usize,
}

struct Competition {
    title: &'static str,
    squad: &'static str,
    players: Vec<Player>,
}

struct Screen {
    competitions: Vec<Competition>,
    offset: f64,
    selected: Option<(usize, usize)>,
    menu_depth: usize,
    presses: Vec<String>,
    /// Finds left before the items rebound after a scroll draw their titles again.
    rebinding: usize,
    /// How many finds a scroll leaves the titles empty for.
    rebind_finds: usize,
}

impl Screen {
    fn max(&self) -> f64 {
        self.competitions.len().saturating_sub(WINDOW) as f64 * ITEM_HEIGHT
    }

    fn first_item(&self) -> usize {
        (self.offset / ITEM_HEIGHT) as usize
    }

    fn selected_player(&self) -> Option<&Player> {
        self.selected.map(|(c, p)| &self.competitions[c].players[p])
    }

    fn elements(&self) -> Vec<Value> {
        let mut out = vec![
            el(
                ROOT,
                Some("SquadInternationalsTool"),
                "Panel",
                None,
                &["ReportBody"],
            ),
            el(
                "0/6/0/hf",
                Some("HasFixtures"),
                "ComponentElement",
                None,
                &["UpcomingFixtures", "TabsContent"],
            ),
            el(
                LIST,
                None,
                "SIScrollView",
                None,
                &["Frame", "HasFixtures", "UpcomingFixtures"],
            ),
            // A tooltip is a FloatingElement too, without dropdown rows.
            with(
                el("0/18", Some("FloatingElement"), "VisualElement", None, &[]),
                json!({ "children": 1 }),
            ),
            el(
                "0/18/0/t",
                Some("TooltipLabel"),
                "SIText",
                Some("Dica"),
                &["FloatingElement"],
            ),
        ];
        let eligible = self.selected_player().is_some_and(|p| p.eligible);
        out.push(with(
            el(
                "0/6/0/hf/2/dm",
                Some("DropdownMode"),
                "BindingVariables",
                None,
                &["Frame", "HasFixtures"],
            ),
            json!({ "shown": eligible }),
        ));
        out.push(with(
            el(
                DROPDOWN,
                Some("dropdown-base"),
                "SIDropdown",
                None,
                &["DropdownMode", "Frame", "HasFixtures"],
            ),
            json!({ "shown": eligible }),
        ));
        let first = self.first_item();
        for slot in 0..WINDOW {
            let Some(comp) = self.competitions.get(first + slot) else {
                continue;
            };
            let item = format!("{LIST}/0/{slot}");
            out.push(el(
                &format!("{item}/0/0"),
                None,
                "SIText",
                Some(if self.rebinding > 0 { "" } else { comp.title }),
                &["View"],
            ));
            // A nested scroll view (the header strip) must not be taken for the list.
            out.push(el(
                &format!("{item}/1/0"),
                Some("ScrollView_Headers"),
                "SIScrollView",
                None,
                &["View"],
            ));
            for (col, label) in ["", "Jogador", "Nação", "Selecção Nacional"]
                .iter()
                .enumerate()
            {
                out.push(el(
                    &format!("{item}/1/0/{col}/t"),
                    Some("text"),
                    "SIText",
                    Some(label),
                    &["column-headers"],
                ));
                out.push(with(
                    el(
                        &format!("{item}/1/0/{col}/h"),
                        None,
                        "SIText",
                        Some("long"),
                        &["column-headers"],
                    ),
                    json!({ "shown": false }),
                ));
            }
            for (r, player) in comp.players.iter().enumerate() {
                let row = format!("{item}/1/2/{r}");
                let mut classes = vec!["streamed-table__row", "virtualised-list__item"];
                if self.selected == Some((first + slot, r)) {
                    classes.push("virtualised-list__item--selected");
                }
                out.push(with(
                    el(&row, None, "BindingRoot", None, &["View"]),
                    json!({ "classes": classes }),
                ));
                out.push(el(
                    &format!("{row}/0"),
                    None,
                    "SelectionCell",
                    None,
                    &["View"],
                ));
                out.push(el(
                    &format!("{row}/0/0"),
                    Some("ExpandedToggle"),
                    "VisualElement",
                    None,
                    &["SelectionCell"],
                ));
                // A tooltip binding root inside the row: deeper than a row.
                out.push(el(
                    &format!("{row}/1/h0"),
                    None,
                    "BindingRoot",
                    None,
                    &["Tooltip"],
                ));
                out.push(el(
                    &format!("{row}/1/tip"),
                    Some("TooltipLabel"),
                    "SIText",
                    Some("Ver perfil"),
                    &["Tooltip"],
                ));
                let link =
                    |text: &str| format!("<color=\"#FFFFFF\"><link=\"0\">{text}</link></color>");
                out.push(el(
                    &format!("{row}/1/0/0"),
                    Some("primary-text"),
                    "SIText",
                    Some(&link(player.name)),
                    &["player-name-button-template"],
                ));
                out.push(el(
                    &format!("{row}/2/0/1"),
                    Some("primary-text"),
                    "SIText",
                    Some(&link(player.nation)),
                    &["NationLink"],
                ));
                let instructions = if player.eligible {
                    CELLS[player.option]
                } else {
                    "N/D"
                };
                let values = [
                    (3, comp.squad),
                    (4, "56"),
                    (5, "17"),
                    (6, "1"),
                    (7, "0"),
                    // Column 8, the average rating, draws no text.
                    (9, "Convencido"),
                    (10, "Nada de específico"),
                    (11, instructions),
                ];
                for (col, value) in values {
                    out.push(el(
                        &format!("{row}/{col}/0/0"),
                        None,
                        "SIText",
                        Some(value),
                        &["View"],
                    ));
                }
            }
        }
        if self.menu_depth > 0 {
            out.push(with(
                el(MENU, Some("FloatingElement"), "VisualElement", None, &[]),
                json!({ "children": self.menu_depth }),
            ));
            out.push(el(
                "0/19/0/r0",
                None,
                "DropdownRow",
                None,
                &["FloatingElement"],
            ));
            out.push(el(
                "0/19/0/r0/t",
                Some("text"),
                "SIText",
                Some("Definir Instruções Internacionais"),
                &["FloatingElement"],
            ));
            out.push(el(
                CHILD,
                Some("ChildDropdown"),
                "SIDropdown",
                None,
                &["FloatingElement"],
            ));
        }
        if self.menu_depth > 1 {
            let current = self.selected_player().map_or(0, |p| p.option);
            for (i, label) in OPTIONS.iter().enumerate() {
                let row = format!("0/19/1/o{i}");
                let enabled = i != current;
                out.push(with(
                    el(&row, None, "DropdownRow", None, &["FloatingElement"]),
                    json!({ "enabled": enabled }),
                ));
                out.push(with(
                    el(
                        &format!("{row}/t"),
                        Some("text"),
                        "SIText",
                        Some(label),
                        &["FloatingElement"],
                    ),
                    json!({ "enabled": enabled }),
                ));
                out.push(with(
                    el(
                        &format!("{row}/tick"),
                        Some("TickedVisible"),
                        "SIVisible",
                        None,
                        &["FloatingElement"],
                    ),
                    json!({ "shown": i == current }),
                ));
            }
        }
        out
    }

    fn press(&mut self, path: &str) {
        self.presses.push(path.to_string());
        if path == DROPDOWN {
            let eligible = self.selected_player().is_some_and(|p| p.eligible);
            self.menu_depth = if self.menu_depth > 0 || !eligible {
                0
            } else {
                1
            };
            return;
        }
        if path == CHILD {
            self.menu_depth = 2;
            return;
        }
        if let Some(rest) = path.strip_prefix("0/19/1/o") {
            let i: usize = rest.trim_end_matches("/t").parse().unwrap();
            let (c, p) = self.selected.unwrap();
            self.competitions[c].players[p].option = i;
            self.menu_depth = 0;
            return;
        }
        if let Some(rest) = path.strip_prefix(&format!("{LIST}/0/")) {
            let parts: Vec<&str> = rest.split('/').collect();
            // <slot>/1/2/<row>/0/0 is a row's radio.
            if parts.len() == 6 && parts[1] == "1" && parts[2] == "2" && parts[4] == "0" {
                let slot: usize = parts[0].parse().unwrap();
                let row: usize = parts[3].parse().unwrap();
                self.selected = Some((self.first_item() + slot, row));
                self.menu_depth = 0;
            }
        }
    }
}

fn el(path: &str, name: Option<&str>, kind: &str, text: Option<&str>, ancestors: &[&str]) -> Value {
    fake::element(path, name, kind, text, ancestors)
}

fn with(mut element: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        element[k] = v.clone();
    }
    element
}

fn player(name: &'static str, nation: &'static str, eligible: bool) -> Player {
    Player {
        name,
        nation,
        eligible,
        option: 0,
    }
}

fn screen() -> Screen {
    Screen {
        competitions: vec![
            Competition {
                title: "UEFA Euro Under-21 Championship Qualification",
                squad: "S-21",
                players: vec![
                    player("Brayden Clarke", "WAL", true),
                    player("Evan Mooney", "SCO", false),
                ],
            },
            Competition {
                title: "Internacional S-19",
                squad: "S-19",
                players: vec![player("Gabriel Arteta", "ESP", true)],
            },
            Competition {
                title: "UEFA Nations League",
                squad: "A",
                players: vec![
                    player("Declan Rice", "ENG", false),
                    player("Bukayo Saka", "ENG", false),
                    player("Martin Ødegaard", "NOR", false),
                ],
            },
            Competition {
                title: "Amigável",
                squad: "A",
                players: vec![
                    player("Piero Hincapié", "ECU", true),
                    player("Bruno Guimarães", "BRA", true),
                    player("Gabriel", "BRA", true),
                ],
            },
        ],
        offset: 0.0,
        selected: None,
        menu_depth: 0,
        presses: Vec::new(),
        rebinding: 0,
        rebind_finds: 0,
    }
}

fn serve(screen: Arc<Mutex<Screen>>) -> ScriptedServer {
    ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let mut s = screen.lock().unwrap();
        let result = match req["op"].as_str().unwrap() {
            "game_state" => json!({ "open_panels": ["SquadScreen", "SquadInternationalsTool"] }),
            "ui_find" => {
                let found = fake::find(&s.elements(), &req);
                s.rebinding = s.rebinding.saturating_sub(1);
                found
            }
            "ui_set_value" => {
                assert_eq!(req["path"], LIST, "only the competitions list scrolls");
                let max = s.max();
                s.offset = req["value"].as_f64().unwrap().clamp(0.0, max);
                s.rebinding = s.rebind_finds;
                json!({ "field": "ScrollView", "max": max, "value": s.offset })
            }
            "ui_press" | "ui_hover" => {
                let path = req["path"].as_str().unwrap().to_string();
                s.press(&path);
                json!({ "via": "test" })
            }
            other => panic!("unexpected op {other}"),
        };
        json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
    })
}

#[test]
fn row_paths_split_into_item_and_column() {
    assert_eq!(
        list_item(LIST, &format!("{LIST}/0/2/1/2/4")).as_deref(),
        Some("0/6/0/hf/1/list/0/2")
    );
    assert_eq!(list_item(LIST, "0/other/0/2"), None);
    assert_eq!(column_of("a/row", "a/row/11/0/0"), Some(11));
    assert_eq!(column_of("a/row", "a/row/h0"), None);
    assert_eq!(column_of("a/row", "a/rowx/1"), None);
}

#[test]
fn read_walks_every_competition_and_maps_the_last_columns() {
    let state = Arc::new(Mutex::new(screen()));
    let server = serve(state.clone());
    let _env = BridgeEnv::set(server.addr());

    let read = internationals_read(&json!({})).unwrap();
    assert_eq!(read["complete"], json!(true));
    assert_eq!(read["count"], json!(9));
    let titles: Vec<&str> = read["competitions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["competition"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            "UEFA Euro Under-21 Championship Qualification",
            "Internacional S-19",
            "UEFA Nations League",
            "Amigável"
        ]
    );
    assert_eq!(read["competitions"][3]["count"], json!(3));
    assert_eq!(
        read["competitions"][0]["columns"],
        json!(["Jogador", "Nação", "Selecção Nacional"])
    );

    let players = read["players"].as_array().unwrap();
    let saka = players
        .iter()
        .find(|p| p["player"] == "Bukayo Saka")
        .unwrap();
    assert_eq!(saka["competition"], "UEFA Nations League");
    assert_eq!(saka["nation"], "ENG");
    assert_eq!(saka["squad"], "A");
    assert_eq!(saka["caps"], "56");
    assert_eq!(saka["avg_rating"], Value::Null);
    assert_eq!(saka["expectations"], "Convencido");
    assert_eq!(saka["happiness"], "Nada de específico");
    assert_eq!(saka["instructions"], "N/D");
    let hincapie = players
        .iter()
        .find(|p| p["player"] == "Piero Hincapié")
        .unwrap();
    assert_eq!(hincapie["competition"], "Amigável");
    assert_eq!(hincapie["instructions"], "---");
    // "Gabriel" and "Gabriel Arteta" are different players in different tables.
    assert!(
        players
            .iter()
            .any(|p| p["player"] == "Gabriel" && p["competition"] == "Amigável")
    );
    assert!(
        players
            .iter()
            .any(|p| p["player"] == "Gabriel Arteta" && p["competition"] == "Internacional S-19")
    );
    // The list is left at the top.
    assert_eq!(state.lock().unwrap().offset, 0.0);
}

#[test]
fn read_waits_for_recycled_items_to_show_their_titles() {
    let mut start = screen();
    // Left scrolled to the end by an earlier visit, and slow to rebind after each scroll.
    start.offset = start.max();
    start.rebind_finds = 4;
    let state = Arc::new(Mutex::new(start));
    let server = serve(state.clone());
    let _env = BridgeEnv::set(server.addr());

    let read = internationals_read(&json!({})).unwrap();
    assert_eq!(read["count"], json!(9), "{read:#}");
    assert_eq!(
        read["competitions"][0]["competition"],
        "UEFA Euro Under-21 Championship Qualification"
    );
    assert!(
        read["players"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| !p["competition"].as_str().unwrap().is_empty())
    );
}

#[test]
fn manage_previews_applies_and_restores_with_read_back() {
    let state = Arc::new(Mutex::new(screen()));
    let server = serve(state.clone());
    let _env = BridgeEnv::set(server.addr());

    let preview =
        internationals_manage(&json!({ "player": "Piero Hincapié", "confirm": false })).unwrap();
    assert_eq!(preview["changed"], json!(false));
    assert_eq!(preview["competition"], "Amigável");
    assert_eq!(preview["instructions"], "---");
    assert_eq!(preview["current"], "Nenhum");
    let labels: Vec<&str> = preview["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, OPTIONS);
    assert_eq!(preview["options"][0]["current"], json!(true));
    assert_eq!(preview["options"][0]["enabled"], json!(false));
    {
        let s = state.lock().unwrap();
        assert_eq!(s.menu_depth, 0, "the preview closes the menu");
        assert_eq!(
            s.competitions[3].players[0].option, 0,
            "the preview changes nothing"
        );
    }

    // A label with apply false (confirm false) previews the choice only.
    let dry = internationals_manage(&json!({
        "player": "Piero Hincapié",
        "instruction": "45 mins",
        "confirm": false,
    }))
    .unwrap();
    assert_eq!(dry["selected_preview"], "45 mins por jogo");
    assert_eq!(state.lock().unwrap().competitions[3].players[0].option, 0);

    let applied = internationals_manage(&json!({
        "player": "Piero Hincapié",
        "instruction": "45 mins por jogo",
        "confirm": true,
    }))
    .unwrap();
    assert_eq!(applied["changed"], json!(true));
    assert_eq!(applied["confirmed"], json!(true));
    assert_eq!(applied["instruction"], "45 mins por jogo");
    assert_eq!(applied["current"], "45 mins por jogo");
    assert_eq!(applied["instructions_before"], "---");
    assert_eq!(applied["instructions"], "45 mins");
    {
        let s = state.lock().unwrap();
        assert_eq!(s.competitions[3].players[0].option, 1);
        assert_eq!(s.menu_depth, 0, "the read-back closes the menu");
    }

    // Choosing the instruction already in force changes nothing.
    let again = internationals_manage(&json!({
        "player": "Piero Hincapié",
        "instruction": 1,
        "confirm": true,
    }))
    .unwrap();
    assert_eq!(again["changed"], json!(false));
    assert_eq!(again["confirmed"], json!(true));

    let restored = internationals_manage(&json!({
        "player": "piero hincapié",
        "instruction": "Nenhum",
        "confirm": true,
    }))
    .unwrap();
    assert_eq!(restored["confirmed"], json!(true));
    assert_eq!(restored["instructions"], "---");
    assert_eq!(state.lock().unwrap().competitions[3].players[0].option, 0);
    // Other players were never touched.
    assert_eq!(state.lock().unwrap().competitions[3].players[1].option, 0);
}

#[test]
fn manage_refuses_a_competitive_call_up_without_opening_a_menu() {
    let state = Arc::new(Mutex::new(screen()));
    let server = serve(state.clone());
    let _env = BridgeEnv::set(server.addr());

    let err =
        internationals_manage(&json!({ "player": "Bukayo Saka", "confirm": false })).unwrap_err();
    assert_eq!(err.code, Code::PreconditionFailed);
    assert!(
        err.message.contains("UEFA Nations League"),
        "{}",
        err.message
    );
    assert!(err.message.contains("N/D"), "{}", err.message);
    let s = state.lock().unwrap();
    assert_eq!(
        s.selected,
        Some((2, 1)),
        "Saka's row was selected to ask the game"
    );
    assert!(
        !s.presses.iter().any(|p| p == DROPDOWN),
        "no actions menu exists for Saka"
    );
}

#[test]
fn manage_matches_names_exactly_before_partially() {
    let state = Arc::new(Mutex::new(screen()));
    let server = serve(state.clone());
    let _env = BridgeEnv::set(server.addr());

    // "Gabriel" is the friendly's Gabriel, not Gabriel Arteta.
    let preview = internationals_manage(&json!({ "player": "Gabriel" })).unwrap();
    assert_eq!(preview["player"], "Gabriel");
    assert_eq!(preview["competition"], "Amigável");

    // A unique partial name finds its row even after the walk scrolled past it.
    let preview = internationals_manage(&json!({ "player": "Arteta" })).unwrap();
    assert_eq!(preview["player"], "Gabriel Arteta");
    assert_eq!(preview["competition"], "Internacional S-19");

    let err = internationals_manage(&json!({ "player": "Gabri" })).unwrap_err();
    assert_eq!(err.code, Code::InvalidArgument);
    assert_eq!(
        err.details.as_ref().unwrap()["candidates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let err = internationals_manage(&json!({ "player": "Thierry Henry" })).unwrap_err();
    assert_eq!(err.code, Code::PreconditionFailed);
}

#[test]
fn manage_rejects_an_unknown_instruction_and_closes_the_menu() {
    let state = Arc::new(Mutex::new(screen()));
    let server = serve(state.clone());
    let _env = BridgeEnv::set(server.addr());

    let err = internationals_manage(&json!({
        "player": "Bruno Guimarães",
        "instruction": "90 minutos",
        "confirm": true,
    }))
    .unwrap_err();
    assert_eq!(err.code, Code::InvalidArgument);
    assert_eq!(err.details.as_ref().unwrap()["options"], json!(OPTIONS));
    let s = state.lock().unwrap();
    assert_eq!(s.menu_depth, 0);
    assert_eq!(s.competitions[3].players[1].option, 0);
}

#[test]
fn manage_validates_arguments_before_the_bridge() {
    assert_eq!(
        internationals_manage(&json!({})).unwrap_err().code,
        Code::InvalidArgument
    );
    assert_eq!(
        internationals_manage(&json!({ "player": "A. Silva", "instruction": "" }))
            .unwrap_err()
            .code,
        Code::InvalidArgument
    );
    assert_eq!(
        internationals_manage(&json!({ "player": "A. Silva", "instruction": true }))
            .unwrap_err()
            .code,
        Code::InvalidArgument
    );
}
