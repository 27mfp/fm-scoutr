use super::*;
use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

// ---------------------------------------------------------------------------------------------
// Pure logic
// ---------------------------------------------------------------------------------------------

fn flow(phase: &str, state: Option<&str>, processing: bool) -> Flow {
    Flow {
        phase: phase.into(),
        state: state.map(str::to_string),
        processing,
        panels: Vec::new(),
    }
}

fn message(index: i64, read: bool, can_respond: bool, responded: bool) -> Message {
    Message {
        index,
        id: None,
        title: format!("message {index}"),
        read,
        can_respond,
        responded,
        priority: false,
    }
}

#[test]
fn the_priority_message_is_the_one_holding_the_game() {
    let update = message(1, true, true, false);
    let injury = Message {
        priority: true,
        ..message(18, true, true, false)
    };
    let pending = [&update, &injury];
    assert_eq!(holding(&pending).map(|message| message.index), Some(18));
    assert_eq!(holding(&pending[..1]).map(|message| message.index), Some(1));
    assert!(holding(&[]).is_none());
}

#[test]
fn the_priority_message_leads_the_blockers() {
    let update = message(5, true, true, false);
    let report = message(6, true, true, false);
    let injury = Message {
        priority: true,
        ..message(7, true, true, false)
    };
    let found = |message: &Message, reason: &str| blocker(message, reason, &[], &[]);
    let mut blockers = vec![
        found(&update, "no silent answer"),
        found(&report, NEEDS_NAVIGATION),
        found(&injury, "no silent answer"),
    ];
    order_blockers(&mut blockers, &[&update, &report, &injury]);
    let order: Vec<&Value> = blockers.iter().map(|found| &found["index"]).collect();
    assert_eq!(order, [&json!(7), &json!(6), &json!(5)]);

    order_blockers(&mut blockers, &[&update, &report]);
    assert_eq!(blockers[0]["index"], json!(6));
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn the_advance_decision_follows_the_flow_state() {
    let game = |state: &str| flow("in_game", Some(state), false);
    assert_eq!(decide(&game("CanContinue"), 3), Move::Continue);
    assert_eq!(
        decide(&game("CanContinue"), 0),
        Move::Stop(Stop::MaxContinues)
    );
    assert_eq!(decide(&game("Results"), 3), Move::Results);
    assert_eq!(decide(&game("Results"), 0), Move::Stop(Stop::MaxContinues));
    for state in [
        "Messages",
        "NextUnreadMessage",
        "NeedAction",
        "PressConference",
    ] {
        assert_eq!(decide(&game(state), 0), Move::Messages, "{state}");
    }
    for state in ["Fixtures", "Tactics", "SubmitTeam", "Match"] {
        assert_eq!(
            decide(&game(state), 5),
            Move::Stop(Stop::MatchDay),
            "{state}"
        );
    }
    assert_eq!(decide(&game("Saving"), 5), Move::Wait);
    assert_eq!(decide(&game("Whatever"), 5), Move::Stop(Stop::UnknownState));
    assert_eq!(
        decide(&flow("in_game", None, false), 5),
        Move::Stop(Stop::UnknownState)
    );
    // Processing beats every state, including the one that would press Continue.
    assert_eq!(
        decide(&flow("in_game", Some("CanContinue"), true), 5),
        Move::Wait
    );
    assert_eq!(decide(&flow("not_ready", None, false), 5), Move::Wait);
    assert_eq!(
        decide(&flow("main_menu", None, false), 5),
        Move::Stop(Stop::NotInGame)
    );
}

#[test]
fn only_waiting_messages_are_answered() {
    let messages = vec![
        message(0, false, true, false),  // unread, can respond
        message(1, false, false, false), // unread, nothing to answer
        message(2, true, true, false),   // read, optional answer
        message(3, false, true, true),   // answered already
    ];
    let indexes = |state: &str| -> Vec<i64> {
        respondable(&messages, state)
            .iter()
            .map(|message| message.index)
            .collect()
    };
    assert_eq!(indexes("Messages"), [0]);
    assert_eq!(indexes("NeedAction"), [0, 2]);
    assert_eq!(indexes("PressConference"), [0, 2]);
}

#[test]
fn the_message_to_open_is_the_one_asked_for_or_the_first_waiting() {
    let messages = vec![
        message(4, true, false, false),
        message(5, true, true, false),
        message(6, false, false, false),
    ];
    assert_eq!(pick_message(&messages, Some(5)), Some(1));
    assert_eq!(pick_message(&messages, Some(9)), None);
    assert_eq!(pick_message(&messages, None), Some(2));
    assert_eq!(pick_message(&messages[..2], None), Some(1));
    assert_eq!(pick_message(&messages[..1], None), None);
}

#[test]
fn only_the_press_conference_is_answered() {
    let conference = vec![
        json!({"index": 0, "label": "Ir à Conferência de Imprensa", "dispatchable": false, "needs_navigation": true}),
        json!({"index": 1, "label": "Enviar Adjunto", "dispatchable": true, "disabled": false}),
    ];
    assert_eq!(
        plan_answer(&conference, true),
        Plan::Answer {
            option_index: 1,
            label: "Enviar Adjunto".into()
        }
    );
    // The same silent option on any other message is the manager's to choose.
    assert_eq!(plan_answer(&conference, false), Plan::Blocked(A_DECISION));
    assert_eq!(
        plan_answer(&conference[..1], true),
        Plan::Blocked(NEEDS_NAVIGATION)
    );
    assert_eq!(plan_answer(&[], true), Plan::Blocked(NO_OPTIONS));
}

#[test]
fn the_inbox_options_use_the_clients_labels() {
    crate::game::labels::testing::set(&[(12823, "Attend Press Conference"), (23895, "View Offer")]);
    let conference = [
        json!({"index": 0, "label": "Attend Press Conference"}),
        json!({"index": 1, "label": "Send Assistant", "dispatchable": true}),
    ];
    assert_eq!(
        plan_answer(&conference, true),
        Plan::Answer {
            option_index: 1,
            label: "Send Assistant".into()
        }
    );
    let offer = [json!({"index": 0, "label": "View Offer", "needs_navigation": true})];
    assert_eq!(plan_answer(&offer, true), Plan::Blocked(AN_OFFER));
}

#[test]
fn a_choice_between_silent_options_is_a_decision() {
    // "Héctor Herrera lesionado", live 2026-12-01: both treatments answer silently.
    let injury = vec![
        json!({"index": 0, "label": "Deixar para fisioterapeuta (gratuito)", "dispatchable": true}),
        json!({"index": 1, "label": "Cancelada", "dispatchable": true, "disabled": true}),
        json!({"index": 2, "label": "Dar injecção (600 €)", "dispatchable": true}),
    ];
    assert_eq!(plan_answer(&injury, false), Plan::Blocked(A_DECISION));
    assert_eq!(plan_answer(&injury, true), Plan::Blocked(A_DECISION));
    // "Holmes pede para discutir assuntos pessoais": its one silent option is a refusal.
    let talk = vec![
        json!({"index": 0, "label": "Discutir Problema com Holmes", "dispatchable": false, "needs_navigation": true}),
        json!({"index": 1, "label": "Rejeitar", "dispatchable": true}),
    ];
    assert_eq!(plan_answer(&talk, false), Plan::Blocked(A_DECISION));
    assert!(is_decision(A_DECISION) && is_decision(AN_OFFER));
    assert!(is_decision(NEEDS_NAVIGATION));
    assert!(!is_decision(NO_OPTIONS));
}

#[test]
fn an_offer_is_never_answered_silently() {
    // New England's trade, live 2026-12-01: "Rejeitar" and "Aceitar" are silent replies.
    let options = vec![
        json!({"index": 0, "label": "Ver Prop.", "dispatchable": false, "needs_navigation": true}),
        json!({"index": 1, "label": "Rejeitar", "dispatchable": true}),
        json!({"index": 2, "label": "Aceitar", "dispatchable": true}),
    ];
    assert_eq!(plan_answer(&options, true), Plan::Blocked(AN_OFFER));
    assert_eq!(
        tool_for(
            &[],
            &[
                "New England propõe troca com o Houston",
                "Ver Prop.",
                "Rejeitar"
            ]
        ),
        Some("game_trade_offer")
    );
    assert_eq!(
        tool_for(&[], &["New England propõe troca com o Houston"]),
        Some("game_trade_offer")
    );
    assert!(
        blocker_next_step(Some("game_trade_offer"), &[], Some(23))
            .starts_with("Call game_trade_offer with index 23")
    );
}

#[test]
fn a_blocker_names_the_tool_for_its_screen_or_its_words() {
    let open = |name: &str| strings(&[name]);
    assert_eq!(tool_for(&open(MEETING), &["x"]), Some("game_meeting"));
    assert_eq!(
        tool_for(&open(TACTIC_TOOL), &["x"]),
        Some("game_tactic_create")
    );
    assert_eq!(
        tool_for(&open(SET_PIECES_TOOL), &["x"]),
        Some("game_set_pieces_setup")
    );
    assert_eq!(
        tool_for(&[], &["Introdução às tácticas", "Abrir"]),
        Some("game_tactic_create")
    );
    assert_eq!(
        tool_for(&[], &["Bolas Paradas"]),
        Some("game_set_pieces_setup")
    );
    assert_eq!(
        tool_for(&[], &["Conhecer os Jogadores"]),
        Some("game_meeting")
    );
    assert_eq!(tool_for(&[], &["Boas-vindas"]), None);
    // A signing's message: its registration action says "Plantel" too, but is no meeting.
    assert_eq!(
        tool_for(&[], &["Hoyos assina pelo Houston", "Inscrição do Plantel"]),
        Some("game_squad_register")
    );
    assert_eq!(
        tool_for(&open(REGISTRATION_CARD), &["x"]),
        Some("game_squad_register")
    );
    assert_eq!(
        tool_for(&open(NUMBERS_TOOL), &["Atribuir Numeração"]),
        Some("game_squad_numbers_set")
    );

    assert_eq!(
        tool_for(&[], &["Houston envia lista", "Responder"]),
        Some("game_squad_register")
    );
    assert_eq!(
        blocker_next_step(
            Some("game_squad_register"),
            &open(REGISTRATION_CARD),
            Some(4)
        ),
        "Call game_squad_register."
    );
    assert_eq!(
        blocker_next_step(Some("game_squad_numbers_set"), &open(NUMBERS_TOOL), Some(5)),
        "Call game_squad_numbers_set."
    );

    let step = blocker_next_step(Some("game_meeting"), &[], Some(3));
    assert!(
        step.contains("game_inbox_open_action with index 3"),
        "{step}"
    );
    assert!(step.contains("game_meeting"), "{step}");
    assert_eq!(
        blocker_next_step(Some("game_meeting"), &open(MEETING), Some(3)),
        "Call game_meeting."
    );
}

#[test]
fn a_headline_is_found_by_its_title() {
    let headline = |text: &str| Element::parse(&json!({"path": "0/1", "text": text}));
    let headlines = vec![headline("Boas-vindas"), headline("Introdução às tácticas")];
    assert_eq!(
        find_headline(&headlines, " introdução às TÁCTICAS "),
        Some(1)
    );
    assert_eq!(
        find_headline(&headlines, "Introdução às tácticas do clube"),
        Some(1)
    );
    assert_eq!(find_headline(&headlines, "Outra"), None);
    assert_eq!(find_headline(&headlines, ""), None);
}

#[test]
fn action_titles_are_the_shown_titles_of_the_action_bar() {
    let title = |path: &str, text: &str, bar: &str, shown: bool| {
        Element::parse(&json!({
            "path": path, "name": "Title", "text": text, "shown": shown, "ancestors": [bar],
        }))
    };
    let elements = vec![
        title("0/1", "Apresentar-se", "PortalMessagesToolActionBar", true),
        title("0/2", "Escondido", "PortalMessagesToolActionBar", false),
        title("0/3", "Outro título", "SomewhereElse", true),
        title("0/4", "Fechar", "MessagesActionButtonRemapper", true),
    ];
    assert_eq!(
        action_labels(&action_titles(&elements)),
        ["Apresentar-se", "Fechar"]
    );
}

#[test]
fn meeting_options_group_under_the_title_before_them_in_tree_order() {
    let pair = |path: &str, text: &str| (path.to_string(), text.to_string());
    // Document order is numeric: 0/3/9 comes before 0/3/10.
    let titles = vec![pair("0/3/10/0", "Neutro"), pair("0/3/9/0", "Convencer")];
    let options = vec![
        pair("0/3/10/1/0/0", "Calma"),
        pair("0/3/9/1/1/0", "Elogio"),
        pair("0/3/9/1/0/0", "Promessa"),
    ];
    let groups = group_options(&titles, &options);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].title.as_deref(), Some("Convencer"));
    let labels = |group: &Group| -> Vec<String> {
        group
            .options
            .iter()
            .map(|option| option.label.clone())
            .collect()
    };
    assert_eq!(labels(&groups[0]), ["Promessa", "Elogio"]);
    assert_eq!(groups[1].title.as_deref(), Some("Neutro"));
    assert_eq!(labels(&groups[1]), ["Calma"]);
    // The numbering runs across groups.
    assert_eq!(
        flat(&groups)
            .iter()
            .map(|option| option.index)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );

    let untitled = group_options(&[], &options);
    assert_eq!(untitled.len(), 1);
    assert_eq!(untitled[0].title, None);
    assert_eq!(untitled[0].options.len(), 3);
    assert!(group_options(&titles, &[]).is_empty());
}

#[test]
fn a_meeting_choice_is_a_number_or_a_label() {
    let labels = strings(&["Promessa", "Elogio", "Terminar conversa"]);
    assert_eq!(
        resolve_choice(&Choice::Index(1), &labels),
        ChoiceMatch::Matched(1)
    );
    assert_eq!(
        resolve_choice(&Choice::Index(3), &labels),
        ChoiceMatch::NotFound
    );
    assert_eq!(
        resolve_choice(&Choice::Label(" elogio ".into()), &labels),
        ChoiceMatch::Matched(1)
    );
    assert_eq!(
        resolve_choice(&Choice::Label("Nada".into()), &labels),
        ChoiceMatch::NotFound
    );
    assert!(is_end_label("Terminar conversa"));
    assert!(!is_end_label("Elogio"));

    // Exact normalized label wins over substring, unique substring matches cleanly, and >1 match
    // returns Ambiguous listing all matched options.
    let keen_labels = strings(&[
        "Muito interessado",
        "Interessado",
        "Ligeiramente interessado",
    ]);
    assert_eq!(
        resolve_choice(&Choice::Label("interessado".into()), &keen_labels),
        ChoiceMatch::Matched(1)
    );
    assert_eq!(
        resolve_choice(&Choice::Label("ligeiramente".into()), &keen_labels),
        ChoiceMatch::Matched(2)
    );
    let ambig_labels = strings(&["Muito interessado", "Ligeiramente interessado"]);
    assert_eq!(
        resolve_choice(&Choice::Label("interessado".into()), &ambig_labels),
        ChoiceMatch::Ambiguous(strings(&["Muito interessado", "Ligeiramente interessado"]))
    );
    let en_labels = strings(&["We\u{2019}re very keen to sign him", "Not sure yet"]);
    assert_eq!(
        resolve_choice(&Choice::Label("very keen".into()), &en_labels),
        ChoiceMatch::Matched(0)
    );
    assert_eq!(
        resolve_choice(&Choice::Label("we're very keen".into()), &en_labels),
        ChoiceMatch::Matched(0)
    );

    let parsed = parse_choices(&json!({"choices": [0, "Elogio"]})).unwrap();
    assert_eq!(
        parsed,
        Some(vec![Choice::Index(0), Choice::Label("Elogio".into())])
    );
    assert_eq!(parse_choices(&json!({})).unwrap(), None);
    let error = parse_choices(&json!({"choices": [true]})).unwrap_err();
    assert_eq!(error.code, Code::InvalidArgument);
    assert!(parse_choices(&json!({"choices": [-1]})).is_err());
}

#[test]
fn a_wizard_pick_is_the_first_a_random_one_or_a_label() {
    let options = strings(&["Gegenpress", "Posse", "Contra-ataque"]);
    let mut rng = Rng::new(7);
    assert_eq!(pick_index(&Pick::First, &options, &mut rng), Some(0));
    assert_eq!(
        pick_index(&Pick::Label("posse".into()), &options, &mut rng),
        Some(1)
    );
    assert_eq!(
        pick_index(&Pick::Label("Nada".into()), &options, &mut rng),
        None
    );
    assert_eq!(pick_index(&Pick::First, &[], &mut rng), None);
    let drawn = pick_index(&Pick::Random, &options, &mut Rng::new(42)).unwrap();
    assert_eq!(
        Some(drawn),
        pick_index(&Pick::Random, &options, &mut Rng::new(42))
    );
    assert_eq!(Pick::of(None, true), Pick::Random);
    assert_eq!(Pick::of(None, false), Pick::First);
    assert_eq!(Pick::of(Some("A"), true), Pick::Label("A".into()));

    let mut seen = strings(&["A", "B"]);
    merge_seen(&mut seen, strings(&["B", "C", "A", "D"]));
    assert_eq!(seen, ["A", "B", "C", "D"]);
}

#[test]
fn a_step_counter_reads_in_any_language() {
    assert_eq!(parse_step("Etapa 2 de 6"), Some((2, 6)));
    assert_eq!(parse_step("Step 6 of 6"), Some((6, 6)));
    assert_eq!(parse_step("3/6"), Some((3, 6)));
    assert_eq!(parse_step("Etapa 7 de 6"), None);
    assert_eq!(parse_step("Etapa 0 de 6"), None);
    assert_eq!(parse_step("4-4-2"), None);
    assert_eq!(parse_step("4-4"), None);
    assert_eq!(parse_step("Vamos lá!"), None);
}

fn page_text(path: &str, text: &str) -> Element {
    Element::parse(&json!({"path": path, "type": "SIText", "text": text, "shown": true}))
}

fn page_radio(path: &str) -> Element {
    Element::parse(&json!({"path": path, "type": "SIRadioButton", "shown": true}))
}

#[test]
fn the_staff_suggestion_is_the_option_that_carries_the_badge() {
    let mut pt_badge = page_text("0/1/1/1/1", "Sug. da Eq. Técnica");
    pt_badge.ancestors = vec!["StaffPreference".into(), "SIVisibleStaffPreference".into()];
    let texts = vec![
        page_text("0/1/0", "Etapa 3 de 6"),
        page_text("0/1/1/0/0", "Marcação Zonal"),
        page_text("0/1/1/1/0", "Marcação Individual"),
        pt_badge,
        page_text("0/1/1/2/0", "Mista"),
    ];
    let radios = vec![
        page_radio("0/1/1/0"),
        page_radio("0/1/1/1"),
        page_radio("0/1/1/2"),
    ];
    let (counter, options) = read_page(&texts, &radios);
    assert_eq!(counter, Some((3, 6)));
    let labels: Vec<&str> = options.iter().map(|option| option.label.as_str()).collect();
    assert_eq!(labels, ["Marcação Zonal", "Marcação Individual", "Mista"]);
    assert_eq!(
        options
            .iter()
            .map(|option| option.suggested)
            .collect::<Vec<_>>(),
        [false, true, false]
    );
    assert_eq!(choose_suggested(&options), Some(1));

    // In English the badge reads "Staff Preference"; it is known by its place, under
    // StaffPreference (live 2026-12-04).
    let mut badge = page_text("0/1/1/2/1/0", "Staff Preference");
    badge.ancestors = vec!["StaffPreference".into(), "SIVisibleStaffPreference".into()];
    let english = vec![
        page_text("0/1/1/0/0", "Near Post"),
        page_text("0/1/1/1/0", "Central"),
        page_text("0/1/1/2/0", "Far Post"),
        badge,
    ];
    let (_, options) = read_page(
        &english,
        &[
            page_radio("0/1/1/0"),
            page_radio("0/1/1/1"),
            page_radio("0/1/1/2"),
        ],
    );
    let labels: Vec<&str> = options.iter().map(|option| option.label.as_str()).collect();
    assert_eq!(labels, ["Near Post", "Central", "Far Post"]);
    assert_eq!(choose_suggested(&options), Some(2));

    // No badge: the first option. Text starting with "Sug" outside StaffPreference is not a badge.
    let plain = vec![
        page_text("0/1/1/0/0", "Marcação Zonal"),
        page_text("0/1/1/1/0", "Sugestão livre"),
    ];
    let (counter, options) = read_page(&plain, &[page_radio("0/1/1/0"), page_radio("0/1/1/1")]);
    assert_eq!(counter, None);
    assert!(!options[1].suggested);
    assert_eq!(options[1].label, "Sugestão livre");
    assert_eq!(choose_suggested(&options), Some(0));
    assert_eq!(choose_suggested(&[]), None);
}

#[test]
fn a_button_label_is_matched_without_case_or_punctuation() {
    assert!(labelled_as("Vamos lá!", &SET_PIECE_START));
    assert!(labelled_as("Let\u{2019}s go", &SET_PIECE_START));
    assert!(labelled_as("Let's go!", &SET_PIECE_START));
    assert!(labelled_as(" SEGUINTE ", &SET_PIECE_NEXT));
    assert!(labelled_as("Confirmar", &SET_PIECE_CONFIRM));
    assert!(labelled_as("Confirm", &SET_PIECE_CONFIRM));
    assert!(!labelled_as("Seguinte passo", &SET_PIECE_NEXT));
    let texts = vec![page_text("0/1", "Voltar"), page_text("0/2", "Seguinte")];
    assert_eq!(
        find_label(&texts, &SET_PIECE_NEXT).map(|text| text.path.as_str()),
        Some("0/2")
    );
}

// ---------------------------------------------------------------------------------------------
// A fake UI behind the bridge
// ---------------------------------------------------------------------------------------------

fn el(path: &str, kind: &str, name: &str, text: &str, ancestors: &[&str]) -> Value {
    json!({
        "path": path,
        "type": kind,
        "name": if name.is_empty() { Value::Null } else { json!(name) },
        "text": if text.is_empty() { Value::Null } else { json!(text) },
        "shown": true,
        "enabled": true,
        "ancestors": ancestors,
    })
}

/// `ui_find` over a list of elements: type and name equal, text contained, below `under`.
fn find_in(elements: &[Value], query: &Value) -> Value {
    let matches: Vec<&Value> = elements
        .iter()
        .filter(|element| {
            let same = |key: &str| query.get(key).is_none_or(|want| &element[key] == want);
            let text_ok = query["text"].as_str().is_none_or(|want| {
                element["text"]
                    .as_str()
                    .is_some_and(|text| text.to_lowercase().contains(&want.to_lowercase()))
            });
            let under_ok = query["under"].as_str().is_none_or(|under| {
                element["path"]
                    .as_str()
                    .is_some_and(|path| path.starts_with(&format!("{under}/")))
            });
            same("type") && same("name") && text_ok && under_ok
        })
        .take(query["limit"].as_u64().unwrap_or(50) as usize)
        .collect();
    json!({ "matches": matches, "complete": true })
}

fn reply(line: &str, result: Value) -> String {
    json!({"id": id_of(line), "ok": true, "result": result}).to_string()
}

fn game_state(panels: &[&str]) -> Value {
    json!({
        "phase": "in_game", "flow_state": "CanContinue", "is_processing": false,
        "open_panels": panels,
    })
}

fn presses(requests: &[Value]) -> Vec<String> {
    requests
        .iter()
        .filter(|request| request["op"] == json!("ui_press"))
        .map(|request| request["path"].as_str().unwrap().to_string())
        .collect()
}

// ---------------------------------------------------------------------------------------------
// game_set_pieces_setup
// ---------------------------------------------------------------------------------------------

/// The set-piece wizard: step 0 is the start page, 1 to 6 the steps (the suggestion is option 1,
/// the next button shows only once an option is chosen), 7 the editor. With `stuck` the next
/// button does nothing, as when a choice did not register.
fn set_piece_server(stuck: bool) -> ScriptedServer {
    set_piece_server_from(0, stuck)
}

/// [`set_piece_server`] from step -1: set pieces delegated to a staff member, the view naming
/// him and its Take Control button, which opens the wizard. After the confirmation the wizard
/// stays on screen with no button for two state reads ("Creating Set Piece Routines"), then the
/// editor.
fn set_piece_server_from(start: i32, stuck: bool) -> ScriptedServer {
    let (mut step, mut chosen, mut creating) = (start, false, 0);
    ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let wizard = ["SetPieceWizard"];
        let mut elements = vec![el("0/0", "SIElement", "OnThePitchSetPiecesTool", "", &[])];
        // Only the read-back's state reads count, so the wizard's own closing wait cannot use
        // them up and the read-back meets the page with no button.
        if step == 7 && request["name"] == json!("SetPieceResponsibilitiesSelection") {
            creating += 1;
            if creating > 2 {
                step = 8;
            }
        }
        if step > 7 {
            // The editor: its set piece type under the select bar.
            elements.push(el(
                "0/0/1",
                "SIText",
                "",
                "Cantos",
                &["SelectionField", "SelectBar"],
            ));
        }
        if step < 0 {
            let view = ["SetPieceResponsibilitiesSelection"];
            elements.push(el(
                "0/0/2",
                "SIElement",
                "SetPieceResponsibilitiesSelection",
                "",
                &[],
            ));
            elements.push(el(
                "0/0/2/0",
                "SIText",
                "Name",
                "Ricardo Rocha",
                &["AssignableStaff", view[0]],
            ));
            elements.push(el(
                "0/0/2/1",
                "SIButton",
                "",
                "",
                &["TakeControlSetter", view[0]],
            ));
        } else if step <= 7 {
            elements.push(el("0/1", "SIElement", "SetPieceWizard", "", &[]));
        }
        if step == 0 {
            elements.push(el("0/1/0", "SIText", "", "Vamos lá!", &wizard));
            elements.push(el("0/1/4", "SIButton", "", "", &wizard));
        } else if step == 7 {
            elements.push(el(
                "0/1/5",
                "SIText",
                "",
                "A criar rotinas de bolas paradas",
                &wizard,
            ));
        } else if step <= 6 {
            elements.push(el(
                "0/1/1",
                "SIText",
                "",
                &format!("Etapa {step} de 6"),
                &wizard,
            ));
            for option in 0..3 {
                let base = format!("0/1/2/{option}");
                elements.push(el(&base, "SIRadioButton", "", "", &wizard));
                elements.push(el(
                    &format!("{base}/0"),
                    "SIText",
                    "",
                    &format!("Opção {step}.{option}"),
                    &wizard,
                ));
                if option == 1 {
                    elements.push(el(
                        &format!("{base}/1"),
                        "SIText",
                        "",
                        "Sug. da Eq. Técnica",
                        &["StaffPreference", "SetPieceWizard"],
                    ));
                }
            }
            if chosen {
                let label = if step == 6 { "Confirmar" } else { "Seguinte" };
                elements.push(el("0/1/3", "SIText", "", label, &wizard));
            }
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => game_state(&["OnThePitchSetPiecesTool"]),
            "ui_find" => find_in(&elements, &request),
            "ui_press" => {
                match request["path"].as_str().unwrap() {
                    "0/0/2/1" => step = 0,
                    "0/1/0" => step = 1,
                    "0/1/3" if !stuck => {
                        step += 1;
                        chosen = false;
                    }
                    path if path.starts_with("0/1/2/") => chosen = true,
                    _ => {}
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    })
}

#[test]
fn the_set_piece_wizard_takes_the_staff_suggestion_on_every_step() {
    let server = set_piece_server(false);
    let _env = BridgeEnv::set(server.addr());
    let preview = set_pieces_setup(&json!({})).unwrap();
    assert_eq!(preview["applied"], json!(false));
    assert_eq!(preview["dry_run"], json!(true));
    assert!(presses(&server.requests()).is_empty());

    let reply = set_pieces_setup(&json!({ "confirm": true })).unwrap();
    assert_eq!(reply["confirmed"], json!(true));
    let steps = reply["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 6);
    for (index, step) in steps.iter().enumerate() {
        assert_eq!(step["step"], json!(index + 1));
        assert_eq!(step["chosen"], json!(format!("Opção {}.1", index + 1)));
        assert_eq!(step["staff_suggestion"], json!(true));
        assert_eq!(step["options"].as_array().unwrap().len(), 3);
    }
    let pressed = presses(&server.requests());
    let mut expected = vec!["0/1/0".to_string()];
    for _ in 0..6 {
        expected.push("0/1/2/1".into());
        expected.push("0/1/3".into());
    }
    assert_eq!(pressed, expected);
}

#[test]
fn delegated_set_pieces_are_taken_over_only_with_confirm() {
    let server = set_piece_server_from(-1, false);
    let _env = BridgeEnv::set(server.addr());
    let preview = set_pieces_setup(&json!({})).unwrap();
    assert_eq!(preview["changed"], json!(false));
    assert_eq!(preview["delegated_to"], json!("Ricardo Rocha"));
    assert_eq!(preview["take_control_enabled"], json!(true));
    assert!(presses(&server.requests()).is_empty());

    let reply = set_pieces_setup(&json!({ "confirm": true })).unwrap();
    assert_eq!(reply["confirmed"], json!(true));
    assert_eq!(reply["took_control_from"], json!("Ricardo Rocha"));
    assert_eq!(reply["state"]["set_piece_type"], json!("Cantos"));
    assert_eq!(reply["steps"].as_array().unwrap().len(), 6);
    let pressed = presses(&server.requests());
    assert_eq!(pressed[..2], ["0/0/2/1".to_string(), "0/1/0".to_string()]);

    // In control, with the wizard finished: nothing to do, nothing pressed.
    let again = set_pieces_setup(&json!({ "confirm": true })).unwrap();
    assert_eq!(again["changed"], json!(false));
    assert!(presses(&server.requests()).is_empty());
}

#[test]
fn a_wizard_left_unfinished_after_taking_control_says_how_to_resume() {
    let server = set_piece_server_from(-1, true);
    let _env = BridgeEnv::set(server.addr());
    let error = set_pieces_setup(&json!({ "confirm": true })).unwrap_err();
    assert_eq!(error.code, Code::NotConfirmed);
    assert!(
        error.next_step.contains("Ricardo Rocha"),
        "{}",
        error.next_step
    );
    assert!(error.next_step.contains("resumes"), "{}", error.next_step);
}

#[test]
fn promise_badges_never_outrank_real_short_answers_in_either_language() {
    let el = Element::parse(&json!({"path":"0/1/2","ancestors":["StandardButton"]}));
    for label in ["<b>Promessa</b>", "Promise"] {
        assert!(is_meeting_badge(&el, label));
    }
    let structural = Element::parse(&json!({"ancestors":["NewsBadge", "StandardButton"]}));
    assert!(is_meeting_badge(&structural, "Another language"));
    for label in [
        "OK",
        "I promise to improve",
        "Uma promessa que posso cumprir",
    ] {
        assert!(!is_meeting_badge(&el, label));
    }
}

#[test]
fn the_only_selectable_answer_is_index_zero_in_pt_and_en_on_both_read_paths() {
    for (panel, container, badge, answer) in [
        (PLAYER_MEETING, MEETING_SUB_ACTIONS, "Promessa", "Sim"),
        (
            BOARD_MEETING,
            "SpeakToMeetingAnswerActionButton",
            "Promise",
            "OK",
        ),
    ] {
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let disabled = {
                let mut e = el("0/4/2/0", "SIText", "text", "Inactive", &[OPTION_BUTTON]);
                e["enabled"] = json!(false);
                e
            };
            let elements = [
                el("0/4", "SIElement", container, "", &[]),
                el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    badge,
                    &[OPTION_BUTTON, container],
                ),
                el(
                    "0/4/1/0",
                    "SIText",
                    "text",
                    answer,
                    &[OPTION_BUTTON, container],
                ),
                disabled,
            ];
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(&[panel]),
                "ui_find" => find_in(&elements, &req),
                op => panic!("read-only meeting issued {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let listed = meeting(&json!({"list_only":true})).unwrap();
        assert_eq!(
            listed["groups"][0]["options"],
            json!([{"label":answer,"index":0}])
        );
    }
}

#[test]
fn processing_backoff_is_capped_and_stops_at_its_wall_clock_budget() {
    let delays: Vec<_> = (0..5)
        .map(|p| processing_delay(p, Duration::ZERO).unwrap())
        .collect();
    assert_eq!(
        delays,
        [SETTLE, SETTLE * 2, SETTLE * 4, SETTLE * 5, SETTLE * 5]
    );
    assert_eq!(processing_delay(99, SETTLE * 299), Some(SETTLE));
    assert_eq!(processing_delay(99, SETTLE * 300), None);
    assert_eq!(processing_delay(99, SETTLE * 301), None);
}

#[test]
fn advance_waits_through_stale_and_missing_states_without_any_inbox_scan_or_press() {
    let mut tick = 0;
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        assert_eq!(request["op"], "game_state");
        let (state, processing) = match tick {
            0 => (None, true),
            1 => (Some("Messages"), true),
            2 => (Some("CanContinue"), true),
            _ => (Some("Match"), false),
        };
        tick += 1;
        reply(
            line,
            json!({"phase":"in_game","flow_state":state,"is_processing":processing,"open_panels":[]}),
        )
    });
    let _env = BridgeEnv::set(server.addr());
    let result = advance(&json!({"days_or_times":5})).unwrap();
    assert_eq!(result["stopped"], "match_day");
    assert_eq!(result["continues"], 0);
    assert_eq!(server.requests().len(), 4);
}

#[test]
fn a_set_piece_step_that_does_not_advance_is_not_confirmed() {
    let server = set_piece_server(true);
    let _env = BridgeEnv::set(server.addr());
    let error = set_pieces_setup(&json!({ "confirm": true })).unwrap_err();
    assert_eq!(error.code, Code::NotConfirmed);
    assert!(error.message.contains("step 2 of 6"), "{}", error.message);
}

// ---------------------------------------------------------------------------------------------
// game_tactic_create
// ---------------------------------------------------------------------------------------------

/// The tactic wizard. Stage 0 is the style page, a virtualised list of 11 rows in a scroll view
/// that binds six rows at a time (rows 0 to 5 at the top, 5 to 10 at the bottom, offset 400);
/// stage 1 and 2 are the formation pages, plain lists; stage 3 is the closed wizard. The next
/// button is disabled until an option is chosen. A formation page opens on its "Sugerido" tab
/// (three rows) and has a "Todos" tab (six rows) and a nameless back button beside its next
/// button, which goes back a page.
fn tactic_server() -> ScriptedServer {
    tactic_server_from(0)
}

/// [`tactic_server`] starting at stage -1: the tactics screen on an existing tactic, whose
/// picker's Add dropdown opens a floating menu; its first row opens the wizard.
fn tactic_server_from(start: i32) -> ScriptedServer {
    tactic_server_with(start, false)
}

/// [`tactic_server_from`]; `cluttered` puts the wizard the way the live tree can: behind more
/// shown buttons than one `ui_find` returns, inside a container named `Background`, with its
/// formation tabs as buttons under a `BackgroundStyleSetter` and named `tab-no-background`.
fn tactic_server_with(start: i32, cluttered: bool) -> ScriptedServer {
    const WIZARD: &str = "TacticalPlannerCreateNewTactic";
    let (mut stage, mut offset, mut chosen, mut menu, mut all) =
        (start, 0.0_f64, false, false, false);
    ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let mut elements = Vec::new();
        if cluttered && (0..3).contains(&stage) {
            for button in 0..250 {
                elements.push(el(
                    &format!("0/1/{button}"),
                    "SIButton",
                    "",
                    "",
                    &["TacticalPlannerTool", "Background"],
                ));
            }
        }
        if stage < 0 {
            let mut add = el("0/7/0", "VisualElement", "Add", "", &["tactics-picker"]);
            // Stage -2: every slot used, the Add control hidden.
            add["shown"] = json!(stage == -1);
            elements.push(add);
            elements.push(el(
                "0/7/1/0",
                "SIDropdown",
                "dropdown-base-no-background",
                "",
                &["dropdown", "tactics-picker"],
            ));
            if menu {
                for row in 0..3 {
                    elements.push(el(
                        &format!("0/19/0/{row}"),
                        "DropdownRow",
                        "",
                        "",
                        &["View", "FloatingElement"],
                    ));
                }
            }
        }
        if (0..3).contains(&stage) {
            elements.push(el(
                "0/2",
                "SIElement",
                "TacticalPlannerCreateNewTactic",
                "",
                &[],
            ));
        }
        let rows: Vec<(usize, String)> = match stage {
            0 => {
                elements.push(el("0/2/0", "SIScrollView", "", "", &[]));
                let range = if offset == 0.0 { 0..6 } else { 5..11 };
                range.map(|row| (row, format!("Style {row}"))).collect()
            }
            1 => (0..if all { 6 } else { 3 })
                .map(|row| (row, format!("Formation {row}")))
                .collect(),
            2 => (0..if all { 6 } else { 3 })
                .map(|row| (row, format!("Defence {row}")))
                .collect(),
            _ => Vec::new(),
        };
        if (1..3).contains(&stage) {
            elements.push(el("0/2/5/0", "SIText", "", "Todos", &[]));
            elements.push(el("0/2/5/1", "SIText", "", "Sugerido", &[]));
            if cluttered {
                for tab in ["0/2/5/2", "0/2/5/3"] {
                    elements.push(el(
                        tab,
                        "SIButton",
                        "tab-no-background",
                        "",
                        &["BackgroundStyleSetter", WIZARD, "Background"],
                    ));
                }
            }
            let ancestors: &[&str] = if cluttered {
                &[WIZARD, "Background"]
            } else {
                &[]
            };
            elements.push(el("0/2/8", "SIButton", "", "", ancestors));
        }
        let (anchor, base, next) = match stage {
            0 => ("tac-styles-options", "0/2/0/0", "ip-vis"),
            1 => ("ip-formation", "0/2/1/0", "oop-vis"),
            _ => ("oop-formation", "0/2/2/0", "confirm-vis"),
        };
        for (row, label) in &rows {
            let path = format!("{base}/{row}");
            elements.push(el(&path, "SIRadioButton", "", "", &[anchor]));
            if stage == 1 {
                // Live, a suggested formation's badge comes first and is also named title.
                elements.push(el(
                    &format!("{path}/00"),
                    "SIText",
                    "title",
                    "Sugerido",
                    &["suggested-visible", anchor],
                ));
            }
            elements.push(el(
                &format!("{path}/0"),
                "SIText",
                "title",
                label,
                &[anchor],
            ));
            elements.push(el(&format!("{path}/1"), "SIText", "", "badge", &[anchor]));
        }
        if (0..3).contains(&stage) {
            let mut button = el("0/2/9", "SIButton", "", "", &[next]);
            button["enabled"] = json!(chosen);
            elements.push(button);
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => game_state(&["TacticalPlannerTool"]),
            "ui_find" => find_in(&elements, &request),
            "ui_set_value" => {
                offset = request["value"].as_f64().unwrap();
                json!({"value": offset, "max": 400.0})
            }
            "ui_press" => {
                let path = request["path"].as_str().unwrap();
                if path == "0/7/1/0" {
                    menu = true;
                } else if path == "0/19/0/0" {
                    stage = 0;
                } else if path == "0/2/9" {
                    stage += 1;
                    (chosen, all) = (false, false);
                } else if path == "0/2/8" {
                    stage -= 1;
                    (chosen, all) = (false, false);
                } else if path == "0/2/5/0" {
                    all = true;
                } else {
                    chosen = true;
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    })
}

#[test]
fn the_tactic_wizard_takes_the_labels_it_is_given_and_scrolls_to_them() {
    let server = tactic_server();
    let _env = BridgeEnv::set(server.addr());
    let reply = tactic_create(&json!({
        "style": "style 9", "in_possession": "Formation 2",
    }))
    .unwrap();
    assert_eq!(reply["created"], json!(true));
    assert_eq!(reply["style"], json!("Style 9"));
    assert_eq!(reply["in_possession"], json!("Formation 2"));
    assert_eq!(
        reply["out_of_possession"],
        json!("Defence 0"),
        "the first by default"
    );
    assert_eq!(reply["options"]["style"].as_array().unwrap().len(), 11);
    assert_eq!(
        reply["options"]["in_possession"],
        json!(["Formation 0", "Formation 1", "Formation 2"])
    );
    let requests = server.requests();
    assert_eq!(
        presses(&requests),
        [
            "0/2/0/0/9",
            "0/2/9", // style 9, next
            "0/2/1/0/2",
            "0/2/9", // formation 2, next
            "0/2/2/0/0",
            "0/2/9", // defence 0, confirm
        ]
    );
    assert!(
        requests
            .iter()
            .any(|request| request["op"] == json!("ui_set_value")
                && request["value"] == json!(400.0)),
        "the style list was scrolled to its end"
    );
}

#[test]
fn the_tactic_wizard_opens_from_the_pickers_add_menu_when_a_tactic_is_shown() {
    let server = tactic_server_from(-1);
    let _env = BridgeEnv::set(server.addr());
    let reply = tactic_create(&json!({})).unwrap();
    assert_eq!(
        reply["in_possession"],
        json!("Formation 0"),
        "not its Sugerido badge"
    );
    assert_eq!(
        &presses(&server.requests())[..3],
        ["0/7/1/0", "0/19/0/0", "0/2/0/0/0"]
    );
}

#[test]
fn the_tactic_wizard_is_refused_when_every_tactic_slot_is_used() {
    let server = tactic_server_from(-2);
    let _env = BridgeEnv::set(server.addr());
    let error = tactic_create(&json!({})).unwrap_err();
    assert_eq!(error.code, Code::PreconditionFailed);
    assert!(
        error.message.contains("every tactic slot"),
        "{}",
        error.message
    );
    assert!(presses(&server.requests()).is_empty());
}

#[test]
fn the_tactic_wizard_refuses_a_label_it_does_not_offer_and_presses_nothing() {
    let server = tactic_server();
    let _env = BridgeEnv::set(server.addr());
    let error = tactic_create(&json!({"style": "Catenaccio"})).unwrap_err();
    assert_eq!(error.code, Code::InvalidArgument);
    let details = error.details.unwrap();
    assert_eq!(details["options"].as_array().unwrap().len(), 11);
    assert_eq!(details["step"], json!("style"));
    assert!(presses(&server.requests()).is_empty());
}

#[test]
fn the_tactic_wizard_left_on_a_formation_page_is_walked_back_to_the_style_first() {
    // Live (2026-12-09): the game kept the wizard on page 3 after a refused call, even across
    // screens, and every later call waited for the style page in vain.
    let server = tactic_server_from(2);
    let _env = BridgeEnv::set(server.addr());
    let reply = tactic_create(&json!({"style": "Style 1"})).unwrap();
    assert_eq!(reply["created"], json!(true));
    assert_eq!(reply["style"], json!("Style 1"));
    assert_eq!(
        presses(&server.requests()),
        [
            "0/2/8",
            "0/2/8", // back to page 2, back to page 1
            "0/2/0/0/1",
            "0/2/9",
            "0/2/1/0/0",
            "0/2/9",
            "0/2/2/0/0",
            "0/2/9",
        ]
    );
}

#[test]
fn the_back_button_is_found_among_tab_buttons_under_background_containers() {
    // "Background" holds "back" but is not the back button; and the screen behind the wizard
    // holds more shown buttons than one unscoped `ui_find` returns.
    let server = tactic_server_with(2, true);
    let _env = BridgeEnv::set(server.addr());
    let reply = tactic_create(&json!({"style": "Style 1"})).unwrap();
    assert_eq!(reply["created"], json!(true));
    assert_eq!(&presses(&server.requests())[..2], ["0/2/8", "0/2/8"]);
}

#[test]
fn says_back_reads_words_not_substrings() {
    for name in [
        "Back",
        "back-button",
        "BackButton",
        "btn_prev",
        "PreviousStep",
        "<back>",
    ] {
        assert!(says_back(name), "{name}");
    }
    for name in [
        "Background",
        "BackgroundStyleSetter",
        "tab-no-background",
        "feedback",
        "fallback",
        "playback",
        "Preview",
    ] {
        assert!(!says_back(name), "{name}");
    }
}

#[test]
fn a_refused_formation_walks_the_wizard_back_so_the_retry_starts_clean() {
    let server = tactic_server();
    let _env = BridgeEnv::set(server.addr());
    let error = tactic_create(&json!({"out_of_possession": "4-4-2"})).unwrap_err();
    assert_eq!(error.code, Code::InvalidArgument);
    let details = error.details.clone().unwrap();
    assert_eq!(details["step"], json!("out_of_possession"));
    assert_eq!(details["wizard_rewound"], json!(true));
    assert_eq!(
        details["options"],
        json!([
            "Defence 0",
            "Defence 1",
            "Defence 2",
            "Defence 3",
            "Defence 4",
            "Defence 5"
        ]),
        "the refusal lists every formation, from the Todos tab"
    );
    assert_eq!(
        &presses(&server.requests())[4..],
        ["0/2/5/0", "0/2/8", "0/2/8"],
        "Todos tried, then back twice; nothing chosen on page 3"
    );

    let reply = tactic_create(&json!({"out_of_possession": "Defence 1"})).unwrap();
    assert_eq!(reply["created"], json!(true));
    assert_eq!(reply["out_of_possession"], json!("Defence 1"));
}

#[test]
fn a_formation_missing_from_the_suggested_tab_is_taken_from_todos() {
    let server = tactic_server();
    let _env = BridgeEnv::set(server.addr());
    let reply = tactic_create(&json!({
        "in_possession": "Formation 4", "out_of_possession": "Defence 2",
    }))
    .unwrap();
    assert_eq!(reply["in_possession"], json!("Formation 4"));
    assert_eq!(reply["out_of_possession"], json!("Defence 2"));
    assert_eq!(
        reply["options"]["in_possession"].as_array().unwrap().len(),
        6,
        "the options of the tab it was chosen from"
    );
    assert_eq!(
        &presses(&server.requests())[2..],
        [
            "0/2/5/0",
            "0/2/1/0/4",
            "0/2/9", // Todos, formation 4, next
            "0/2/2/0/2",
            "0/2/9", // defence 2 is suggested: no tab press
        ]
    );
}

#[test]
fn a_random_tactic_reports_its_seed_and_replays() {
    let first = {
        let server = tactic_server();
        let _env = BridgeEnv::set(server.addr());
        tactic_create(&json!({"random": true, "seed": 5})).unwrap()
    };
    let second = {
        let server = tactic_server();
        let _env = BridgeEnv::set(server.addr());
        tactic_create(&json!({"random": true, "seed": 5})).unwrap()
    };
    assert_eq!(first["seed"], json!(5));
    assert_eq!(first["random"], json!(true));
    assert_eq!(first["style"], second["style"]);
    assert_eq!(first["in_possession"], second["in_possession"]);
}

// ---------------------------------------------------------------------------------------------
// game_meeting
// ---------------------------------------------------------------------------------------------

/// A team meeting of three rounds: two groups, two options, then the end option. `exit_only`
/// replaces the end option with the card's exit. The card closes when the end is pressed.
fn meeting_server(exit_only: bool) -> ScriptedServer {
    meeting_inbox_server(exit_only, None)
}

fn meeting_inbox_server(exit_only: bool, resolves: Option<bool>) -> ScriptedServer {
    let (mut round, mut open) = (0, true);
    ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let anchors = ["StandardButton", "NewsResponseOptionalButtons"];
        let mut elements = vec![el(
            "0/4",
            "SIElement",
            "NewsResponseOptionalButtons",
            "",
            &[],
        )];
        let option = |path: &str, text: &str| el(path, "SIText", "text", text, &anchors);
        let title = |path: &str, text: &str| {
            el(
                path,
                "SIText",
                "GroupTitle",
                text,
                &["NewsResponseOptionalButtons"],
            )
        };
        match round {
            0 => {
                elements.push(title("0/4/0/0", "Convencer"));
                elements.push(option("0/4/0/1/0/0", "Vou falar com ele."));
                // The badge is a separate wrapper and must not consume its own option index.
                elements.push(option("0/4/0/1/2/0", "Promessa"));
                elements.push(option("0/4/0/1/1/0", "Elogio"));
                elements.push(title("0/4/1/0", "Neutro"));
                elements.push(option("0/4/1/1/0/0", "Calma"));
            }
            1 => {
                elements.push(title("0/4/0/0", "Reação"));
                elements.push(option("0/4/0/1/0/0", "Boa"));
                elements.push(option("0/4/0/1/1/0", "Má"));
            }
            _ if exit_only => {
                elements.clear();
                elements.push(el("0/9", "SIText", "continue-text", "Sair da reunião", &[]));
            }
            _ => elements.push(option("0/4/0/1/0/0", "Terminar conversa")),
        }
        if exit_only && round < 2 {
            elements.push(el("0/9", "SIText", "continue-text", "Sair da reunião", &[]));
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec![];
                if resolves.is_some() {
                    panels.push(INBOX);
                }
                if open {
                    panels.push(MEETING);
                }
                game_state(&panels)
            }
            "inbox_list" => {
                let resolved = !open && resolves == Some(true);
                // New messages can reorder the inbox between these two reads.
                json!({"partial":false,"messages":[{"index": if open {1} else {2},"id":"meeting:7",
                    "can_respond":!resolved,"responded":resolved},{"index":0,"id":"old:9","responded":true}]})
            }
            "ui_find" => find_in(&elements, &request),
            "ui_press" => {
                let path = request["path"].as_str().unwrap();
                if path == "0/9" || (round >= 2 && path == "0/4/0/1/0/0") {
                    open = false;
                } else {
                    round += 1;
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    })
}

#[test]
fn a_player_and_agent_meeting_is_driven_through_sub_actions_and_exit() {
    let mut round = 0usize;
    let mut open = true;
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let mut elements = Vec::new();
        match round {
            0 => {
                elements.push(el("0/5/0/sub", "VisualElement", "SubActions", "", &[]));
                elements.push(el(
                    "0/5/0/sub/0/0",
                    "SIText",
                    "text",
                    "Será que podes dar uma palavrinha ao William Kokolo?",
                    &["StandardButton", "SubActions"],
                ));
            }
            _ => {
                elements.push(el(
                    "0/5/0/exit",
                    "VisualElement",
                    "NewsResponseOptionalButtons",
                    "",
                    &[],
                ));
                elements.push(el(
                    "0/5/0/exit/0/0",
                    "SIText",
                    "text",
                    "Terminar conversa",
                    &["StandardButton", "NewsResponseOptionalButtons"],
                ));
            }
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => game_state(if open {
                &["PlayerAndAgentMeetingDynamicCard"]
            } else {
                &[]
            }),
            "ui_find" => find_in(&elements, &request),
            "ui_press" => {
                let path = request["path"].as_str().unwrap();
                if round >= 1 && path == "0/5/0/exit/0/0" {
                    open = false;
                } else {
                    round += 1;
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    });
    let _env = BridgeEnv::set(server.addr());
    let listed = meeting(&json!({"list_only": true})).unwrap();
    assert_eq!(listed["panel"], json!("PlayerAndAgentMeetingDynamicCard"));
    assert_eq!(listed["groups"][0]["options"].as_array().unwrap().len(), 1);

    let reply = meeting(&json!({})).unwrap();
    assert_eq!(reply["closed"], json!(true));
    assert_eq!(reply["concluded"], json!(true));
    assert_eq!(
        presses(&server.requests()),
        ["0/5/0/sub/0/0", "0/5/0/exit/0/0"]
    );
}

/// An agent's availability chat (`QuickChatDynamicCard`, live 2026-12-09 on Nico Williams): two
/// rounds of answer buttons, then only "Terminar conversa" under `ExitButtonsVisible`.
///
/// With `background` the screen behind the card keeps a shown `continue-text` in its title bar, as
/// the player report and the portal do live: it must never be taken for the chat's exit.
fn quick_chat_server(background: bool) -> ScriptedServer {
    let mut round = 0usize;
    let mut open = true;
    ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let anchors = [
            "StandardButton",
            "SpeakToMeetingAnswerActionButton",
            "NewsResponseOptionalButtons",
        ];
        let option = |path: &str, text: &str| el(path, "SIText", "text", text, &anchors);
        let mut elements = vec![
            el("0", "SIElement", "QuickChatDynamicCard", "", &[]),
            el(
                "0/6/2",
                "SIText",
                "text",
                "Qual o interesse do seu clube em Nico Williams?",
                &["NPCBubbleFrame"],
            ),
        ];
        if background {
            elements.push(el(
                "1/0/3",
                "SIText",
                "continue-text",
                "Continuar",
                &["TitleBar", "PlayerReport"],
            ));
        }
        match round {
            0 => {
                elements.push(el(
                    "0/4",
                    "SIElement",
                    "NewsResponseOptionalButtons",
                    "",
                    &[],
                ));
                elements.push(option("0/4/0/0/0", "Muito interessado"));
                elements.push(option("0/4/0/1/0", "Interessado"));
                elements.push(option("0/4/0/2/0", "Ligeiramente interessado"));
            }
            1 => {
                elements.push(el(
                    "0/4",
                    "SIElement",
                    "NewsResponseOptionalButtons",
                    "",
                    &[],
                ));
                elements.push(option("0/4/0/0/0", "Concordar"));
                elements.push(option("0/4/0/1/0", "Contestar"));
            }
            _ => {
                elements.push(el("0/7", "SIElement", "ExitButtonsVisible", "", &[]));
                elements.push(el(
                    "0/7/0/0",
                    "SIText",
                    "text",
                    "Terminar conversa",
                    &["StandardButton", "ExitButtonsVisible"],
                ));
            }
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => game_state(if open {
                &["PortalScreen", "QuickChatDynamicCard"]
            } else {
                &["PortalScreen"]
            }),
            "ui_find" => find_in(&elements, &request),
            "ui_press" => {
                if request["path"] == json!("0/7/0/0") {
                    open = false;
                } else {
                    round += 1;
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    })
}

#[test]
fn a_quick_chat_is_listed_and_driven_to_terminar_conversa() {
    let server = quick_chat_server(false);
    let _env = BridgeEnv::set(server.addr());
    let listed = meeting(&json!({"list_only": true})).unwrap();
    assert_eq!(listed["panel"], json!("QuickChatDynamicCard"));
    assert_eq!(listed["groups"][0]["options"].as_array().unwrap().len(), 3);
    assert!(
        listed["prompts"]
            .as_array()
            .unwrap()
            .contains(&json!("Qual o interesse do seu clube em Nico Williams?"))
    );

    let held = meeting(&json!({"choices": [1, "Concordar"]})).unwrap();
    assert_eq!(held["closed"], json!(true));
    assert_eq!(held["concluded"], json!(true));
    assert_eq!(held["ended_with"], json!("Terminar conversa"));
    assert_eq!(held["rounds"], json!(2));
    assert_eq!(
        presses(&server.requests()),
        ["0/4/0/1/0", "0/4/0/0/0", "0/7/0/0"]
    );
    assert_eq!(
        open_screen_tool(&["QuickChatDynamicCard".to_string()]),
        Some("game_meeting")
    );
}

/// The screen behind a quick chat keeps a shown `continue-text`: the chat is still held round by
/// round and ended by "Terminar conversa", and the background button is never pressed.
#[test]
fn a_quick_chat_ignores_the_continue_button_of_the_screen_behind_it() {
    let server = quick_chat_server(true);
    let _env = BridgeEnv::set(server.addr());
    let listed = meeting(&json!({"list_only": true})).unwrap();
    assert_eq!(listed["exit_only"], json!(false));
    let held = meeting(&json!({"choices": [1, "Concordar"]})).unwrap();
    assert_eq!(held["concluded"], json!(true));
    assert_eq!(held["ended_with"], json!("Terminar conversa"));
    assert_eq!(held["rounds"], json!(2));
    assert_eq!(
        presses(&server.requests()),
        ["0/4/0/1/0", "0/4/0/0/0", "0/7/0/0"]
    );
}

#[test]
fn uefa_registration_titles_route_to_game_squad_register() {
    assert_eq!(
        tool_for(
            &[],
            &["As escolhas no plantel do Académico de Viseu", "Responder"]
        ),
        Some("game_squad_register")
    );
    assert_eq!(
        tool_for(
            &[],
            &[
                "Académico de Viseu inscreve jogadores para as próximas fases",
                "Responder"
            ]
        ),
        Some("game_squad_register")
    );
    assert_eq!(
        open_screen_tool(&["PlayerAndAgentMeetingDynamicCard".to_string()]),
        Some("game_meeting")
    );
    assert_eq!(
        open_screen_tool(&["BoardMeetingDynamicCard".to_string()]),
        Some("game_meeting")
    );
    assert_eq!(
        tool_for(&[], &["Gil Vicente propõe entrevista", "Ir a Entrevista"]),
        Some("game_job_interview")
    );
    assert_eq!(
        tool_for(&[], &["Club offers job interview", "Attend Interview"]),
        Some("game_job_interview")
    );
}

#[test]
fn job_interview_listing_requires_an_open_card_and_cannot_include_a_decision() {
    let name = "game_job_interview";
    let server = ScriptedServer::start(|line| reply(line, game_state(&[INBOX])));
    let _env = BridgeEnv::set(server.addr());
    for mut args in [
        json!({"list_only":true,"action":"reject","index":2}),
        json!({"list_only":true,"action":"decline"}),
        json!({"list_only":true,"action":"attend","index":2}),
        json!({"list_only":true,"index":2}),
        json!({"list_only":true,"choices":[0]}),
        json!({"list_only":true,"choices":[]}),
    ] {
        for apply in [false, true] {
            args["apply"] = json!(apply);
            assert!(crate::engine::requires_apply(name, &args));
            assert_eq!(
                crate::engine::execute(name, &args).unwrap_err().code,
                Code::InvalidArgument
            );
            assert_eq!(
                job_interview(&args).unwrap_err().code,
                Code::InvalidArgument
            );
        }
    }
    for action in ["attend", "reject"] {
        let preview = crate::engine::execute(name, &json!({"action":action,"index":2})).unwrap();
        assert_eq!(preview["dry_run"], true);
    }
    assert!(server.requests().is_empty());
    assert_eq!(
        crate::engine::execute(name, &json!({"list_only":true}))
            .unwrap_err()
            .code,
        Code::PreconditionFailed
    );
    assert!(server.requests().iter().all(|q| q["op"] == "game_state"));
}

#[test]
fn job_interview_listing_preserves_read_only_prompts_and_options() {
    let server = meeting_server(false);
    let _env = BridgeEnv::set(server.addr());
    for args in [
        json!({"list_only":true}),
        json!({"action":"attend","list_only":true}),
    ] {
        assert!(!crate::engine::requires_apply("game_job_interview", &args));
        let out = crate::engine::execute("game_job_interview", &args).unwrap();
        assert_eq!(out["listed"], true);
        assert_eq!(out["interview"], true);
        assert_eq!(out["groups"].as_array().unwrap().len(), 2);
    }
    assert!(server.requests().iter().all(|q| matches!(
        q["op"].as_str(),
        Some("game_state" | "ui_find" | "translations")
    )));
}

#[test]
fn job_interview_live_match_guard_precedes_any_inbox_access() {
    let server = ScriptedServer::start(|line| reply(line, json!({"is_live_match":true})));
    let _env = BridgeEnv::set(server.addr());
    for action in ["reject", "decline", "attend"] {
        let args = json!({"action":action,"index":2,"apply":true});
        assert!(crate::engine::execute("game_job_interview", &args).is_err());
    }
    assert_eq!(server.requests().len(), 3);
    assert!(server.requests().iter().all(|q| q["op"] == "game_state"));
}

fn interview_server(case: &'static str) -> ScriptedServer {
    let (mut lists, mut reads) = (0, 0);
    ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let result = match req["op"].as_str().unwrap() {
            "game_state" => json!({"is_live_match":false}),
            "inbox_list" => {
                lists += 1;
                let id = if case == "recycled" && lists > 1 {
                    "job:other"
                } else {
                    "job:7"
                };
                let title = match case {
                    "pt" => "Club propõe entrevista",
                    "other-message" => "Contract offer",
                    _ => "Club job interview",
                };
                json!({"partial":case=="partial", "messages":[
                    {"index":2,"id":id,"title":title,"can_respond":true,"responded":false}
                ]})
            }
            "inbox_options" => {
                reads += 1;
                let mut option = json!({"index":1,"label":"Rejeitar Entrevista","dispatchable":true,"disabled":false,"simple":true,"needs_popup":false,"needs_navigation":false,"response_id":3,"response_value":1});
                let mut other = json!({"index":0,"label":"Ir a Entrevista","dispatchable":false,"disabled":false});
                match case {
                    "en" => option["label"] = json!("Decline Interview"),
                    "unrelated" => option["label"] = json!("Attend Interview"),
                    "fuzzy" => option["label"] = json!("Reject all player transfers"),
                    "disabled" => option["disabled"] = json!(true),
                    "unavailable" => option["dispatchable"] = json!(false),
                    "ambiguous" => other["label"] = option["label"].clone(),
                    "collision" => other["index"] = option["index"].clone(),
                    "missing" => option["index"] = Value::Null,
                    "negative" => option["index"] = json!(-1),
                    "mismatch" => option["index"] = json!(2),
                    "navigation" => option["needs_navigation"] = json!(true),
                    "malformed" => option["simple"] = Value::Null,
                    "no-response" => option["response_value"] = json!(-1),
                    "drift" if reads > 1 => option["response_id"] = json!(4),
                    _ => {}
                }
                json!({"index":2,"can_respond":true,"responded":case=="answered","note":null,"options":[other,option]})
            }
            "inbox_respond" => {
                assert_eq!(req["index"], 2);
                assert_eq!(req["option_index"], 1);
                json!({"verified":true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    })
}

#[test]
fn job_interview_reject_dispatches_decline_option() {
    for (case, action, label) in [
        ("pt", "reject", "Rejeitar Entrevista"),
        ("en", "decline", "Decline Interview"),
    ] {
        let server = interview_server(case);
        let _env = BridgeEnv::set(server.addr());
        let out = crate::engine::execute(
            "game_job_interview",
            &json!({"index":2,"action":action,"apply":true}),
        )
        .unwrap();
        assert_eq!(out["action"], "reject");
        assert_eq!(out["label"], label);
        assert_eq!(
            server
                .requests()
                .iter()
                .filter(|q| q["op"] == "inbox_respond")
                .count(),
            1
        );
    }
}

#[test]
fn job_interview_never_guesses_a_rejection_or_uses_a_stale_response() {
    for case in [
        "recycled",
        "partial",
        "unrelated",
        "fuzzy",
        "disabled",
        "unavailable",
        "ambiguous",
        "collision",
        "missing",
        "negative",
        "mismatch",
        "other-message",
        "navigation",
        "malformed",
        "no-response",
        "drift",
        "answered",
    ] {
        let server = interview_server(case);
        let _env = BridgeEnv::set(server.addr());
        let args = json!({"index":2,"action":"reject","apply":true});
        assert_eq!(
            crate::engine::execute("game_job_interview", &args)
                .unwrap_err()
                .code,
            Code::PreconditionFailed,
            "{case}"
        );
        assert!(
            server.requests().iter().all(|q| matches!(
                q["op"].as_str(),
                Some("game_state" | "inbox_list" | "inbox_options")
            )),
            "{case}"
        );
    }
}

#[test]
fn job_interview_validates_action() {
    let err = job_interview(&json!({"action": "bogus"})).unwrap_err();
    assert_eq!(err.code, Code::InvalidArgument);
    let err2 = job_interview(&json!({"action": "reject"})).unwrap_err();
    assert_eq!(err2.code, Code::InvalidArgument);
}

#[test]
fn a_meeting_follows_the_choices_and_ends_with_the_end_option() {
    let server = meeting_server(false);
    let _env = BridgeEnv::set(server.addr());
    let reply = meeting(&json!({"choices": ["elogio", 1]})).unwrap();
    assert_eq!(reply["closed"], json!(true));
    assert_eq!(reply["rounds"], json!(2));
    assert_eq!(reply["ended_with"], json!("Terminar conversa"));
    assert_eq!(reply["concluded"], json!(true));
    let transcript = reply["transcript"].as_array().unwrap();
    assert_eq!(transcript.len(), 2);
    assert_eq!(transcript[0]["groups"].as_array().unwrap().len(), 2);
    assert_eq!(transcript[0]["groups"][0]["title"], json!("Convencer"));
    assert_eq!(transcript[0]["chosen"]["label"], json!("Elogio"));
    assert_eq!(transcript[0]["chosen"]["group"], json!("Convencer"));
    assert_eq!(transcript[1]["chosen"]["label"], json!("Má"));
    assert_eq!(
        presses(&server.requests()),
        ["0/4/0/1/1/0", "0/4/0/1/1/0", "0/4/0/1/0/0"]
    );
}

#[test]
fn a_meeting_without_choices_takes_the_first_option_until_it_ends() {
    let server = meeting_server(false);
    let _env = BridgeEnv::set(server.addr());
    let reply = meeting(&json!({})).unwrap();
    assert_eq!(reply["closed"], json!(true));
    assert_eq!(reply["rounds"], json!(3));
    let transcript = reply["transcript"].as_array().unwrap();
    let chosen: Vec<&str> = transcript
        .iter()
        .map(|round| round["chosen"]["label"].as_str().unwrap())
        .collect();
    assert_eq!(chosen, ["Vou falar com ele.", "Boa", "Terminar conversa"]);
}

#[test]
fn a_stable_exit_only_after_the_final_answer_dismisses_a_completed_meeting() {
    let server = meeting_server(true);
    let _env = BridgeEnv::set(server.addr());
    let reply = meeting(&json!({"choices": [0, 0]})).unwrap();
    assert_eq!(reply["ended_with"], json!("completed"));
    assert_eq!(reply["closed"], json!(true));
    assert_eq!(reply["concluded"], json!(true));
    assert_eq!(presses(&server.requests()).last().unwrap(), "0/9");
}

#[test]
fn terminal_dismissal_checks_the_same_inbox_id_not_its_old_index() {
    for resolves in [false, true] {
        let server = meeting_inbox_server(true, Some(resolves));
        let _env = BridgeEnv::set(server.addr());
        let reply = meeting(&json!({"choices":[0,0]})).unwrap();
        assert_eq!(reply["closed"], true);
        assert_eq!(reply["concluded"], resolves);
        assert_eq!(
            reply["ended_with"],
            if resolves { "completed" } else { "exit" }
        );
        assert_eq!(
            ops(&server.requests())
                .iter()
                .filter(|&&s| s == "inbox_list")
                .count(),
            2
        );
    }
}

#[test]
fn a_resolved_inbox_row_is_authoritative_even_if_an_option_is_still_drawn() {
    let server = meeting_inbox_server(true, Some(true));
    let _env = BridgeEnv::set(server.addr());
    let reply = meeting(&json!({"choices":[0]})).unwrap();
    assert_eq!(reply["rounds"], 1);
    assert_eq!(reply["ended_with"], "completed");
    assert_eq!(reply["concluded"], true);
}

#[test]
fn leaving_while_another_answer_is_available_is_not_completion() {
    let server = meeting_server(true);
    let _env = BridgeEnv::set(server.addr());
    let reply = meeting(&json!({"choices":[0]})).unwrap();
    assert_eq!(reply["ended_with"], "exit");
    assert_eq!(reply["concluded"], false);
    assert_eq!(reply["rounds"], 1);
    assert_eq!(presses(&server.requests()).last().unwrap(), "0/9");
}

#[test]
fn a_meeting_lists_without_pressing_and_refuses_an_unknown_choice() {
    let server = meeting_server(false);
    let _env = BridgeEnv::set(server.addr());
    let listed = meeting(&json!({"list_only": true})).unwrap();
    assert_eq!(listed["listed"], json!(true));
    assert_eq!(listed["groups"][1]["options"][0]["label"], json!("Calma"));
    assert_eq!(listed["groups"][1]["options"][0]["index"], json!(2));

    let error = meeting(&json!({"choices": ["Insulto"]})).unwrap_err();
    assert_eq!(error.code, Code::InvalidArgument);
    assert_eq!(
        error.details.unwrap()["options"].as_array().unwrap().len(),
        3
    );
    assert!(presses(&server.requests()).is_empty());
}

#[test]
fn a_meeting_that_is_not_open_says_how_to_open_it() {
    let server = ScriptedServer::start(|line| reply(line, game_state(&[])));
    let _env = BridgeEnv::set(server.addr());
    let error = meeting(&json!({})).unwrap_err();
    assert_eq!(error.code, Code::PreconditionFailed);
    assert!(error.next_step.contains("game_inbox_open_action"));
}

// ---------------------------------------------------------------------------------------------
// game_inbox_open_action
// ---------------------------------------------------------------------------------------------

/// An inbox with one message whose two actions open the tactics screen or close the message.
fn inbox_server() -> ScriptedServer {
    let (mut inbox, mut opened, mut tactics) = (false, false, false);
    ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let bar = ["PortalMessagesToolActionBar"];
        let mut elements = Vec::new();
        if inbox {
            elements.push(el("0/5", "Panel", "PortalMessagesTool", "", &[]));
            elements.push(el("0/5/0", "SIButton", "NewsItemButton", "", &[]));
            elements.push(el(
                "0/5/0/1",
                "SIText",
                "MessageHeadline",
                "Introdução às <link=\"0\"><style=\"Norml\">tácticas</style></link>",
                &["NewsItemButton"],
            ));
        }
        if opened {
            elements.push(el("0/6/0/0", "SIText", "Title", "Abrir tácticas", &bar));
            elements.push(el("0/6/1/0", "SIText", "Title", "Fechar", &bar));
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = Vec::new();
                if inbox {
                    panels.push("PortalMessagesTool");
                }
                if tactics {
                    panels.push("TacticalPlannerTool");
                }
                game_state(&panels)
            }
            "inbox_list" => json!({"messages": [{
                "index": 0, "id": "a:1", "title": "Introdução às tácticas",
                "read": false, "can_respond": true, "responded": false,
            }]}),
            "open_tab" => {
                inbox = true;
                json!({"dispatched": true})
            }
            "ui_find" => find_in(&elements, &request),
            "ui_press" => {
                match request["path"].as_str().unwrap() {
                    "0/5/0" => opened = true,
                    "0/6/0/0" => tactics = true,
                    _ => {}
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    })
}

#[test]
fn an_inbox_action_is_pressed_by_label_and_the_new_screen_is_named() {
    let server = inbox_server();
    let _env = BridgeEnv::set(server.addr());
    let reply = inbox_open_action(&json!({"index": 0, "action": "abrir TÁCTICAS"})).unwrap();
    assert_eq!(reply["pressed"], json!("Abrir tácticas"));
    assert_eq!(reply["opened"], json!(["TacticalPlannerTool"]));
    assert_eq!(reply["next_step"], json!("Call game_tactic_create."));
    assert_eq!(presses(&server.requests()), ["0/5/0", "0/6/0/0"]);
}

#[test]
fn an_inbox_message_with_several_actions_lists_them_and_presses_none() {
    let server = inbox_server();
    let _env = BridgeEnv::set(server.addr());
    let reply = inbox_open_action(&json!({})).unwrap();
    assert_eq!(reply["pressed"], Value::Null);
    assert_eq!(reply["actions"], json!(["Abrir tácticas", "Fechar"]));
    assert_eq!(
        presses(&server.requests()),
        ["0/5/0"],
        "only the message was opened"
    );
}

#[test]
fn an_inbox_action_the_message_does_not_offer_is_refused_with_the_options() {
    let server = inbox_server();
    let _env = BridgeEnv::set(server.addr());
    let error = inbox_open_action(&json!({"action": "Nada"})).unwrap_err();
    assert_eq!(error.code, Code::InvalidArgument);
    assert_eq!(
        error.details.unwrap()["options"],
        json!(["Abrir tácticas", "Fechar"])
    );
}

#[test]
fn an_unknown_message_index_is_not_found() {
    let server = inbox_server();
    let _env = BridgeEnv::set(server.addr());
    let error = inbox_open_action(&json!({"index": 7})).unwrap_err();
    assert_eq!(error.code, Code::NotFound);
}

// ---------------------------------------------------------------------------------------------
// game_advance
// ---------------------------------------------------------------------------------------------

/// A game for the advance loop. Each Continue moves to the next state of `continues`; a message
/// in `messages` is answered through `inbox_respond`. The title-bar button opens the inbox, and
/// the mark-all-read control returns the game to `CanContinue` when `marks_clear`.
struct Script {
    state: &'static str,
    continues: Vec<&'static str>,
    messages: Vec<Value>,
    options: Value,
    marks_clear: bool,
}

fn game_server(script: Script) -> ScriptedServer {
    let Script {
        mut state,
        continues,
        mut messages,
        options,
        marks_clear,
    } = script;
    let mut continues = continues.into_iter();
    let mut inbox = false;
    ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let elements = vec![
            el("0/1", "SIButton", "continue-button", "", &[]),
            el("0/2", "SIEnabled", "MarkAllReadEnabled", "", &[]),
        ];
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game", "flow_state": state, "is_processing": false,
                "open_panels": if inbox { json!(["PortalMessagesTool"]) } else { json!([]) },
            }),
            "continue_game" => {
                state = continues.next().expect("a scripted state per continue");
                json!({"flow_state": state, "stopped_reason": "flow_state"})
            }
            "inbox_list" => json!({"messages": messages}),
            "inbox_options" => json!({"options": options}),
            "inbox_respond" => {
                messages[0]["responded"] = json!(true);
                // Sending the assistant ends the conference's hold, as live.
                if state == "PressConference" {
                    state = "CanContinue";
                }
                json!({"dispatched": true, "verified": true})
            }
            "ui_find" => find_in(&elements, &request),
            "ui_press" => {
                match request["path"].as_str().unwrap() {
                    "0/1" => inbox = true,
                    "0/2" if marks_clear => state = "CanContinue",
                    _ => {}
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    })
}

fn ops(requests: &[Value]) -> Vec<&str> {
    requests
        .iter()
        .map(|request| request["op"].as_str().unwrap())
        .collect()
}

#[test]
fn advance_stops_on_a_new_decision_without_answering_it() {
    let server = game_server(Script {
        state: "CanContinue",
        continues: vec!["Messages", "CanContinue"],
        messages: vec![json!({
            "index": 3, "id": "a:7", "title": "Holmes pede para discutir assuntos pessoais",
            "read": false, "can_respond": true, "responded": false,
        })],
        options: json!([
            {"index": 0, "label": "Discutir Problema com Holmes", "dispatchable": false, "needs_navigation": true},
            {"index": 1, "label": "Rejeitar", "dispatchable": true},
        ]),
        marks_clear: true,
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({"days_or_times": 2})).unwrap();
    assert_eq!(reply["stopped"], json!("blocked"));
    assert_eq!(reply["continues"], json!(1));
    assert_eq!(reply["blocker"]["index"], json!(3));
    assert_eq!(reply["blocker"]["reason"], json!(A_DECISION));
    assert_eq!(reply["blocker"]["options"].as_array().unwrap().len(), 2);
    assert_eq!(reply["blocker"]["decisions"][0]["index"], json!(3));
    assert_eq!(reply["blocker"].get("new"), None);
    let next_step = reply["next_step"].as_str().unwrap();
    assert!(next_step.contains("game_inbox_respond"), "{next_step}");
    let actions: Vec<&str> = reply["log"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, ["continue", "left_unanswered"]);
    let retry = advance(&json!({"days_or_times": 2})).unwrap();
    assert_eq!(retry["stopped"], json!("blocked"));
    assert_eq!(retry["continues"], json!(0));
    assert_eq!(retry["blocker"]["index"], json!(3));
    assert!(!ops(&server.requests()).contains(&"ui_press"));
    assert!(!ops(&server.requests()).contains(&"inbox_respond"));
}

#[test]
fn advance_sends_the_assistant_to_the_press_conference() {
    let server = game_server(Script {
        state: "PressConference",
        continues: vec!["CanContinue"],
        messages: vec![json!({
            "index": 0, "id": "a:1", "title": "Conferência de imprensa pós-jogo", "read": true,
            "priority": true, "can_respond": true, "responded": false,
        })],
        options: json!([
            {"index": 0, "label": "Ir à Conferência de Imprensa", "dispatchable": false, "needs_navigation": true},
            {"index": 1, "label": "Enviar Adjunto", "dispatchable": true},
        ]),
        marks_clear: false,
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({"days_or_times": 1})).unwrap();
    assert_eq!(reply["blocker"], Value::Null);
    assert_eq!(reply["log"][0]["action"], json!("answer"));
    assert_eq!(reply["log"][0]["option"], json!("Enviar Adjunto"));
    let requests = server.requests();
    let respond = requests
        .iter()
        .find(|request| request["op"] == json!("inbox_respond"))
        .unwrap();
    assert_eq!(respond["option_index"], json!(1));
}

#[test]
fn advance_answers_the_pre_match_conference_in_the_messages_state() {
    // "Conferência de imprensa de antevisão do jogo prestes a ter início", live 2026-12-01: it
    // came in `Messages`, not `PressConference`, with the same two options.
    let server = game_server(Script {
        state: "CanContinue",
        continues: vec!["Messages", "CanContinue"],
        messages: vec![json!({
            "index": 0, "id": "a:2", "title": "Conferência de imprensa de antevisão do jogo prestes a ter início",
            "read": false, "can_respond": true, "responded": false,
        })],
        options: json!([
            {"index": 0, "label": "Enviar Adjunto", "dispatchable": true, "disabled": false},
            {"index": 1, "label": "Ir à Conferência de Imprensa", "dispatchable": false, "needs_navigation": true},
        ]),
        marks_clear: true,
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({"days_or_times": 2})).unwrap();
    assert_eq!(reply["stopped"], json!("max_continues"));
    assert_eq!(reply["blocker"], Value::Null);
    assert_eq!(reply["log"][1]["action"], json!("answer"));
    assert_eq!(reply["log"][1]["option"], json!("Enviar Adjunto"));
}

#[test]
fn advance_with_answer_none_leaves_the_conference_too() {
    let server = game_server(Script {
        state: "CanContinue",
        continues: vec!["Messages", "CanContinue"],
        messages: vec![json!({
            "index": 0, "id": "a:2", "title": "Conferência de imprensa de antevisão do jogo prestes a ter início",
            "read": false, "can_respond": true, "responded": false,
        })],
        options: json!([
            {"index": 0, "label": "Enviar Adjunto", "dispatchable": true},
            {"index": 1, "label": "Ir à Conferência de Imprensa", "dispatchable": false, "needs_navigation": true},
        ]),
        marks_clear: true,
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({"days_or_times": 2, "answer": "none"})).unwrap();
    assert_eq!(reply["stopped"], json!("blocked"));
    assert!(!ops(&server.requests()).contains(&"inbox_respond"));
}

#[test]
fn answer_first_silent_is_refused() {
    let error = advance(&json!({"answer": "first_silent"})).unwrap_err();
    assert_eq!(error.code, Code::InvalidArgument);
}

#[test]
fn advance_goes_past_a_decision_already_read() {
    let server = game_server(Script {
        state: "CanContinue",
        continues: vec!["Messages", "CanContinue"],
        messages: vec![json!({
            "index": 3, "id": "a:7", "title": "Holmes pede para discutir assuntos pessoais",
            "read": true, "can_respond": true, "responded": false,
        })],
        options: json!([{"index": 1, "label": "Rejeitar", "dispatchable": true}]),
        marks_clear: true,
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({"days_or_times": 2})).unwrap();
    assert_eq!(reply["stopped"], json!("max_continues"));
    assert_eq!(reply["blocker"], Value::Null);
    assert!(!ops(&server.requests()).contains(&"inbox_respond"));
}

#[test]
fn advance_stops_on_a_message_that_needs_a_screen_and_names_the_tool() {
    let server = game_server(Script {
        state: "NeedAction",
        continues: vec![],
        messages: vec![json!({
            "index": 0, "id": "a:9", "title": "Conhecer os Jogadores", "read": true,
            "can_respond": true, "responded": false,
        })],
        options: json!([]),
        marks_clear: false,
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({})).unwrap();
    assert_eq!(reply["stopped"], json!("blocked"));
    assert_eq!(reply["continues"], json!(0));
    assert_eq!(reply["flow_state"], json!("NeedAction"));
    assert_eq!(reply["blocker"]["title"], json!("Conhecer os Jogadores"));
    assert_eq!(reply["blocker"]["tool"], json!("game_meeting"));
    let next_step = reply["next_step"].as_str().unwrap();
    assert!(
        next_step.contains("game_inbox_open_action with index 0"),
        "{next_step}"
    );
    assert!(next_step.contains("game_meeting"), "{next_step}");
    let requests = server.requests();
    assert!(!ops(&requests).contains(&"inbox_respond"));
    assert!(!ops(&requests).contains(&"continue_game"));
}

#[test]
fn advance_with_answer_none_still_lists_the_options_of_what_waits() {
    let server = game_server(Script {
        state: "NeedAction",
        continues: vec![],
        messages: vec![json!({
            "index": 2, "id": "a:3", "title": "Oferta", "read": false,
            "can_respond": true, "responded": false,
        })],
        options: json!([{"index": 1, "label": "Rejeitar", "dispatchable": true}]),
        marks_clear: false,
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({"answer": "none"})).unwrap();
    assert_eq!(reply["stopped"], json!("blocked"));
    assert_eq!(reply["log"][0]["action"], json!("left_unanswered"));
    assert_eq!(reply["blocker"]["index"], json!(2));
    // The options are read even when nothing is answered: the caller decides from them.
    assert_eq!(reply["blocker"]["options"][0]["label"], json!("Rejeitar"));
    let requests = server.requests();
    assert!(!ops(&requests).contains(&"inbox_respond"));
    assert!(ops(&requests).contains(&"inbox_options"));
    assert!(!ops(&requests).contains(&"ui_press"));
}

#[test]
fn advance_stops_on_a_match_day_without_pressing_anything() {
    let server = game_server(Script {
        state: "Fixtures",
        continues: vec![],
        messages: vec![],
        options: json!([]),
        marks_clear: false,
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({})).unwrap();
    assert_eq!(reply["stopped"], json!("match_day"));
    assert_eq!(reply["continues"], json!(0));
    assert!(
        reply["next_step"]
            .as_str()
            .unwrap()
            .contains("game_match_play")
    );
    assert_eq!(ops(&server.requests()), ["game_state"]);
}

#[test]
fn advance_stops_on_a_state_it_does_not_know() {
    let server = game_server(Script {
        state: "Surprise",
        continues: vec![],
        messages: vec![],
        options: json!([]),
        marks_clear: false,
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({})).unwrap();
    assert_eq!(reply["stopped"], json!("unknown_state"));
    assert!(
        reply["next_step"]
            .as_str()
            .unwrap()
            .contains("game_ui_find")
    );
}

#[test]
fn a_failure_in_the_middle_of_an_advance_keeps_the_log() {
    // The bridge answers game_state, then goes away on the continue.
    let mut calls = 0;
    let server = ScriptedServer::start(move |line| {
        calls += 1;
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("game_state") {
            return reply(line, game_state(&[]));
        }
        json!({"id": id_of(line), "ok": false, "error": format!("refused {calls}")}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let error = advance(&json!({})).unwrap_err();
    assert_eq!(error.code, Code::BackendError);
    let details = error.details.unwrap();
    assert_eq!(details["continues"], json!(0));
    assert_eq!(
        details["op"],
        json!("continue_game"),
        "the error's own details stay"
    );
}

#[test]
fn a_press_conference_opens_the_inbox_by_its_tab_not_by_the_conference_button() {
    let opened = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = opened.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let inbox = seen.load(std::sync::atomic::Ordering::SeqCst);
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game", "flow_state": "PressConference",
                "open_panels": if inbox { json!([INBOX]) } else { json!([]) },
            }),
            "open_tab" => {
                assert_eq!(request["panel"], json!(INBOX));
                seen.store(true, std::sync::atomic::Ordering::SeqCst);
                json!({"dispatched": true})
            }
            op => panic!("unexpected op {op}: the conference button must not be pressed"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    open_inbox_with_button("messages").unwrap();
    assert!(opened.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn with_nothing_waiting_the_inbox_opens_by_secondary_tab_event_first() {
    // 0: on TrainingScreen, 1: PortalScreen opened, 2: PortalMessagesTool opened via event.
    let stage = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
    let seen = stage.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let now = seen.load(std::sync::atomic::Ordering::SeqCst);
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game", "flow_state": "CanContinue",
                "open_panels": match now { 0 => json!(["TrainingScreen"]), 1 => json!([PORTAL]), _ => json!([PORTAL, INBOX]) },
            }),
            "open_tab" => {
                assert_eq!(request["panel"], json!(PORTAL));
                seen.store(1, std::sync::atomic::Ordering::SeqCst);
                json!({"dispatched": true})
            }
            "open_secondary_tab" => {
                assert_eq!(request["panel"], json!(INBOX));
                assert_eq!(
                    request["asset_guid"],
                    json!("b557c0aee6f6fcb4eb20a1212a26b388")
                );
                seen.store(2, std::sync::atomic::Ordering::SeqCst);
                json!({"dispatched": true})
            }
            op => panic!("unexpected op {op}: event path needs no UI presses"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    open_inbox_with_button("messages").unwrap();
    assert_eq!(stage.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn with_nothing_waiting_the_inbox_falls_back_to_portal_button_and_tab_on_older_bridge() {
    // 0: nothing open, 1: the portal open, 2: the inbox open.
    let stage = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
    let seen = stage.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let now = seen.load(std::sync::atomic::Ordering::SeqCst);
        let text = |path: &str, text: &str, ancestors: &[&str]| json!({"path": path, "text": text, "shown": true, "ancestors": ancestors});
        match request["op"].as_str().unwrap() {
            "open_secondary_tab" => {
                return json!({
                    "id": id_of(line), "ok": false,
                    "error": "NotSupportedException: unknown op 'open_secondary_tab'",
                })
                .to_string();
            }
            "open_tab" => {
                // Simulate a screen where open_tab(PortalScreen) does not open the portal.
                return json!({"id": id_of(line), "ok": true, "result": {"dispatched": true}})
                    .to_string();
            }
            _ => {}
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game", "flow_state": "CanContinue",
                "open_panels": match now { 0 => json!(["TrainingScreen"]), 1 => json!([PORTAL]), _ => json!([PORTAL, INBOX]) },
            }),
            "ui_find" => {
                let mut matches = vec![text("m/0", "PORTAL", &["PortalButton", "MenuBar"])];
                if now >= 1 {
                    matches.push(text(
                        "p/0",
                        "MENSAGENS",
                        &["Heading", "Messages", "Overview", "PortalScreen"],
                    ));
                    matches.push(text("t/0", "Visão Geral", &["View", "SecondaryTabsList"]));
                    matches.push(text("t/1", "Mensagens", &["View", "SecondaryTabsList"]));
                }
                json!({"matches": matches, "complete": true})
            }
            "ui_press" => {
                match (now, request["path"].as_str().unwrap()) {
                    (0, "m/0") => seen.store(1, std::sync::atomic::Ordering::SeqCst),
                    (1, "t/1") => seen.store(2, std::sync::atomic::Ordering::SeqCst),
                    (stage, path) => panic!("pressed {path} at stage {stage}"),
                }
                json!({"via": "SIButton.Submit"})
            }
            op => panic!("unexpected op {op}: the continue button must not be pressed"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    open_inbox_with_button("messages").unwrap();
    assert_eq!(stage.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn open_inbox_leaves_post_match_news_via_continue_instead_of_disabled_back_button() {
    // 0: PostMatchNewsPanel open (BackButton disabled), 1: PortalScreen open, 2: INBOX open.
    let stage = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
    let seen = stage.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let now = seen.load(std::sync::atomic::Ordering::SeqCst);
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game", "flow_state": "PressConference",
                "open_panels": match now {
                    0 => json!([POST_MATCH_NEWS, "PostMatchNewsPanelTitle"]),
                    1 => json!([PORTAL]),
                    _ => json!([PORTAL, INBOX]),
                },
            }),
            "ui_find" => {
                let mut disabled_back = el("0/1", "SIButton", BACK_BUTTON, "", &[]);
                disabled_back["enabled"] = json!(false);
                let elements = if now == 0 {
                    vec![
                        disabled_back,
                        el("0/2", "SIButton", CONTINUE_BUTTON, "", &[]),
                    ]
                } else {
                    vec![]
                };
                find_in(&elements, &request)
            }
            "ui_press" => {
                let path = request["path"].as_str().unwrap();
                assert_eq!(path, "0/2", "disabled BackButton must never be pressed");
                seen.store(1, std::sync::atomic::Ordering::SeqCst);
                json!({"pressed": true})
            }
            "open_secondary_tab" => {
                assert_eq!(request["panel"], json!(INBOX));
                seen.store(2, std::sync::atomic::Ordering::SeqCst);
                json!({"dispatched": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    });
    let _env = BridgeEnv::set(server.addr());
    open_inbox_with_button("messages").unwrap();
    assert_eq!(stage.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn open_inbox_through_portal_never_presses_a_disabled_back_button() {
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game", "flow_state": "CanContinue",
                "open_panels": ["SomeFullScreenPanel"],
            }),
            "open_tab" => json!({"dispatched": true}),
            "ui_find" => {
                let mut disabled_back = el("0/1", "SIButton", BACK_BUTTON, "", &[]);
                disabled_back["enabled"] = json!(false);
                find_in(&[disabled_back], &request)
            }
            "ui_press" => panic!("must not press disabled BackButton"),
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    });
    let _env = BridgeEnv::set(server.addr());
    let err = open_inbox_through_portal("inbox").unwrap_err();
    assert_eq!(err.code, Code::NotConfirmed);
    assert!(err.message.contains("no portal button"), "{}", err.message);
}

#[test]
fn view_offer_is_detected_by_action_id_in_any_language() {
    crate::game::labels::testing::set(&[]);
    let german = [
        json!({"index": 0, "label": "Angebot ansehen", "action_id": 6, "needs_navigation": true, "dispatchable": false}),
        json!({"index": 1, "label": "Ablehnen", "action_id": -1, "dispatchable": true}),
        json!({"index": 2, "label": "Annehmen", "action_id": -1, "dispatchable": true}),
    ];
    assert_eq!(plan_answer(&german, true), Plan::Blocked(AN_OFFER));
    let msg = message(1, false, true, false);
    let found = blocker(&msg, AN_OFFER, &german, &[]);
    assert_eq!(found["tool"], json!("game_trade_offer"));
    assert!(
        found["next_step"]
            .as_str()
            .unwrap()
            .contains("game_trade_offer with index 1")
    );
}

#[test]
fn outgoing_bid_reply_routes_to_transfer_offer_not_trade_offer() {
    crate::game::labels::testing::set(&[(23895, "View Offer")]);
    // Live capture 2026-12-08 (#157): club replying to our own loan bid for Franco Cervi.
    let pt_options = [
        json!({"index": 0, "label": "Interagir com a Direcção", "action_id": 19, "response_value": -4, "needs_navigation": true, "dispatchable": false}),
        json!({"index": 1, "label": "Ver Prop.", "action_id": 6, "response_value": null, "needs_navigation": true, "dispatchable": false}),
        json!({"index": 2, "label": "Desistir", "action_id": -1, "response_value": 3, "needs_navigation": false, "dispatchable": true}),
    ];
    assert_eq!(
        plan_answer(&pt_options, true),
        Plan::Blocked(AN_OUTGOING_BID_REPLY)
    );
    assert!(is_decision(AN_OUTGOING_BID_REPLY));
    let pt_msg = Message {
        id: Some("cervi-pt".into()),
        title: "Cervi: Rosario Central disponível para negociar".into(),
        ..message(3, false, true, false)
    };
    let found_pt = blocker(&pt_msg, AN_OUTGOING_BID_REPLY, &pt_options, &[]);
    assert_eq!(found_pt["tool"], json!("game_transfer_offer"));
    let next_pt = found_pt["next_step"].as_str().unwrap();
    assert!(next_pt.contains("game_transfer_offer"));
    assert!(next_pt.contains("game_transfer_offer_withdraw"));
    assert!(!next_pt.contains("game_trade_offer"));

    // English capture from #158 comment.
    let en_options = [
        json!({"index": 0, "label": "Interact with Board", "action_id": 19, "response_value": -2, "needs_navigation": true, "dispatchable": false}),
        json!({"index": 1, "label": "View Offer", "action_id": 6, "response_value": null, "needs_navigation": true, "dispatchable": false}),
        json!({"index": 2, "label": "Withdraw", "action_id": -1, "response_value": 3, "needs_navigation": false, "dispatchable": true}),
    ];
    assert_eq!(
        plan_answer(&en_options, true),
        Plan::Blocked(AN_OUTGOING_BID_REPLY)
    );
    let en_msg = Message {
        id: Some("cervi-en".into()),
        title: "Rosario Central willing to discuss deal for Cervi".into(),
        ..message(4, false, true, false)
    };
    let found_en = blocker(&en_msg, AN_OUTGOING_BID_REPLY, &en_options, &[]);
    assert_eq!(found_en["tool"], json!("game_transfer_offer"));

    // Language-independent detection via action_id 19 + 6 (no PT/EN labels).
    crate::game::labels::testing::set(&[]);
    let de_options = [
        json!({"index": 0, "label": "Mit Vorstand sprechen", "action_id": 19, "response_value": -4, "needs_navigation": true, "dispatchable": false}),
        json!({"index": 1, "label": "Angebot ansehen", "action_id": 6, "response_value": null, "needs_navigation": true, "dispatchable": false}),
        json!({"index": 2, "label": "Zurückziehen", "action_id": -1, "response_value": 3, "needs_navigation": false, "dispatchable": true}),
    ];
    assert_eq!(
        plan_answer(&de_options, true),
        Plan::Blocked(AN_OUTGOING_BID_REPLY)
    );
    let de_msg = message(5, false, true, false);
    let found_de = blocker(&de_msg, AN_OUTGOING_BID_REPLY, &de_options, &[]);
    assert_eq!(found_de["tool"], json!("game_transfer_offer"));

    // Withdraw without Interact with Board (when budget covers the offer).
    let withdraw_only = [
        json!({"index": 0, "label": "Ver Prop.", "action_id": 6, "needs_navigation": true, "dispatchable": false}),
        json!({"index": 1, "label": "Desistir", "action_id": -1, "response_value": 3, "dispatchable": true}),
    ];
    assert_eq!(
        plan_answer(&withdraw_only, true),
        Plan::Blocked(AN_OUTGOING_BID_REPLY)
    );

    // tool_for also avoids misrouting bid replies when called directly with title + option labels.
    assert_eq!(
        tool_for(
            &[],
            &[
                "Cervi: Rosario Central disponível para negociar",
                "Interagir com a Direcção",
                "Ver Prop.",
                "Desistir",
            ]
        ),
        Some("game_transfer_offer")
    );
}

#[test]
fn set_piece_wizard_buttons_are_found_structurally_in_any_language() {
    crate::game::labels::testing::set(&[]);
    let mut step = 0i32;
    let mut chosen = false;
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let mut elements = vec![el("0/0", "SIElement", "OnThePitchSetPiecesTool", "", &[])];
        if step <= 1 {
            elements.push(el("0/1", "SIElement", "SetPieceWizard", "", &[]));
        } else {
            elements.push(el(
                "0/0/1",
                "SIText",
                "",
                "Ecken",
                &["SelectionField", "SelectBar"],
            ));
        }
        if step == 0 {
            elements.push(el(
                "0/1/0/0",
                "SIText",
                "label",
                "Los geht's",
                &[
                    SET_PIECE_START_BUTTON,
                    "StatesSetPieceWizardStart",
                    "SetPieceWizard",
                ],
            ));
            elements.push(el(
                "0/1/0",
                "SIButton",
                SET_PIECE_START_BUTTON,
                "",
                &["StatesSetPieceWizardStart", "SetPieceWizard"],
            ));
        } else if step == 1 {
            elements.push(el(
                "0/1/1",
                "SIText",
                "",
                "Schritt 1 von 1",
                &["SetPieceWizard"],
            ));
            elements.push(el("0/1/2/0", "SIRadioButton", "", "", &["SetPieceWizard"]));
            elements.push(el(
                "0/1/2/0/0",
                "SIText",
                "",
                "Raumdeckung",
                &["SetPieceWizard"],
            ));
            elements.push(el(
                "0/1/2/0/1",
                "SIText",
                "",
                "Trainer-Vorschlag",
                &["StaffPreference", "SetPieceWizard"],
            ));
            if chosen {
                elements.push(el(
                    "0/1/3/0",
                    "SIText",
                    "text",
                    "Bestätigen",
                    &[SET_PIECE_NEXT_BUTTON, "Buttons", "SetPieceWizard"],
                ));
            }
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => game_state(&["OnThePitchSetPiecesTool"]),
            "ui_find" => find_in(&elements, &request),
            "ui_press" => {
                match request["path"].as_str().unwrap() {
                    "0/1/0/0" => step = 1,
                    "0/1/2/0" => chosen = true,
                    "0/1/3/0" => step = 2,
                    other => panic!("unexpected press {other}"),
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    });
    let _env = BridgeEnv::set(server.addr());
    let out = set_pieces_setup(&json!({ "confirm": true })).unwrap();
    assert_eq!(out["confirmed"], json!(true));
    assert_eq!(out["steps"][0]["chosen"], json!("Raumdeckung"));
    assert_eq!(out["steps"][0]["staff_suggestion"], json!(true));
    assert_eq!(
        presses(&server.requests()),
        ["0/1/0/0", "0/1/2/0", "0/1/3/0"]
    );
}

#[test]
fn a_page_of_headlines_is_placed_by_its_run_of_titles_not_by_one_title() {
    let titles = ["Lista", "Resumo", "Relatório", "Conselho", "Lista", "Plano"];
    let messages: Vec<Message> = titles
        .iter()
        .enumerate()
        .map(|(index, title)| Message {
            title: title.to_string(),
            ..message(index as i64, true, false, false)
        })
        .collect();
    let page = |titles: &[&str]| -> Vec<Element> {
        titles
            .iter()
            .map(|title| Element::parse(&json!({"text": title, "shown": true})))
            .collect()
    };
    // The second "Lista" is the row after "Conselho": the run decides.
    assert_eq!(
        page_start(&page(&["Conselho", "Lista", "Plano"]), &messages, 0),
        Some(3)
    );
    assert_eq!(
        page_start(&page(&["Lista", "Resumo"]), &messages, 5),
        Some(0)
    );
    // A lone ambiguous title goes to the fit nearest the row wanted.
    assert_eq!(page_start(&page(&["Lista"]), &messages, 4), Some(4));
    assert_eq!(page_start(&page(&["Outro"]), &messages, 0), None);
}

#[test]
fn a_confirmation_dialog_reads_its_question_and_its_two_buttons() {
    let text = |name: &str, text: &str, ancestors: &[&str]| {
        Element::parse(&json!({
            "path": format!("0/14/{text}"), "name": name, "text": text, "shown": true,
            "ancestors": ancestors,
        }))
    };
    let frame = ["frame", "notifications-modal-dialog-default-default"];
    let button = |label: &str, visible: &str| {
        text(
            "text",
            label,
            &["buttons-button-default", "buttons-button-default", visible],
        )
    };
    let texts = vec![
        text(DIALOG_TITLE, "Usar equipa sugerida", &frame),
        text(
            DIALOG_QUESTION,
            "Tem a certeza que pretende utilizar a equipa sugerida por <link=\"0\">Juan Guerra</link>?",
            &frame,
        ),
        button("", DIALOG_NO),
        button("Não", DIALOG_NO),
        button("Sim", DIALOG_YES),
    ];
    let dialog = parse_dialog(&texts).expect("a dialog");
    assert_eq!(dialog.title.as_deref(), Some("Usar equipa sugerida"));
    assert_eq!(
        dialog.question.as_deref(),
        Some("Tem a certeza que pretende utilizar a equipa sugerida por Juan Guerra?")
    );
    assert_eq!(dialog.yes.and_then(|yes| yes.text).as_deref(), Some("Sim"));
    assert_eq!(dialog.no.and_then(|no| no.text).as_deref(), Some("Não"));
    // Before its buttons bind, there is nothing to answer.
    assert_eq!(parse_dialog(&texts[..2]), None);
}

#[test]
fn a_blocker_follows_its_message_when_a_new_one_shifts_the_inbox() {
    let injury = Message {
        id: Some("injury".into()),
        ..message(0, true, true, false)
    };
    let found = blocker(&injury, "no silent answer", &[], &[]);
    let cancelled = Message {
        id: Some("cancelled".into()),
        ..message(0, false, false, false)
    };
    let shifted = Message {
        index: 1,
        ..injury.clone()
    };
    let found = reindexed(found, &[cancelled, shifted], &[]);
    assert_eq!(found["index"], json!(1));
    assert_eq!(found["id"], json!("injury"));
    assert!(found["next_step"].as_str().unwrap().contains("index 1"));
}

#[test]
fn every_decision_follows_its_message_and_the_next_step_names_the_others() {
    let injury = Message {
        id: Some("injury".into()),
        ..message(0, true, true, false)
    };
    let talk = Message {
        id: Some("talk".into()),
        ..message(1, true, true, false)
    };
    let options = [json!({"index": 0, "label": "Rejeitar", "dispatchable": true})];
    let blockers = vec![
        blocker(&injury, A_DECISION, &options, &[]),
        blocker(&talk, A_DECISION, &options, &[]),
    ];
    let found = decision_blocker(&blockers, 0);
    let arrived = Message {
        id: Some("new".into()),
        ..message(0, false, false, false)
    };
    let now = [
        arrived,
        Message {
            index: 1,
            ..injury.clone()
        },
        Message {
            index: 2,
            ..talk.clone()
        },
    ];
    let found = reindexed(found, &now, &[]);
    assert_eq!(found["index"], json!(1));
    assert_eq!(found["decisions"][0]["index"], json!(1));
    assert_eq!(found["decisions"][1]["index"], json!(2));
    assert_eq!(found["decisions"][0]["id"], json!("injury"));
    let next_step = found["next_step"].as_str().unwrap();
    assert!(next_step.contains("message 1 "), "{next_step}");
    assert!(next_step.contains("messages 2,"), "{next_step}");
}

#[test]
fn a_dialog_is_answered_by_its_button_frames_in_any_language() {
    crate::game::labels::testing::set(&[]);
    let text = |name: &str, text: &str, ancestors: &[&str]| {
        Element::parse(&json!({
            "path": format!("0/14/{text}"), "name": name, "text": text, "shown": true,
            "ancestors": ancestors,
        }))
    };
    let button =
        |label: &str, visible: &str| text("text", label, &["buttons-button-default", visible]);
    let framed = vec![
        text(DIALOG_TITLE, "Ersetzen?", &["frame"]),
        button("Nein", DIALOG_NO),
        button("Ja", DIALOG_YES),
    ];
    let answer =
        |texts: &[Element], confirm| dialog_button(texts, confirm).and_then(|button| button.text);
    assert_eq!(answer(&framed, true).as_deref(), Some("Ja"));
    assert_eq!(answer(&framed, false).as_deref(), Some("Nein"));

    // Without the frames, only a known label is pressed.
    let unframed = vec![
        text("text", "Cancelar", &["buttons-button-default"]),
        text("text", "Confirmar", &["buttons-button-default"]),
    ];
    assert_eq!(answer(&unframed, true).as_deref(), Some("Confirmar"));
    assert_eq!(answer(&unframed, false).as_deref(), Some("Cancelar"));
    let unknown = vec![text("text", "Ja", &["buttons-button-default"])];
    assert_eq!(answer(&unknown, true), None);

    // A one-button dialog with only primary has nothing to decline with;
    // one with only secondary has nothing to confirm with, and still parses.
    let single = vec![button("OK", DIALOG_YES)];
    assert_eq!(answer(&single, true).as_deref(), Some("OK"));
    assert_eq!(answer(&single, false), None);

    let only_no = vec![button("Abbrechen", DIALOG_NO)];
    let parsed = parse_dialog(&only_no).expect("secondary-only dialog still parses");
    assert!(parsed.yes.is_none());
    assert_eq!(
        parsed.no.and_then(|no| no.text).as_deref(),
        Some("Abbrechen")
    );
    assert_eq!(answer(&only_no, false).as_deref(), Some("Abbrechen"));
    assert_eq!(answer(&only_no, true), None);
}

#[test]
fn answer_dialog_waits_for_the_requested_button_when_binding_is_staggered() {
    for confirm in [true, false] {
        let polls = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
        let closed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let p = polls.clone();
        let c = closed.clone();
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => {
                    if c.load(std::sync::atomic::Ordering::SeqCst) {
                        game_state(&[])
                    } else {
                        game_state(&[CONFIRM_DIALOG])
                    }
                }
                "ui_find" => {
                    let mut elements = vec![el("0/14", "Panel", CONFIRM_DIALOG, "", &[])];
                    if request.get("under").is_some() {
                        let n = p.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        // On the first poll only the opposite button has bound; on the second both.
                        if confirm {
                            elements.push(el("0/14/no", "SIText", "text", "Não", &[DIALOG_NO]));
                            if n >= 1 {
                                elements.push(el(
                                    "0/14/yes",
                                    "SIText",
                                    "text",
                                    "Sim",
                                    &[DIALOG_YES],
                                ));
                            }
                        } else {
                            elements.push(el("0/14/yes", "SIText", "text", "Sim", &[DIALOG_YES]));
                            if n >= 1 {
                                elements.push(el("0/14/no", "SIText", "text", "Não", &[DIALOG_NO]));
                            }
                        }
                    }
                    find_in(&elements, &request)
                }
                "ui_press" => {
                    let want = if confirm { "0/14/yes" } else { "0/14/no" };
                    assert_eq!(request["path"], json!(want));
                    c.store(true, std::sync::atomic::Ordering::SeqCst);
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, result)
        });
        let _env = BridgeEnv::set(server.addr());
        let out = answer_dialog(confirm).unwrap();
        assert_eq!(out["confirmed"], json!(confirm));
        assert!(polls.load(std::sync::atomic::Ordering::SeqCst) >= 2);
    }

    // A dialog that only ever exposes the secondary button reports the confirm-missing message.
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => game_state(&[CONFIRM_DIALOG]),
            "ui_find" => {
                let elements = vec![
                    el("0/14", "Panel", CONFIRM_DIALOG, "", &[]),
                    el("0/14/no", "SIText", "text", "Fechar", &[DIALOG_NO]),
                ];
                find_in(&elements, &request)
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    });
    let _env = BridgeEnv::set(server.addr());
    let err = answer_dialog(true).unwrap_err();
    assert_eq!(err.code, Code::NotConfirmed);
    assert!(
        err.message.contains("no button to confirm with"),
        "{}",
        err.message
    );
}

#[test]
fn open_inbox_leaves_post_match_news_and_dispatches_event_when_panel_was_behind_overview() {
    // Stage 0: PostMatchNewsPanel open.
    // Stage 1: PortalScreen + PortalMessagesTool listed open, but headlines hidden behind overview.
    // Stage 2: SelectSubtabEvent dispatched, headlines visible.
    let stage = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
    let seen = stage.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let now = seen.load(std::sync::atomic::Ordering::SeqCst);
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game",
                "flow_state": "PressConference",
                "open_panels": match now {
                    0 => json!([POST_MATCH_NEWS]),
                    _ => json!([PORTAL, INBOX]),
                },
            }),
            "ui_find" => {
                let mut elements = Vec::new();
                if now == 0 {
                    elements.push(el("0/2", "SIButton", CONTINUE_BUTTON, "", &[]));
                } else {
                    elements.push(el("0/5", "Panel", INBOX, "", &[]));
                    if now >= 2 {
                        elements.push(el("0/5/0/1", "SIText", HEADLINE, "Headline", &[]));
                    }
                }
                find_in(&elements, &request)
            }
            "ui_press" => {
                assert_eq!(request["path"], json!("0/2"));
                seen.store(1, std::sync::atomic::Ordering::SeqCst);
                json!({"pressed": true})
            }
            "open_secondary_tab" => {
                assert_eq!(request["panel"], json!(INBOX));
                seen.store(2, std::sync::atomic::Ordering::SeqCst);
                json!({"dispatched": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    });
    let _env = BridgeEnv::set(server.addr());
    open_inbox().unwrap();
    assert_eq!(stage.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn advance_leaves_results_state_by_pressing_continue_button() {
    let cleared = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = std::sync::Arc::clone(&cleared);
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game",
                "flow_state": if seen.load(std::sync::atomic::Ordering::SeqCst) {
                    "CanContinue"
                } else {
                    "Results"
                },
                "is_processing": false,
                "open_panels": [PORTAL],
            }),
            "ui_find" => {
                let elements = vec![el("0/2", "SIButton", CONTINUE_BUTTON, "", &[])];
                find_in(&elements, &request)
            }
            "ui_press" => {
                assert_eq!(request["path"], json!("0/2"));
                seen.store(true, std::sync::atomic::Ordering::SeqCst);
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    });
    let _env = BridgeEnv::set(server.addr());
    let out = advance(&json!({"days_or_times": 1})).unwrap();
    assert!(cleared.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(out["stopped"], json!("max_continues"));
    assert_eq!(out["continues"], json!(1));
    assert_eq!(out["flow_state"], json!("CanContinue"));
    assert_eq!(out["log"][0]["action"], json!("continue_results"));
}

#[test]
fn advance_moves_on_when_opening_inbox_clears_messages_state() {
    let inbox_opened = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen_open = std::sync::Arc::clone(&inbox_opened);
    let continued = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen_cont = std::sync::Arc::clone(&continued);
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let opened = seen_open.load(std::sync::atomic::Ordering::SeqCst);
                let cont = seen_cont.load(std::sync::atomic::Ordering::SeqCst);
                json!({
                    "phase": "in_game",
                    "flow_state": if cont {
                        "Fixtures"
                    } else if opened {
                        "CanContinue"
                    } else {
                        "Messages"
                    },
                    "is_processing": false,
                    "open_panels": if opened { vec![PORTAL, INBOX] } else { vec![PORTAL] },
                })
            }
            "inbox_list" => json!({
                "messages": [{
                    "index": 0,
                    "id": "m1",
                    "title": "Match report",
                    "read": true,
                    "can_respond": true,
                    "responded": false,
                    "important": false,
                    "priority": false
                }]
            }),
            "inbox_options" => json!({"options": []}),
            "ui_press" => {
                assert_eq!(request["path"], json!("0/2"));
                seen_open.store(true, std::sync::atomic::Ordering::SeqCst);
                json!({"pressed": true})
            }
            "open_secondary_tab" => {
                seen_open.store(true, std::sync::atomic::Ordering::SeqCst);
                json!({"dispatched": true})
            }
            "ui_find" => {
                let mut elements = vec![
                    el("0/2", "SIButton", CONTINUE_BUTTON, "", &[]),
                    el("0/5", "Panel", INBOX, "", &[]),
                ];
                let mut mark_read = el("0/5/read", "SIButton", MARK_ALL_READ, "", &[]);
                mark_read["enabled"] = json!(false);
                elements.push(mark_read);
                find_in(&elements, &request)
            }
            "continue_game" => {
                seen_cont.store(true, std::sync::atomic::Ordering::SeqCst);
                json!({"dispatched": true, "flow_state": "Fixtures", "stopped_reason": "flow_state"})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    });
    let _env = BridgeEnv::set(server.addr());
    let out = advance(&json!({"days_or_times": 2})).unwrap();
    assert_eq!(out["stopped"], json!("match_day"));
    assert_eq!(out["continues"], json!(1));
    assert!(
        out["log"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["action"] == json!("all_read_already"))
    );
}

#[test]
fn club_vision_negotiation_routes_to_vision_negotiate_tool() {
    let panels = vec!["ClubVisionNegotiationCard".to_string()];
    assert_eq!(
        tool_for(
            &panels,
            &["Reunião de visão e expectativas do clube", "Negociar"]
        ),
        Some("game_club_vision_negotiate")
    );
    assert_eq!(
        tool_for(&[], &["Reunião de visão e expectativas do clube"]),
        Some("game_club_vision_negotiate")
    );
}

#[test]
fn action_titles_includes_generic_dropdown_in_action_bar() {
    let elements = vec![
        Element::parse(&json!({
            "path": "0/inbox/bar/btn",
            "name": "Title",
            "type": "SIText",
            "text": "Manter dimensão actual do campo",
            "shown": true,
            "enabled": true,
            "ancestors": ["ActionBar", "PortalMessagesToolActionBar"]
        })),
        Element::parse(&json!({
            "path": "0/inbox/bar/dd/label",
            "name": null,
            "type": "SIText",
            "text": "Escolher dimensões do campo",
            "shown": true,
            "enabled": true,
            "ancestors": ["SelectionField", "GenericDropdown", "ActionBar", "PortalMessagesToolActionBar"]
        })),
    ];
    let titles = action_titles(&elements);
    assert_eq!(
        action_labels(&titles),
        vec![
            "Manter dimensão actual do campo".to_string(),
            "Escolher dimensões do campo".to_string(),
        ]
    );
}

#[test]
fn meeting_options_collapse_promise_badge_inside_same_button() {
    let badge = Element::parse(&json!({
        "path": "0/m/0/2/0/0",
        "name": "text",
        "type": "SIText",
        "text": "Promessa",
        "shown": true,
        "ancestors": ["badge", "StandardButton", "NewsResponseOptionalButtons"]
    }));
    let label = Element::parse(&json!({
        "path": "0/m/0/2/1/0",
        "name": "text",
        "type": "SIText",
        "text": "Prometo melhorar o plantel na baliza.",
        "shown": true,
        "ancestors": ["label", "StandardButton", "NewsResponseOptionalButtons"]
    }));
    let other = Element::parse(&json!({
        "path": "0/m/0/3/1/0",
        "name": "text",
        "type": "SIText",
        "text": "Não quero fazer promessas.",
        "shown": true,
        "ancestors": ["label", "StandardButton", "NewsResponseOptionalButtons"]
    }));
    let deduped = dedup_meeting_options(vec![
        (
            option_button_key(&badge),
            badge.path.clone(),
            badge.text.clone().unwrap(),
        ),
        (
            option_button_key(&label),
            label.path.clone(),
            label.text.clone().unwrap(),
        ),
        (
            option_button_key(&other),
            other.path.clone(),
            other.text.clone().unwrap(),
        ),
    ]);
    assert_eq!(
        deduped,
        vec![
            (
                "0/m/0/2/1/0".to_string(),
                "Prometo melhorar o plantel na baliza.".to_string()
            ),
            (
                "0/m/0/3/1/0".to_string(),
                "Não quero fazer promessas.".to_string()
            ),
        ]
    );
}

#[test]
fn advance_stops_busy_when_the_game_is_late_with_its_inbox() {
    let server = ScriptedServer::start(|line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let elements = vec![el("0/1", "SIButton", "continue-button", "", &[])];
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game", "flow_state": "Messages", "is_processing": false,
                "open_panels": ["PortalMessagesTool"],
            }),
            "inbox_list" => {
                return format!(
                    r#"{{"id":{},"ok":false,"error":"TimeoutException: the complete inbox was not delivered by the game"}}"#,
                    request["id"]
                );
            }
            "ui_find" => find_in(&elements, &request),
            op => panic!("unexpected op {op}"),
        };
        reply(line, result)
    });
    let _env = BridgeEnv::set(server.addr());
    let reply = advance(&json!({"days_or_times": 2})).unwrap();
    assert_eq!(reply["stopped"], json!("busy"));
    assert_eq!(reply["continues"], json!(0));
    let error = reply["inbox_error"].as_str().unwrap();
    assert!(
        error.contains("not delivered") && error.ends_with("(4 reads)"),
        "{error}"
    );
    let requests = server.requests();
    let ops = ops(&requests);
    assert_eq!(ops.iter().filter(|op| **op == "inbox_list").count(), 4);
    assert!(!ops.contains(&"inbox_respond"));
}

mod bug_history;

#[test]
fn national_deadline_respond_routes_to_registration_not_meeting() {
    let panels = [
        "GameVersion",
        "GameWorldBackground",
        "InternationalSquadRegistrationTool",
        "OverviewTitleBar",
        "PortalScreen",
        "Watermark",
    ]
    .map(str::to_owned);
    for title in ["Portugal squad to be decided", "Convocatória de Portugal"] {
        let owner = tool_for(&panels, &[title, "Respond"]);
        assert_eq!(owner, Some("game_squad_register"));
        assert_eq!(
            blocker_next_step(owner, &panels, Some(0)),
            "Call game_squad_register."
        );
    }
    assert_eq!(
        tool_for(&[], &["Portugal squad to be decided", "Respond"]),
        Some("game_squad_register")
    );
}

#[test]
fn unemployed_portal_hands_job_interviews_back_in_pt_and_en_without_reading_or_answering_them() {
    for title in ["Arsenal propõe entrevista", "Arsenal job interview"] {
        let mut read_once = false;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    json!({"phase":"in_game","flow_state":"Messages","open_panels":["OverviewTitleBar",PORTAL]})
                }
                "inbox_list" => {
                    assert!(
                        !read_once,
                        "a read-only handoff needs no second inbox listing"
                    );
                    read_once = true;
                    assert_ne!(req["detail"], true);
                    json!({"messages":[{"index":3,"id":"job:7","title":title,"can_respond":true,"responded":false,"read":false}]})
                }
                op => {
                    panic!("a pending interview must not be opened, answered, or marked read: {op}")
                }
            };
            reply(line, result)
        });
        let _env = BridgeEnv::set(server.addr());
        let result = advance(&json!({"apply":true,"days_or_times":3})).unwrap();
        assert_eq!(result["stopped"], "blocked");
        assert_eq!(result["blocker"]["tool"], "game_job_interview");
        assert_eq!(result["blocker"]["id"], "job:7");
        assert_eq!(result["continues"], 0);
    }
}

#[test]
fn portal_message_event_must_release_the_gate_or_return_a_blocker_not_another_continue() {
    for released in [false, true] {
        let mut continued = false;
        let mut tried = false;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let result = match req["op"].as_str().unwrap() {
                "game_state" => {
                    json!({"phase":"in_game","flow_state":if !continued || tried && released {"CanContinue"}else{"Messages"},"open_panels":if tried && released {json!([PORTAL,INBOX])}else{json!(["OverviewTitleBar",PORTAL])}})
                }
                "continue_game" => {
                    assert!(!continued);
                    continued = true;
                    json!({"flow_state":"Messages"})
                }
                "inbox_list" => {
                    json!({"partial":false,"messages":[{"read":true,"title":"Report","can_respond":false}]})
                }
                "open_secondary_tab" => {
                    assert_eq!(req["panel"], INBOX);
                    assert!(!tried);
                    tried = true;
                    json!({"dispatched":true})
                }
                op => panic!("extra Continue, UI write or repeated dispatch: {op}"),
            };
            reply(line, result)
        });
        let _env = BridgeEnv::set(server.addr());
        let result = advance(&json!({"apply":true,"days_or_times":1})).unwrap();
        assert_eq!(
            result["stopped"],
            if released { "max_continues" } else { "blocked" }
        );
        assert_eq!(result["continues"], 1);
    }
}

#[test]
fn meeting_badge_detection_covers_structural_markers_and_en_pt_promise_variants() {
    let plain_el = Element::parse(&json!({
        "path": "0/4/0/1/0",
        "name": "text",
        "ancestors": ["StandardButton", "NewsResponseOptionalButtons"]
    }));
    for badge in [
        "Promessa",
        "Promise",
        "<b>Promessa:</b>",
        "<i>Promise</i>",
        "PROMISE",
        "  Promessa!  ",
    ] {
        assert!(is_meeting_badge(&plain_el, badge), "{badge}");
    }
    for answer in [
        "OK",
        "Sim",
        "How about this? Does that work?",
        "I'll hold my hands up and admit I promise to improve.",
        "Uma promessa que posso cumprir",
        "Promises",
    ] {
        assert!(!is_meeting_badge(&plain_el, answer), "{answer}");
    }

    let named_badge = Element::parse(&json!({
        "name": "badge-text",
        "ancestors": ["StandardButton"]
    }));
    let class_badge = Element::parse(&json!({
        "name": "text",
        "ancestors": ["StandardButton"],
        "classes": ["promise-badge-pill"]
    }));
    let ancestor_badge = Element::parse(&json!({
        "name": "text",
        "ancestors": ["SIElementPromiseBadge", "StandardButton"]
    }));
    let staff_badge = Element::parse(&json!({
        "name": "text",
        "ancestors": ["StaffPreference", "StandardButton"]
    }));
    for structural in [named_badge, class_badge, ancestor_badge, staff_badge] {
        assert!(is_meeting_badge(&structural, "Any localized text"));
    }
}

#[test]
fn resolve_option_button_key_collapses_asymmetric_unnamed_wrappers() {
    let std_btn = Element::parse(&json!({
        "path": "0/4/0/1",
        "name": "StandardButton",
        "shown": true
    }));
    // Badge sits 3 levels below StandardButton via unnamed wrappers; real label sits 2 levels below.
    let pill = Element::parse(&json!({
        "path": "0/4/0/1/0/0/0",
        "name": "text",
        "text": "New",
        "shown": true,
        "ancestors": ["StandardButton", "NewsResponseOptionalButtons"]
    }));
    let answer = Element::parse(&json!({
        "path": "0/4/0/1/1/0",
        "name": "text",
        "text": "I'll hold my hands up and admit we can turn this around.",
        "shown": true,
        "ancestors": ["StandardButton", "NewsResponseOptionalButtons"]
    }));
    // Named-ancestor depth estimation diverges when unnamed wrappers differ in depth.
    assert_ne!(option_button_key(&pill), option_button_key(&answer));
    // Live button element resolution collapses both texts onto the same StandardButton key.
    let k1 = resolve_option_button_key(&pill, &[], std::slice::from_ref(&std_btn));
    let k2 = resolve_option_button_key(&answer, &[], std::slice::from_ref(&std_btn));
    assert_eq!(k1.as_deref(), Some("0/4/0/1"));
    assert_eq!(k2.as_deref(), Some("0/4/0/1"));
    let deduped = dedup_meeting_options(vec![
        (k1, pill.path.clone(), pill.text.clone().unwrap()),
        (k2, answer.path.clone(), answer.text.clone().unwrap()),
    ]);
    assert_eq!(
        deduped,
        vec![(
            "0/4/0/1/1/0".to_string(),
            "I'll hold my hands up and admit we can turn this around.".to_string()
        )]
    );

    // SpeakToMeetingAnswerActionButton collapses nested StandardButtons inside one option.
    let answer_btn = Element::parse(&json!({
        "path": "0/4/0",
        "name": "SpeakToMeetingAnswerActionButton",
        "shown": true
    }));
    let badge_btn = Element::parse(&json!({
        "path": "0/4/0/0",
        "name": "StandardButton",
        "shown": true
    }));
    let text_btn = Element::parse(&json!({
        "path": "0/4/0/1",
        "name": "StandardButton",
        "shown": true
    }));
    let nested_pill = Element::parse(&json!({
        "path": "0/4/0/0/0",
        "name": "text",
        "text": "Tag",
        "shown": true,
        "ancestors": ["StandardButton", "SpeakToMeetingAnswerActionButton"]
    }));
    let nested_answer = Element::parse(&json!({
        "path": "0/4/0/1/0",
        "name": "text",
        "text": "How about this? Does that work?",
        "shown": true,
        "ancestors": ["StandardButton", "SpeakToMeetingAnswerActionButton"]
    }));
    let stds = [badge_btn, text_btn];
    assert_eq!(
        resolve_option_button_key(&nested_pill, std::slice::from_ref(&answer_btn), &stds)
            .as_deref(),
        Some("0/4/0")
    );
    assert_eq!(
        resolve_option_button_key(&nested_answer, std::slice::from_ref(&answer_btn), &stds)
            .as_deref(),
        Some("0/4/0")
    );
}

#[test]
fn meeting_cards_in_en_and_pt_strip_promise_badges_and_press_real_answers() {
    for (panel, container, badge, answer, second) in [
        (
            BOARD_MEETING,
            MEETING_SUB_ACTIONS,
            "Promise",
            "I'll hold my hands up and admit I need a month.",
            "I don't want to make promises.",
        ),
        (
            PLAYER_MEETING,
            MEETING_SUB_ACTIONS,
            "Promessa",
            "E isto? Não funciona?",
            "Não posso prometer isso.",
        ),
        (
            PLAYER_MEETING,
            MEETING_SUB_ACTIONS,
            "Promise",
            "How about this? Does that work?",
            "Let's leave it there.",
        ),
        (MEETING, MEETING_OPTIONS, "<b>Promessa:</b>", "Sim", "Não"),
        (
            QUICK_CHAT,
            MEETING_OPTIONS,
            "Promessa",
            "Prometo dar mais minutos.",
            "Vamos ver como corre.",
        ),
        (
            QUICK_CHAT,
            MEETING_OPTIONS,
            "Promise",
            "I'll give you more minutes.",
            "Let's see how things go.",
        ),
    ] {
        let mut open = true;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let elements = vec![
                el("0", "SIElement", panel, "", &[]),
                el("0/4", "SIElement", container, "", &[panel]),
                el("0/4/0", "SIButton", OPTION_BUTTON, "", &[container, panel]),
                // Asymmetric unnamed wrappers inside the same StandardButton.
                el(
                    "0/4/0/0/0/0",
                    "SIText",
                    "text",
                    badge,
                    &[OPTION_BUTTON, container, panel],
                ),
                el(
                    "0/4/0/1/0",
                    "SIText",
                    "text",
                    answer,
                    &[OPTION_BUTTON, container, panel],
                ),
                // Sibling button with a second real answer.
                el("0/4/1", "SIButton", OPTION_BUTTON, "", &[container, panel]),
                el(
                    "0/4/1/0",
                    "SIText",
                    "text",
                    second,
                    &[OPTION_BUTTON, container, panel],
                ),
                // Unrelated SubActions on a background screen outside the meeting card.
                el(
                    "1/2",
                    "SIElement",
                    MEETING_SUB_ACTIONS,
                    "",
                    &["PortalScreen"],
                ),
                el(
                    "1/2/0/0",
                    "SIText",
                    "text",
                    "Background action",
                    &[OPTION_BUTTON, MEETING_SUB_ACTIONS, "PortalScreen"],
                ),
            ];
            let out = match req["op"].as_str().unwrap() {
                "game_state" => {
                    if open {
                        game_state(&["PortalScreen", panel])
                    } else {
                        game_state(&["PortalScreen"])
                    }
                }
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    assert_eq!(
                        req["path"],
                        json!("0/4/0/1/0"),
                        "must press real answer, never badge"
                    );
                    open = false;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let listed = meeting(&json!({"list_only": true})).unwrap();
        assert_eq!(
            listed["groups"][0]["options"],
            json!([
                {"index": 0, "label": answer},
                {"index": 1, "label": second},
            ]),
            "{panel} / {badge}"
        );
        let held = meeting(&json!({"choices": [0]})).unwrap();
        assert_eq!(held["closed"], json!(true));
        assert_eq!(held["concluded"], json!(true));
        assert_eq!(held["transcript"][0]["chosen"]["label"], json!(answer));
        assert_eq!(presses(&server.requests()), ["0/4/0/1/0"]);
    }
}

#[test]
fn meeting_clean_completion_reports_concluded_true_across_en_pt_and_panels() {
    // 1. BoardMeetingDynamicCard (EN), 1 round, multiple pending inbox messages: after round 0
    //    the card clears its options to Card::Exit and the board meeting's row flips to
    //    responded: true, can_respond: false while another offer stays open.
    {
        let (mut round, mut open) = (0usize, true);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut elements = vec![
                el("0", "SIElement", BOARD_MEETING, "", &[]),
                el(
                    "0/9",
                    "SIText",
                    MEETING_EXIT,
                    "Leave Meeting",
                    &[BOARD_MEETING],
                ),
            ];
            if round == 0 {
                elements.push(el(
                    "0/4",
                    "SIElement",
                    MEETING_SUB_ACTIONS,
                    "",
                    &[BOARD_MEETING],
                ));
                elements.push(el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "I need one more month.",
                    &[OPTION_BUTTON, MEETING_SUB_ACTIONS, BOARD_MEETING],
                ));
            }
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open {
                    &[INBOX, BOARD_MEETING]
                } else {
                    &[INBOX]
                }),
                "inbox_list" => {
                    let resolved = !open;
                    json!({
                        "partial": false,
                        "messages": [
                            {"index": 0, "id": "offer:1", "can_respond": true, "responded": false},
                            {"index": 2, "id": "board:42", "can_respond": !resolved, "responded": resolved},
                        ]
                    })
                }
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    if req["path"] == json!("0/9") {
                        open = false;
                    } else {
                        round += 1;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": [0]})).unwrap();
        assert_eq!(res["closed"], json!(true));
        assert_eq!(res["concluded"], json!(true));
        assert_eq!(res["ended_with"], json!("completed"));
    }

    // 2. TeamSpeakToDynamicCard in EN and PT where the final round shows ONLY "Leave Meeting" /
    //    "Sair da reunião" as an option button: both auto-run and explicit choices conclude cleanly.
    for (leave_label, args) in [
        ("Leave Meeting", json!({})),
        ("Sair da reunião", json!({})),
        ("Leave Meeting", json!({"choices": [0, 0]})),
        ("Sair da reunião", json!({"choices": [0, 0]})),
    ] {
        let (mut round, mut open) = (0usize, true);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut elements = vec![
                el("0", "SIElement", MEETING, "", &[]),
                el("0/4", "SIElement", MEETING_OPTIONS, "", &[MEETING]),
            ];
            match round {
                0 => elements.push(el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "Great season everyone.",
                    &[OPTION_BUTTON, MEETING_OPTIONS, MEETING],
                )),
                1 => elements.push(el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "Let's push on next year.",
                    &[OPTION_BUTTON, MEETING_OPTIONS, MEETING],
                )),
                _ => elements.push(el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    leave_label,
                    &[OPTION_BUTTON, MEETING_OPTIONS, MEETING],
                )),
            }
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open { &[MEETING] } else { &[] }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    if round >= 2 {
                        open = false;
                    } else {
                        round += 1;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&args).unwrap();
        assert_eq!(res["closed"], json!(true), "{leave_label} / {args}");
        assert_eq!(res["concluded"], json!(true), "{leave_label} / {args}");
    }

    // 3. PlayerAndAgentMeetingDynamicCard with a shown background Continue button behind it,
    //    closed by its own localized end label ("End Meeting" / "Terminar reunião" / "End Chat").
    for (end_label, bg_label) in [
        ("End Meeting", "Continue"),
        ("Terminar reunião", "Continuar"),
        ("End Chat", "Continue"),
    ] {
        let (mut round, mut open) = (0usize, true);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut elements = vec![
                el("0", "SIElement", PLAYER_MEETING, "", &[]),
                el(
                    "1/0/3",
                    "SIText",
                    MEETING_EXIT,
                    bg_label,
                    &["TitleBar", "PortalScreen"],
                ),
            ];
            if round == 0 {
                elements.push(el(
                    "0/4",
                    "SIElement",
                    MEETING_SUB_ACTIONS,
                    "",
                    &[PLAYER_MEETING],
                ));
                elements.push(el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "You will get more minutes.",
                    &[OPTION_BUTTON, MEETING_SUB_ACTIONS, PLAYER_MEETING],
                ));
            } else {
                elements.push(el(
                    "0/8",
                    "SIText",
                    MEETING_EXIT,
                    end_label,
                    &[PLAYER_MEETING],
                ));
            }
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open {
                    &["PortalScreen", PLAYER_MEETING]
                } else {
                    &["PortalScreen"]
                }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    assert_ne!(
                        req["path"],
                        json!("1/0/3"),
                        "must not press background Continue"
                    );
                    if req["path"] == json!("0/8") {
                        open = false;
                    } else {
                        round += 1;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": [0]})).unwrap();
        assert_eq!(res["closed"], json!(true), "{end_label}");
        assert_eq!(res["concluded"], json!(true), "{end_label}");
        assert_eq!(res["ended_with"], json!(end_label));
        assert_eq!(presses(&server.requests()), ["0/4/0/0", "0/8"]);
    }

    // 4. Single inbox origin flipping can_respond: false (even with responded: false) confirms completion.
    {
        let (mut round, mut open) = (0usize, true);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut elements = vec![el("0/9", "SIText", MEETING_EXIT, "Leave Meeting", &[])];
            if round == 0 {
                elements.push(el("0/4", "SIElement", MEETING_OPTIONS, "", &[]));
                elements.push(el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "Agreed.",
                    &[OPTION_BUTTON, MEETING_OPTIONS],
                ));
            }
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open { &[INBOX, MEETING] } else { &[INBOX] }),
                "inbox_list" => json!({
                    "partial": false,
                    "messages": [{"index": 0, "id": "m:9", "can_respond": open, "responded": false}]
                }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    if req["path"] == json!("0/9") {
                        open = false;
                    } else {
                        round += 1;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": [0]})).unwrap();
        assert_eq!(res["concluded"], json!(true));
        assert_eq!(res["ended_with"], json!("completed"));
    }
}

#[test]
fn early_leave_or_unresolved_exit_never_reports_concluded_true() {
    // 1. Choosing "Leave Meeting" / "Sair da reunião" while dialogue options remain -> concluded: false.
    for leave_label in ["Leave Meeting", "Sair da reunião"] {
        let mut open = true;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let elements = vec![
                el("0/4", "SIElement", MEETING_SUB_ACTIONS, "", &[]),
                el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "Let's discuss your playing time.",
                    &[OPTION_BUTTON, MEETING_SUB_ACTIONS],
                ),
                el(
                    "0/4/1/0",
                    "SIText",
                    "text",
                    leave_label,
                    &[OPTION_BUTTON, MEETING_SUB_ACTIONS],
                ),
            ];
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open { &[PLAYER_MEETING] } else { &[] }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    open = false;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": [leave_label]})).unwrap();
        assert_eq!(res["closed"], json!(true), "{leave_label}");
        assert_eq!(res["concluded"], json!(false), "{leave_label}");
    }

    // 2. Round-0 sole "Leave Meeting" option (zero answers given) -> concluded: false.
    {
        let mut open = true;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let elements = vec![
                el("0/4", "SIElement", MEETING_OPTIONS, "", &[]),
                el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "Leave Meeting",
                    &[OPTION_BUTTON, MEETING_OPTIONS],
                ),
            ];
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open { &[MEETING] } else { &[] }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    open = false;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({})).unwrap();
        assert_eq!(res["closed"], json!(true));
        assert_eq!(res["concluded"], json!(false));
    }

    // 3. choices: [] immediately exits while options remain -> concluded: false.
    {
        let server = meeting_server(true);
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": []})).unwrap();
        assert_eq!(res["closed"], json!(true));
        assert_eq!(res["concluded"], json!(false));
        assert_eq!(res["ended_with"], json!("exit"));
        assert_eq!(res["rounds"], json!(0));
    }

    // 4. Multiple pending inbox messages, early exit while round 2 options remain and neither
    //    inbox item resolves -> concluded: false.
    {
        let (mut round, mut open) = (0usize, true);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let elements = vec![
                el("0/4", "SIElement", MEETING_OPTIONS, "", &[]),
                el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    if round == 0 {
                        "Round 1 answer"
                    } else {
                        "Round 2 answer"
                    },
                    &[OPTION_BUTTON, MEETING_OPTIONS],
                ),
                el("0/9", "SIText", MEETING_EXIT, "Leave Meeting", &[]),
            ];
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open {
                    &[INBOX, BOARD_MEETING]
                } else {
                    &[INBOX]
                }),
                "inbox_list" => json!({
                    "partial": false,
                    "messages": [
                        {"index": 0, "id": "offer:1", "can_respond": true, "responded": false},
                        {"index": 1, "id": "board:42", "can_respond": true, "responded": false},
                    ]
                }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    if req["path"] == json!("0/9") {
                        open = false;
                    } else {
                        round += 1;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": [0]})).unwrap();
        assert_eq!(res["closed"], json!(true));
        assert_eq!(res["concluded"], json!(false));
        assert_eq!(res["ended_with"], json!("exit"));
    }

    // 5. Partial inbox read-back on a single origin must not claim completion.
    {
        let (mut round, mut open, mut reads) = (0usize, true, 0usize);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut elements = vec![el("0/9", "SIText", MEETING_EXIT, "Leave Meeting", &[])];
            if round == 0 {
                elements.push(el("0/4", "SIElement", MEETING_OPTIONS, "", &[]));
                elements.push(el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "Answer",
                    &[OPTION_BUTTON, MEETING_OPTIONS],
                ));
            }
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open { &[INBOX, MEETING] } else { &[INBOX] }),
                "inbox_list" => {
                    reads += 1;
                    if reads == 1 {
                        json!({"partial": false, "messages": [{"index": 0, "id": "m:1", "can_respond": true, "responded": false}]})
                    } else {
                        json!({"partial": true, "messages": []})
                    }
                }
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    if req["path"] == json!("0/9") {
                        open = false;
                    } else {
                        round += 1;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": [0]})).unwrap();
        assert_eq!(res["closed"], json!(true));
        assert_eq!(res["concluded"], json!(false));
        assert_eq!(res["ended_with"], json!("exit"));
    }

    // 6. Card opens directly on generic exit with 0 rounds played -> concluded: false.
    {
        let mut open = true;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let elements = vec![el("0/9", "SIText", MEETING_EXIT, "Sair da reunião", &[])];
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open { &[MEETING] } else { &[] }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    open = false;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({})).unwrap();
        assert_eq!(res["closed"], json!(true));
        assert_eq!(res["concluded"], json!(false));
        assert_eq!(res["ended_with"], json!("exit"));
        assert_eq!(res["rounds"], json!(0));
    }
}

#[test]
fn multiple_inbox_origin_vetoes_unconfirmed_exit_and_never_upgrades_early_exit() {
    // 1. Card::Exit with 2 pending inbox rows: unresolved, partial: true, and bridge error must
    //    all downgrade the tentative Card::Exit conclusion to concluded: false.
    for mode in ["unresolved", "partial", "error"] {
        let (mut round, mut open, mut reads) = (0usize, true, 0usize);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut elements = vec![
                el("0", "SIElement", BOARD_MEETING, "", &[]),
                el(
                    "0/9",
                    "SIText",
                    MEETING_EXIT,
                    "Leave Meeting",
                    &[BOARD_MEETING],
                ),
            ];
            if round == 0 {
                elements.push(el(
                    "0/4",
                    "SIElement",
                    MEETING_SUB_ACTIONS,
                    "",
                    &[BOARD_MEETING],
                ));
                elements.push(el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "Agreed.",
                    &[OPTION_BUTTON, MEETING_SUB_ACTIONS, BOARD_MEETING],
                ));
            }
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open {
                    &[INBOX, BOARD_MEETING]
                } else {
                    &[INBOX]
                }),
                "inbox_list" => {
                    reads += 1;
                    if reads == 1 || mode == "unresolved" {
                        json!({
                            "partial": false,
                            "messages": [
                                {"index": 0, "id": "offer:1", "can_respond": true, "responded": false},
                                {"index": 1, "id": "board:42", "can_respond": true, "responded": false},
                            ]
                        })
                    } else if mode == "partial" {
                        json!({"partial": true, "messages": []})
                    } else {
                        return format!(
                            r#"{{"id":{},"ok":false,"error":"inbox unavailable"}}"#,
                            req["id"]
                        );
                    }
                }
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    if req["path"] == json!("0/9") {
                        open = false;
                    } else {
                        round += 1;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": [0]})).unwrap();
        assert_eq!(res["closed"], json!(true), "{mode}");
        assert_eq!(res["concluded"], json!(false), "{mode}");
        assert_eq!(res["ended_with"], json!("exit"), "{mode}");
    }

    // 2. Early exit while round 2 dialogue options remain: even if an unrelated pending row flips
    //    to resolved, an ambiguous Multiple snapshot must NOT upgrade concluded to true.
    {
        let (mut round, mut open) = (0usize, true);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let elements = vec![
                el("0", "SIElement", BOARD_MEETING, "", &[]),
                el(
                    "0/4",
                    "SIElement",
                    MEETING_SUB_ACTIONS,
                    "",
                    &[BOARD_MEETING],
                ),
                el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    if round == 0 {
                        "Round 1 answer"
                    } else {
                        "Round 2 dialogue still open"
                    },
                    &[OPTION_BUTTON, MEETING_SUB_ACTIONS, BOARD_MEETING],
                ),
                el(
                    "0/9",
                    "SIText",
                    MEETING_EXIT,
                    "Leave Meeting",
                    &[BOARD_MEETING],
                ),
            ];
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open {
                    &[INBOX, BOARD_MEETING]
                } else {
                    &[INBOX]
                }),
                "inbox_list" => json!({
                    "partial": false,
                    "messages": [
                        {"index": 0, "id": "offer:1", "can_respond": open, "responded": !open},
                        {"index": 1, "id": "board:42", "can_respond": true, "responded": false},
                    ]
                }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    if req["path"] == json!("0/9") {
                        open = false;
                    } else {
                        round += 1;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": [0]})).unwrap();
        assert_eq!(res["closed"], json!(true));
        assert_eq!(res["concluded"], json!(false));
        assert_eq!(res["ended_with"], json!("exit"));
    }
}

#[test]
fn clearing_meeting_options_reaches_exit_without_leaking_background_sub_actions() {
    let (mut round, mut open) = (0usize, true);
    let server = ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let mut elements = vec![
            el("0", "SIElement", BOARD_MEETING, "", &[]),
            el(
                "0/9",
                "SIText",
                MEETING_EXIT,
                "Leave Meeting",
                &[BOARD_MEETING],
            ),
            // Background screen keeps a shown SubActions with a clickable option the whole time.
            el(
                "1/2",
                "SIElement",
                MEETING_SUB_ACTIONS,
                "",
                &["PortalScreen"],
            ),
            el(
                "1/2/0/0",
                "SIText",
                "text",
                "Background action",
                &[OPTION_BUTTON, MEETING_SUB_ACTIONS, "PortalScreen"],
            ),
        ];
        if round == 0 {
            elements.push(el(
                "0/4",
                "SIElement",
                MEETING_SUB_ACTIONS,
                "",
                &[BOARD_MEETING],
            ));
            elements.push(el(
                "0/4/0/0",
                "SIText",
                "text",
                "Real meeting answer",
                &[OPTION_BUTTON, MEETING_SUB_ACTIONS, BOARD_MEETING],
            ));
        }
        let out = match req["op"].as_str().unwrap() {
            "game_state" => game_state(if open {
                &["PortalScreen", BOARD_MEETING]
            } else {
                &["PortalScreen"]
            }),
            "ui_find" => find_in(&elements, &req),
            "ui_press" => {
                assert_ne!(
                    req["path"],
                    json!("1/2/0/0"),
                    "must never press background SubActions after meeting options clear"
                );
                if req["path"] == json!("0/9") {
                    open = false;
                } else {
                    round += 1;
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, out)
    });
    let _env = BridgeEnv::set(server.addr());
    let res = meeting(&json!({})).unwrap();
    assert_eq!(res["closed"], json!(true));
    assert_eq!(res["concluded"], json!(true));
    assert_eq!(res["ended_with"], json!("completed"));
    assert_eq!(res["rounds"], json!(1));
    assert_eq!(presses(&server.requests()), ["0/4/0/0", "0/9"]);
}

#[test]
fn non_quick_chat_exit_buttons_visible_leave_label_normalizes_to_exit_and_checks_inbox() {
    for leave_label in ["Leave Meeting", "Sair da reunião"] {
        let (mut round, mut open) = (0usize, true);
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let mut elements = vec![
                el("0", "SIElement", PLAYER_MEETING, "", &[]),
                el("0/7", "SIElement", QUICK_CHAT_EXIT, "", &[PLAYER_MEETING]),
                el(
                    "0/7/0/0",
                    "SIText",
                    "text",
                    leave_label,
                    &[OPTION_BUTTON, QUICK_CHAT_EXIT, PLAYER_MEETING],
                ),
            ];
            if round == 0 {
                elements.push(el(
                    "0/4",
                    "SIElement",
                    MEETING_SUB_ACTIONS,
                    "",
                    &[PLAYER_MEETING],
                ));
                elements.push(el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    "Let's talk.",
                    &[OPTION_BUTTON, MEETING_SUB_ACTIONS, PLAYER_MEETING],
                ));
            }
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open {
                    &[INBOX, PLAYER_MEETING]
                } else {
                    &[INBOX]
                }),
                "inbox_list" => json!({
                    "partial": false,
                    "messages": [{"index": 0, "id": "m:7", "can_respond": true, "responded": false}]
                }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    if req["path"] == json!("0/7/0/0") {
                        open = false;
                    } else {
                        round += 1;
                    }
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": [0]})).unwrap();
        assert_eq!(res["closed"], json!(true), "{leave_label}");
        assert_eq!(res["concluded"], json!(false), "{leave_label}");
        assert_eq!(res["ended_with"], json!("exit"), "{leave_label}");
    }
}

#[test]
fn round_zero_end_or_exit_buttons_visible_never_reports_concluded_true() {
    // 1. choices: [] when round-0 options already contain an end option ("Terminar conversa" / "End Meeting").
    for end_label in ["Terminar conversa", "End Meeting"] {
        let mut open = true;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let elements = vec![
                el("0", "SIElement", MEETING, "", &[]),
                el("0/4", "SIElement", MEETING_OPTIONS, "", &[MEETING]),
                el(
                    "0/4/0/0",
                    "SIText",
                    "text",
                    end_label,
                    &[OPTION_BUTTON, MEETING_OPTIONS, MEETING],
                ),
            ];
            let out = match req["op"].as_str().unwrap() {
                "game_state" => game_state(if open { &[MEETING] } else { &[] }),
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    open = false;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": []})).unwrap();
        assert_eq!(res["closed"], json!(true), "{end_label}");
        assert_eq!(res["rounds"], json!(0), "{end_label}");
        assert_eq!(res["concluded"], json!(false), "{end_label}");
    }

    // 2. Card opens directly on ExitButtonsVisible at round 0 (both QuickChat and BoardMeeting).
    for (panel, exit_label) in [(QUICK_CHAT, "End Chat"), (BOARD_MEETING, "End Meeting")] {
        let mut open = true;
        let server = ScriptedServer::start(move |line| {
            let req: Value = serde_json::from_str(line).unwrap();
            let elements = vec![
                el("0", "SIElement", panel, "", &[]),
                el("0/7", "SIElement", QUICK_CHAT_EXIT, "", &[panel]),
                el(
                    "0/7/0/0",
                    "SIText",
                    "text",
                    exit_label,
                    &[OPTION_BUTTON, QUICK_CHAT_EXIT, panel],
                ),
            ];
            let out = match req["op"].as_str().unwrap() {
                "game_state" => {
                    if open {
                        game_state(&[panel])
                    } else {
                        game_state(&[])
                    }
                }
                "ui_find" => find_in(&elements, &req),
                "ui_press" => {
                    open = false;
                    json!({"pressed": true})
                }
                op => panic!("unexpected op {op}"),
            };
            reply(line, out)
        });
        let _env = BridgeEnv::set(server.addr());
        let res = meeting(&json!({"choices": []})).unwrap();
        assert_eq!(res["closed"], json!(true), "{panel}");
        assert_eq!(res["rounds"], json!(0), "{panel}");
        assert_eq!(res["concluded"], json!(false), "{panel}");
    }
}

#[test]
fn meeting_interact_early_close_uses_named_close_button_and_keeps_concluded_false() {
    let mut round = 0usize;
    let mut open = true;
    let server = ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let anchors = [
            "StandardButton",
            "SpeakToMeetingAnswerActionButton",
            "NewsResponseOptionalButtons",
        ];
        let mut elements = vec![
            el("0", "SIElement", QUICK_CHAT, "", &[]),
            el("0/2/0", "SIText", "text", "Li Wei", &[QUICK_CHAT]),
            el("0/2/1", "SIText", "text", "€43.5K p/w", &[QUICK_CHAT]),
            // SIButton directly named `close-button` (not nested under a `close-button` ancestor).
            el("0/9", "SIButton", CLOSE_BUTTON, "", &[QUICK_CHAT]),
            el("0/4", "SIElement", MEETING_OPTIONS, "", &[QUICK_CHAT]),
        ];
        if round == 0 {
            elements.push(el(
                "0/4/0/0/0",
                "SIText",
                "text",
                "We\u{2019}re very keen",
                &anchors,
            ));
            elements.push(el("0/4/0/1/0", "SIText", "text", "Not sure", &anchors));
        } else {
            elements.push(el("0/4/0/0/0", "SIText", "text", "Agree", &anchors));
            elements.push(el("0/4/0/1/0", "SIText", "text", "Walk away", &anchors));
        }
        let out = match req["op"].as_str().unwrap() {
            "game_state" => game_state(if open { &[QUICK_CHAT] } else { &[] }),
            "ui_find" => find_in(&elements, &req),
            "ui_press" => {
                if req["path"] == json!("0/9") {
                    open = false;
                } else {
                    round += 1;
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        reply(line, out)
    });
    let _env = BridgeEnv::set(server.addr());

    let res = meeting_interact(&[json!("very keen")], true).unwrap();
    assert_eq!(res["closed"], json!(true));
    assert_eq!(res["concluded"], json!(false));
    assert_eq!(res["ended_with"], json!(CLOSE_BUTTON));
    assert_eq!(res["rounds"], json!(1));
    assert_eq!(presses(&server.requests()), ["0/4/0/0/0", "0/9"]);
    // Short quick-chat lines ("Li Wei", "€43.5K p/w") are preserved.
    let prompts = res["final_prompts"].as_array().unwrap();
    assert!(prompts.contains(&json!("Li Wei")), "{prompts:?}");
    assert!(prompts.contains(&json!("€43.5K p/w")), "{prompts:?}");
}

#[test]
fn meeting_interact_propagates_end_meeting_press_error_without_falling_back_to_close_button() {
    let server = ScriptedServer::start(move |line| {
        let req: Value = serde_json::from_str(line).unwrap();
        let anchors = [
            "StandardButton",
            "SpeakToMeetingAnswerActionButton",
            "NewsResponseOptionalButtons",
        ];
        let elements = vec![
            el("0", "SIElement", QUICK_CHAT, "", &[]),
            el("0/4", "SIElement", MEETING_OPTIONS, "", &[QUICK_CHAT]),
            el("0/4/0/0/0", "SIText", "text", "Continue talking", &anchors),
            el("0/7", "SIElement", QUICK_CHAT_EXIT, "", &[QUICK_CHAT]),
            el(
                "0/7/0/0",
                "SIText",
                "text",
                "End Chat",
                &[OPTION_BUTTON, QUICK_CHAT_EXIT, QUICK_CHAT],
            ),
            el("0/9", "SIButton", CLOSE_BUTTON, "", &[QUICK_CHAT]),
        ];
        match req["op"].as_str().unwrap() {
            "game_state" => reply(line, game_state(&[QUICK_CHAT])),
            "ui_find" => reply(line, find_in(&elements, &req)),
            "ui_press" => {
                if req["path"] == json!("0/7/0/0") {
                    json!({
                        "id": id_of(line),
                        "ok": false,
                        "error": "bridge timeout pressing End Chat"
                    })
                    .to_string()
                } else {
                    panic!("must not fall back to pressing {:?}", req["path"]);
                }
            }
            op => panic!("unexpected op {op}"),
        }
    });
    let _env = BridgeEnv::set(server.addr());

    let err = meeting_interact(&[], true).unwrap_err();
    assert!(
        err.message.contains("bridge timeout"),
        "expected bridge error to propagate, got: {}",
        err.message
    );
    assert_eq!(presses(&server.requests()), ["0/7/0/0"]);
}
