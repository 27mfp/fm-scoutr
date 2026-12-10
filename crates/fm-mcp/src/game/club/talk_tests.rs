//! `game_player_talk` against a scripted player report whose Interacção menu has a folder topic:
//! "Preocupações / Insatisfação" -> "Discutir Preocupações >" -> specific concerns, as on Nico
//! Williams's report (live 2026-09-12 in game, #198), beside a plain two-level category.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
use crate::game::ui::fake::element;

/// A topic: its label and its sub-topics (empty for a leaf).
type Topic = (&'static str, &'static [&'static str]);

/// (key, label, topics).
const CATS: [(&str, &str, &[Topic]); 2] = [
    (
        "pre",
        "Preocupações / Insatisfação",
        &[(
            "Discutir Preocupações",
            &["Promessa de reforço na defesa", "Tempo de jogo"],
        )],
    ),
    (
        "elog",
        "Elogiar",
        &[("Elogiar conduta", &[]), ("Elogiar treinos/evolução", &[])],
    ),
];

/// Which card a sub-topic opens.
#[derive(Clone, Copy, PartialEq)]
enum Opens {
    QuickChat,
    Meeting,
}

#[derive(Default)]
struct Talk {
    on_report: bool,
    /// How many levels of the menu are drawn (the menu host's children).
    depth: usize,
    category: Option<usize>,
    folder: Option<usize>,
    card: Option<&'static str>,
    /// Whether a hover raises a tooltip: another shown `FloatingElement`, drawn before the menu.
    tooltips: bool,
    tooltip: bool,
}

fn node(path: String, name: &str, kind: &str, children: usize) -> Value {
    json!({"path": path, "name": name, "type": kind, "shown": true, "enabled": true,
           "children": children, "ancestors": [], "classes": []})
}

fn text(path: String, text: &str, ancestors: &[&str]) -> Value {
    element(&path, Some("text"), "SIText", Some(text), ancestors)
}

/// The screen as `ui_find` sees it.
fn screen(st: &Talk) -> Vec<Value> {
    let mut all = Vec::new();
    if st.on_report {
        all.push(text(
            "0/pr/tabs/dp".into(),
            "Dados Pessoais",
            &[super::SECONDARY_TABS],
        ));
    } else {
        all.push(element(
            "0/squad/row0/name",
            Some("primary-text"),
            "SIText",
            Some("<link=\"0\">Nico Williams</link>"),
            &["player-name-button-template"],
        ));
    }
    if let Some(card) = st.card {
        all.push(node("0/card".into(), card, "Panel", 1));
        if card == super::QUICK_CHAT_CARD {
            all.push(text(
                "0/card/exit/t".into(),
                "Terminar conversa",
                &[super::QUICK_CHAT_EXIT, "StandardButton"],
            ));
        }
    }
    if st.depth == 0 {
        return all;
    }
    if st.tooltip {
        all.push(node("0/tip".into(), super::MENU, "SIElement", 1));
        all.push(text("0/tip/0/t".into(), "Abrir sub-tópicos", &[]));
    }
    all.push(node("0/menu".into(), super::MENU, "SIElement", st.depth));
    all.push(node(
        "0/menu/0/inter".into(),
        "DropdownRow",
        "DropdownRow",
        2,
    ));
    all.push(text("0/menu/0/inter/lbl".into(), "Interacção", &[]));
    all.push(node(
        "0/menu/0/inter/child".into(),
        super::CHILD_DROPDOWN,
        "SIElement",
        0,
    ));
    if st.depth >= 2 {
        for (key, label, _) in CATS {
            all.push(node(
                format!("0/menu/1/{key}"),
                "DropdownRow",
                "DropdownRow",
                2,
            ));
            all.push(text(format!("0/menu/1/{key}/lbl"), label, &[]));
            all.push(node(
                format!("0/menu/1/{key}/child"),
                super::CHILD_DROPDOWN,
                "SIElement",
                0,
            ));
        }
    }
    if st.depth >= 3
        && let Some(cat) = st.category
    {
        for (i, (topic, subs)) in CATS[cat].2.iter().enumerate() {
            all.push(node(
                format!("0/menu/2/t{i}"),
                "DropdownRow",
                "DropdownRow",
                2,
            ));
            all.push(text(format!("0/menu/2/t{i}/lbl"), topic, &[]));
            if !subs.is_empty() {
                all.push(node(
                    format!("0/menu/2/t{i}/child"),
                    super::CHILD_DROPDOWN,
                    "SIElement",
                    0,
                ));
            }
        }
    }
    if st.depth >= 4
        && let (Some(cat), Some(folder)) = (st.category, st.folder)
    {
        for (i, sub) in CATS[cat].2[folder].1.iter().enumerate() {
            all.push(node(
                format!("0/menu/3/s{i}"),
                "DropdownRow",
                "DropdownRow",
                1,
            ));
            all.push(text(format!("0/menu/3/s{i}/lbl"), sub, &[]));
        }
    }
    all
}

/// The report's talk menu: a category opens its topic level when its `ChildDropdown` is pressed
/// (as on master), a folder topic opens its sub-topics when its `ChildDropdown` is hovered, and
/// pressing a folder topic's label opens nothing (the press #198 waited on in vain).
fn talk_server(opens: Opens) -> (ScriptedServer, Arc<Mutex<Talk>>) {
    talk_server_with(opens, false)
}

fn talk_server_with(opens: Opens, tooltips: bool) -> (ScriptedServer, Arc<Mutex<Talk>>) {
    let state = Arc::new(Mutex::new(Talk {
        tooltips,
        ..Talk::default()
    }));
    let st = state.clone();
    let server = ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let mut st = st.lock().unwrap();
        let result = match req["op"].as_str().unwrap() {
            "open_tab" => {
                *st = Talk {
                    tooltips: st.tooltips,
                    ..Talk::default()
                };
                json!({"dispatched": true})
            }
            "game_state" => {
                let mut panels = vec![super::SQUAD_SCREEN];
                if st.on_report {
                    panels.push(super::PLAYER_REPORT);
                }
                panels.extend(st.card);
                json!({"phase": "in_game", "open_panels": panels})
            }
            "ui_find" => crate::game::ui::fake::find(&screen(&st), &req),
            "ui_hover" => {
                let path = req["path"].as_str().unwrap();
                st.tooltip = st.tooltips;
                if let Some(i) = path
                    .strip_prefix("0/menu/2/t")
                    .and_then(|rest| rest.strip_suffix("/child"))
                    .and_then(|i| i.parse::<usize>().ok())
                    && st.depth >= 3
                {
                    st.depth = 4;
                    st.folder = Some(i);
                }
                json!({"hovered": true})
            }
            "ui_press" => {
                let path = req["path"].as_str().unwrap().to_string();
                let cat = CATS
                    .iter()
                    .position(|(key, ..)| path == format!("0/menu/1/{key}/child"));
                if path == "0/squad/row0/name" {
                    st.on_report = true;
                } else if path == "0/pr/tabs/dp" {
                    st.depth = 1;
                } else if path == "0/menu/0/inter/child" {
                    st.depth = 2;
                } else if let Some(cat) = cat {
                    st.depth = 3;
                    st.category = Some(cat);
                    st.folder = None;
                } else if path == "0/card/exit/t" {
                    st.card = None;
                } else if let Some(i) = path
                    .strip_prefix("0/menu/2/t")
                    .and_then(|rest| rest.strip_suffix("/lbl"))
                    .and_then(|i| i.parse::<usize>().ok())
                {
                    let leaf = CATS[st.category.unwrap()].2[i].1.is_empty();
                    if leaf {
                        st.depth = 0;
                        st.card = Some(super::QUICK_CHAT_CARD);
                    }
                } else if path.starts_with("0/menu/3/s") && st.depth >= 4 {
                    st.depth = 0;
                    st.card = Some(match opens {
                        Opens::QuickChat => super::QUICK_CHAT_CARD,
                        Opens::Meeting => super::TALK_MEETING_CARD,
                    });
                }
                json!({"via": "SIButton.Invoke"})
            }
            other => panic!("unexpected op {other}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    (server, state)
}

fn pressed(server: &ScriptedServer) -> Vec<String> {
    server
        .requests()
        .iter()
        .filter(|r| r["op"] == json!("ui_press"))
        .map(|r| r["path"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_full_listing_marks_a_folder_topic_without_opening_it() {
    let (server, _state) = talk_server(Opens::QuickChat);
    let _env = BridgeEnv::set(server.addr());
    let listed = super::player_talk(&json!({"player": "Nico Williams"})).unwrap();
    assert_eq!(listed["started"], json!(false));
    assert_eq!(
        listed["topics"],
        json!([
            {"category": "Preocupações / Insatisfação", "topic": "Discutir Preocupações", "folder": true},
            {"category": "Elogiar", "topic": "Elogiar conduta"},
            {"category": "Elogiar", "topic": "Elogiar treinos/evolução"},
        ])
    );
    assert_eq!(
        listed["categories"][0]["folders"],
        json!([{"topic": "Discutir Preocupações", "subtopics": null}])
    );
    assert!(
        listed["categories"][1].get("folders").is_none(),
        "a two-level category reads as before"
    );
    assert!(
        server
            .requests()
            .iter()
            .filter(|r| r["op"] == json!("ui_hover"))
            .all(|r| !r["path"].as_str().unwrap().starts_with("0/menu/2/")),
        "no folder is opened while listing every category"
    );
}

#[test]
fn a_listing_narrowed_to_one_category_reads_the_folders_sub_topics() {
    let (server, _state) = talk_server(Opens::QuickChat);
    let _env = BridgeEnv::set(server.addr());
    let listed = super::player_talk(&json!({
        "player": "Nico Williams",
        "category": "Preocupações / Insatisfação",
    }))
    .unwrap();
    assert_eq!(
        listed["topics"],
        json!([
            {"category": "Preocupações / Insatisfação", "topic": "Discutir Preocupações", "subtopic": "Promessa de reforço na defesa"},
            {"category": "Preocupações / Insatisfação", "topic": "Discutir Preocupações", "subtopic": "Tempo de jogo"},
        ])
    );
    assert_eq!(
        listed["categories"][0]["folders"][0]["subtopics"],
        json!(["Promessa de reforço na defesa", "Tempo de jogo"])
    );
}

/// The call of #198: a folder topic without a sub-topic lists the sub-topics instead of pressing
/// the folder and waiting for a quick chat that never opens.
#[test]
fn a_folder_topic_without_a_subtopic_lists_its_sub_topics() {
    let (server, state) = talk_server(Opens::QuickChat);
    let _env = BridgeEnv::set(server.addr());
    let reply = super::player_talk(&json!({
        "player": "Nico Williams",
        "category": "Preocupações / Insatisfação",
        "topic": "Discutir Preocupações",
    }))
    .unwrap();
    assert_eq!(reply["started"], json!(false));
    assert_eq!(reply["topic"], json!("Discutir Preocupações"));
    assert_eq!(
        reply["subtopics"],
        json!(["Promessa de reforço na defesa", "Tempo de jogo"])
    );
    assert!(state.lock().unwrap().card.is_none());
    assert!(!pressed(&server).contains(&"0/menu/2/t0/lbl".to_string()));
}

#[test]
fn a_subtopic_starts_the_quick_chat_through_its_folder() {
    let (server, state) = talk_server(Opens::QuickChat);
    let _env = BridgeEnv::set(server.addr());
    let talked = super::player_talk(&json!({
        "player": "Nico Williams",
        "topic": "Discutir Preocupações",
        "subtopic": "tempo de jogo",
    }))
    .unwrap();
    assert_eq!(talked["started"], json!(true));
    assert_eq!(talked["finished"], json!(true));
    assert_eq!(talked["category"], json!("Preocupações / Insatisfação"));
    assert_eq!(talked["topic"], json!("Discutir Preocupações"));
    assert_eq!(talked["subtopic"], json!("Tempo de jogo"));
    assert!(
        state.lock().unwrap().card.is_none(),
        "the quick chat was ended"
    );
    assert!(pressed(&server).contains(&"0/menu/3/s1/lbl".to_string()));
}

#[test]
fn a_topic_path_with_an_arrow_names_the_subtopic() {
    let (server, _state) = talk_server(Opens::QuickChat);
    let _env = BridgeEnv::set(server.addr());
    let talked = super::player_talk(&json!({
        "player": "Nico Williams",
        "category": "Preocupações / Insatisfação",
        "topic": "Discutir Preocupações > Promessa de reforço",
    }))
    .unwrap();
    assert_eq!(talked["started"], json!(true));
    assert_eq!(talked["subtopic"], json!("Promessa de reforço na defesa"));
    assert!(pressed(&server).contains(&"0/menu/3/s0/lbl".to_string()));
}

#[test]
fn a_subtopic_that_opens_a_meeting_hands_over_to_game_meeting() {
    let (server, state) = talk_server(Opens::Meeting);
    let _env = BridgeEnv::set(server.addr());
    let talked = super::player_talk(&json!({
        "player": "Nico Williams",
        "topic": "Discutir Preocupações",
        "subtopic": "Tempo de jogo",
    }))
    .unwrap();
    assert_eq!(talked["started"], json!(true));
    assert_eq!(talked["finished"], json!(false));
    assert_eq!(talked["card"], json!(super::TALK_MEETING_CARD));
    assert!(
        talked["next_step"]
            .as_str()
            .unwrap()
            .contains("game_meeting")
    );
    assert_eq!(state.lock().unwrap().card, Some(super::TALK_MEETING_CARD));
}

#[test]
fn an_unknown_subtopic_names_the_ones_listed() {
    let (server, state) = talk_server(Opens::QuickChat);
    let _env = BridgeEnv::set(server.addr());
    let error = super::player_talk(&json!({
        "player": "Nico Williams",
        "topic": "Discutir Preocupações",
        "subtopic": "Salário",
    }))
    .unwrap_err();
    assert_eq!(error.code, crate::reply::Code::InvalidArgument);
    assert!(
        error.next_step.contains("Tempo de jogo"),
        "{}",
        error.next_step
    );
    assert!(state.lock().unwrap().card.is_none());
}

#[test]
fn a_subtopic_on_a_leaf_topic_is_refused_before_any_press() {
    let (server, state) = talk_server(Opens::QuickChat);
    let _env = BridgeEnv::set(server.addr());
    let error = super::player_talk(&json!({
        "player": "Nico Williams",
        "topic": "Elogiar conduta",
        "subtopic": "Tempo de jogo",
    }))
    .unwrap_err();
    assert_eq!(error.code, crate::reply::Code::InvalidArgument);
    assert!(state.lock().unwrap().card.is_none());
    assert!(!pressed(&server).contains(&"0/menu/2/t0/lbl".to_string()));
}

#[test]
fn a_two_level_topic_still_starts_its_quick_chat() {
    let (server, state) = talk_server(Opens::QuickChat);
    let _env = BridgeEnv::set(server.addr());
    let talked = super::player_talk(&json!({
        "player": "Nico Williams",
        "category": "Elogiar",
        "topic": "Elogiar conduta",
    }))
    .unwrap();
    assert_eq!(talked["started"], json!(true));
    assert_eq!(talked["finished"], json!(true));
    assert_eq!(talked["topic"], json!("Elogiar conduta"));
    assert_eq!(talked["subtopic"], Value::Null);
    assert!(state.lock().unwrap().card.is_none());
    assert!(pressed(&server).contains(&"0/menu/2/t0/lbl".to_string()));
}

#[test]
fn subtopic_without_topic_is_refused() {
    let error =
        super::player_talk(&json!({"player": "Nico Williams", "subtopic": "Tempo de jogo"}))
            .unwrap_err();
    assert_eq!(error.code, crate::reply::Code::InvalidArgument);
}

/// Round 1 of #202: the hover that opens a folder also raises a tooltip, another shown
/// `FloatingElement` drawn before the menu host. The sub-topic level is read from the host that
/// draws the folder's label, not from the first shown `FloatingElement`.
#[test]
fn a_tooltip_before_the_menu_host_does_not_hide_a_subtopic() {
    let (server, state) = talk_server_with(Opens::QuickChat, true);
    let _env = BridgeEnv::set(server.addr());
    let talked = super::player_talk(&json!({
        "player": "Nico Williams",
        "topic": "Discutir Preocupações",
        "subtopic": "tempo de jogo",
    }))
    .unwrap();
    assert_eq!(talked["started"], json!(true));
    assert_eq!(talked["subtopic"], json!("Tempo de jogo"));
    assert!(state.lock().unwrap().tooltips);
    let presses = pressed(&server);
    assert!(presses.contains(&"0/menu/3/s1/lbl".to_string()));
    assert!(
        !presses.contains(&"0/menu/2/t0/child".to_string()),
        "the hover opened the folder; no fallback press"
    );
}

#[test]
fn a_tooltip_before_the_menu_host_does_not_hide_a_listed_folder() {
    let (server, _state) = talk_server_with(Opens::QuickChat, true);
    let _env = BridgeEnv::set(server.addr());
    let listed = super::player_talk(&json!({
        "player": "Nico Williams",
        "category": "Preocupações / Insatisfação",
    }))
    .unwrap();
    assert_eq!(
        listed["categories"][0]["folders"][0]["subtopics"],
        json!(["Promessa de reforço na defesa", "Tempo de jogo"])
    );
}

mod bug_history;
