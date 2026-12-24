use serde_json::json;

use super::*;

fn text(path: &str, name: Option<&str>, text: &str, ancestors: &[&str]) -> Element {
    Element {
        path: path.into(),
        name: name.map(str::to_string),
        text: Some(text.into()),
        value: None,
        enabled: true,
        shown: true,
        children: 0,
        ancestors: ancestors.iter().map(|name| name.to_string()).collect(),
        classes: Vec::new(),
    }
}

#[test]
fn money_reads_thousands_millions_and_wages() {
    assert_eq!(parse_money("1,9M €"), Some(1_900_000));
    assert_eq!(parse_money("275m €"), Some(275_000));
    assert_eq!(parse_money("2 900 € p/s"), Some(2_900));
    assert_eq!(parse_money("23,5m € p/s"), Some(23_500));
    assert_eq!(parse_money("<b>1,03M €</b>"), Some(1_030_000));
    assert_eq!(parse_money("Transferência"), None);
    assert_eq!(parse_money("€1.9M"), Some(1_900_000));
    assert_eq!(parse_money("€275K"), Some(275_000));
    assert_eq!(parse_money("€23.5K p/w"), Some(23_500));
    assert_eq!(parse_money("€2,900 p/w"), Some(2_900));
    assert_eq!(parse_money("2.900 € p.W."), Some(2_900));
    assert_eq!(parse_money("€1,250,000"), Some(1_250_000));
    assert_eq!(parse_money("1,03M €."), Some(1_030_000));
    assert_eq!(parse_money("€500 bonus"), Some(500));
    assert_eq!(parse_money("€2,000 Min fee"), Some(2_000));
    assert_eq!(parse_money("€1.5bn"), Some(1_500_000_000));
    assert_eq!(
        parse_money_range("160m € - 1,6M €"),
        Some((160_000, 1_600_000))
    );
    assert_eq!(parse_money_range("90m €"), Some((90_000, 90_000)));
    assert_eq!(
        parse_money_range("€160K - €1.6M"),
        Some((160_000, 1_600_000))
    );
}

#[test]
fn a_short_name_is_the_same_player() {
    assert!(same_player("O. Larraz", "Oliver Larraz"));
    assert!(same_player("<link=\"0\">O. Larraz</link>", "oliver larraz"));
    assert!(same_player("Oliver Larraz", "O. Larraz"));
    assert!(!same_player("O. Larraz", "Pedro Larraz"));
    assert!(!same_player("Oscar Larraz", "Oliver Larraz"));
    assert!(!same_player("Larraz", "Oliver Larraz"));
}

#[test]
fn the_first_link_id_is_read_from_the_markup() {
    assert_eq!(
        first_link("<link=\"0\"><style=\"Norml\">O. Larraz</style></link>"),
        Some(0)
    );
    assert_eq!(first_link("<link=12>x</link>"), Some(12));
    assert_eq!(first_link("Larraz"), None);
}

#[test]
fn a_scout_report_row_reads_every_cell() {
    let row = [
        text(
            "r/0",
            None,
            "<link=\"0\">Oliver Larraz</link>",
            &["player-name-button-template", "View"],
        ),
        text("r/1", Some("text"), "23", &["View", "table"]),
        text("r/2", None, "Estados Unidos", &["NationLink", "View"]),
        text("r/3", None, "Vancouver", &["ClubLink", "View"]),
        text("r/4", Some("primary-text"), "MLS", &["View", "table"]),
        text(
            "r/5",
            None,
            "MD, M/MO (C)",
            &["data_display-cell-combo_cell-x", "View"],
        ),
        text(
            "r/6",
            Some("text"),
            "Médio Box-to-Box",
            &["data_display-cell-combo_cell-x", "View"],
        ),
        text(
            "r/7",
            None,
            "275m € - 2,8M €",
            &[
                "data_display-cell-icon-string-transfer-value-unpacked",
                "View",
            ],
        ),
        text(
            "r/8",
            Some("grade-text"),
            "15",
            &["player-recommendation-cell-gradinginfo-visible", "View"],
        ),
        text(
            "r/9",
            Some("text"),
            "Bom",
            &["player-recommendation-cell-gradinginfo-visible", "View"],
        ),
        text("r/10", None, "Emp", &["pc-button", "StatusFlags", "View"]),
    ];
    let parsed = parse_scout_row(&row).unwrap();
    assert_eq!(parsed["name"], json!("Oliver Larraz"));
    assert_eq!(parsed["age"], json!(23));
    assert_eq!(parsed["nation"], json!("Estados Unidos"));
    assert_eq!(parsed["club"], json!("Vancouver"));
    assert_eq!(parsed["division"], json!("MLS"));
    assert_eq!(parsed["positions"], json!("MD, M/MO (C)"));
    assert_eq!(parsed["role"], json!("Médio Box-to-Box"));
    assert_eq!(parsed["value_low"], json!(275_000));
    assert_eq!(parsed["value_high"], json!(2_800_000));
    assert_eq!(parsed["grade"], json!(15));
    assert_eq!(parsed["recommendation"], json!("Bom"));
    assert_eq!(parsed["flags"], json!(["Emp"]));
    assert!(parse_scout_row(&row[1..]).is_none());
}

#[test]
fn a_tile_pairs_its_label_with_the_values_beside_it() {
    let labels = [
        text(
            "0/4/3/1/0",
            Some("action-name-large-text"),
            "Orçamento de Observação",
            &[],
        ),
        text(
            "0/4/4/1/0",
            Some("action-name-large-text"),
            "Responsabilidades",
            &[],
        ),
    ];
    let values = [text(
        "0/4/3/1/1/0/0",
        Some("action-secondary-text"),
        "384m €",
        &[],
    )];
    let extras = [text(
        "0/4/3/1/1/1/0",
        Some("action-secondary-extra-text"),
        "Época: 454m €",
        &[],
    )];
    assert_eq!(
        parse_tiles(&labels, &values, &extras),
        vec![
            json!({"label": "Orçamento de Observação", "value": "384m €", "extra": "Época: 454m €"}),
            json!({"label": "Responsabilidades", "value": null, "extra": null}),
        ]
    );
}

#[test]
fn a_player_report_groups_attributes_by_section() {
    let row = ["non-clickable-attributes_row", "PlayerAttributesBlock"];
    let texts = [
        text("a/0", Some("player-pos-text"), "MD, M/MO (C)", &[]),
        text("a/1", None, "Técnicos", &["IsGoalkeeper"]),
        text("a/2", Some("text"), "Cantos", &row),
        text("a/3", Some("badge-text"), "12", &row),
        text("a/4", Some("text"), "Passe", &row),
        text("a/5", Some("badge-text"), "15", &row),
        text("a/6", None, "Mentais", &["IsGoalkeeper"]),
        text("a/7", Some("text"), "Visão", &row),
        text("a/8", Some("badge-text"), "14", &row),
        text("a/9", None, "Médio Box-to-Box", &["View", "RoleTable"]),
        text("a/10", Some("LeftFootText"), "Pé Esquerdo", &[]),
        text("a/11", Some("text"), "Razoável", &[]),
        text("a/12", Some("RightFootText"), "Pé Direito", &[]),
        text("a/13", Some("text"), "Muito Bom", &[]),
        text("a/14", Some("PersonHeightText"), "1,80 m", &[]),
        text("a/15", Some("PlayerPersonalityText"), "Determinado", &[]),
    ];
    let player = parse_player(&texts);
    assert_eq!(player["positions"], json!(["MD, M/MO (C)"]));
    assert_eq!(player["roles"], json!(["Médio Box-to-Box"]));
    assert_eq!(
        player["attributes"],
        json!([
            {"section": "Técnicos", "attributes": [{"name": "Cantos", "value": 12}, {"name": "Passe", "value": 15}]},
            {"section": "Mentais", "attributes": [{"name": "Visão", "value": 14}]}
        ])
    );
    assert_eq!(player["left_foot"], json!("Razoável"));
    assert_eq!(player["right_foot"], json!("Muito Bom"));
    assert_eq!(player["height"], json!("1,80 m"));
    assert_eq!(player["personality"], json!("Determinado"));
}

#[test]
fn an_offer_card_reads_its_speaker_actions_terms_and_costs() {
    let action = ["TitleFrame", "StandardButton"];
    let texts = [
        text("c/0", Some("Name"), "Pat Onstad", &[]),
        text("c/1", Some("Job"), "Director de Futebol", &[]),
        text(
            "c/2",
            Some("text"),
            "Acho que 1,9M € chega.",
            &["NPCBubbleFrame"],
        ),
        text("c/3", Some("text"), "Apresentar Proposta", &action),
        text("c/4", Some("text"), "Sugerir Termos", &action),
        text("c/5", Some("text"), "Usar sugestão de Onstad", &action),
        text("c/6", Some("player-text"), "(Oliver Larraz)", &[]),
        text(
            "c/7",
            Some("primary-text"),
            "Valor",
            &["primary-text-visible"],
        ),
        text("c/8", None, "1,9M €", &["combobox"]),
        text(
            "c/9",
            Some("primary-text"),
            "Prestações (a cada 6 meses)",
            &["primary-text-visible"],
        ),
        text(
            "c/10",
            None,
            "2 prestações (45m € cada)",
            &["SelectionField"],
        ),
        text("c/11", None, "90m €", &["fixed-text-visible"]),
        text("c/12", Some("Text_TotalCostValue"), "2,4M €", &[]),
        text("c/13", None, "Transferência", &["RecruitmentBudgets"]),
        text("c/14", None, "Disponível", &["RecruitmentBudgets"]),
        text("c/15", None, "1,03M €", &["RecruitmentBudgets"]),
    ];
    let offer = parse_offer(&texts);
    assert_eq!(offer["speaker"], json!("Pat Onstad"));
    assert_eq!(offer["says"], json!(["Acho que 1,9M € chega."]));
    assert_eq!(
        offer["actions"],
        json!([
            "Apresentar Proposta",
            "Sugerir Termos",
            "Usar sugestão de Onstad"
        ])
    );
    assert_eq!(offer["player"], json!("Oliver Larraz"));
    assert_eq!(
        offer["terms"],
        json!([
            {"label": "Valor", "values": ["1,9M €"]},
            {"label": "Prestações (a cada 6 meses)", "values": ["2 prestações (45m € cada)", "90m €"]}
        ])
    );
    assert_eq!(
        offer["total_cost"],
        json!({"text": "2,4M €", "euros": 2_400_000})
    );
    assert_eq!(
        offer["budgets"],
        json!([{"label": "Transferência", "available": "1,03M €", "euros": 1_030_000}])
    );
}

#[test]
fn the_board_actions_are_not_offer_actions() {
    let texts = [
        text(
            "c/0",
            Some("text"),
            "Apresentar Proposta",
            &[
                "TitleFrame",
                "StandardButton",
                "View",
                "NewsResponseOptionalButtons",
            ],
        ),
        text(
            "c/1",
            Some("text"),
            "Acções da Direcção",
            &["TitleFrame", "StandardButton", "AdditionalActions"],
        ),
    ];
    assert_eq!(
        parse_offer(&texts)["actions"],
        json!(["Apresentar Proposta"])
    );
}

#[test]
fn the_exit_is_the_response_button_without_a_title_frame() {
    let texts = [
        text(
            "c/0",
            Some("text"),
            "Finalizar Acordo",
            &[
                "TitleFrame",
                "StandardButton",
                "View",
                "NewsResponseOptionalButtons",
            ],
        ),
        text(
            "c/1",
            Some("text"),
            "Sair",
            &["StandardButton", "View", "NewsResponseOptionalButtons"],
        ),
    ];
    assert_eq!(exit_text(&texts).and_then(plain).as_deref(), Some("Sair"));
    assert_eq!(parse_card(&texts)["actions"], json!(["Finalizar Acordo"]));
}

fn agent_card(says: &str, actions: &[&str], exit: Option<&str>) -> Vec<Element> {
    let action = [
        "TitleFrame",
        "StandardButton",
        "View",
        "NewsResponseOptionalButtons",
    ];
    let mut texts = vec![text("c/0", Some("text"), says, &["NPCBubbleFrame"])];
    for (i, label) in actions.iter().enumerate() {
        texts.push(text(&format!("c/a{i}"), Some("text"), label, &action));
    }
    if let Some(exit) = exit {
        texts.push(text(
            "c/x",
            Some("text"),
            exit,
            &["StandardButton", "View", "NewsResponseOptionalButtons"],
        ));
    }
    texts
}

#[test]
fn a_card_has_not_answered_while_its_bubble_is_unchanged() {
    let promises = agent_card(
        "Estas são as condições preliminares.",
        &["Finalizar Promessas", "Cancelar negociações"],
        None,
    );
    let before = parse_card(&promises);
    assert!(card_answer(&promises, &before).is_none());
}

#[test]
fn an_agreed_stage_answers_with_the_next_actions() {
    let before = parse_card(&agent_card(
        "Estas são as condições preliminares.",
        &["Finalizar Promessas", "Cancelar negociações"],
        None,
    ));
    let contract = agent_card(
        "Aqui estão as exigências contratuais.",
        &["Finalizar Acordo", "Cancelar negociações"],
        None,
    );
    let (exit, says, actions) = card_answer(&contract, &before).expect("answered");
    assert!(exit.is_none());
    assert_eq!(says, json!(["Aqui estão as exigências contratuais."]));
    assert_eq!(actions, ["Finalizar Acordo", "Cancelar negociações"]);
}

#[test]
fn a_final_answer_offers_the_exit() {
    let before = parse_card(&agent_card(
        "Aqui estão as exigências contratuais.",
        &["Finalizar Acordo", "Cancelar negociações"],
        None,
    ));
    let done = agent_card("Temos acordo.", &[], Some("Sair"));
    let (exit, says, actions) = card_answer(&done, &before).expect("answered");
    assert_eq!(exit.as_ref().and_then(plain).as_deref(), Some("Sair"));
    assert_eq!(says, json!(["Temos acordo."]));
    assert!(actions.is_empty());
}

#[test]
fn a_new_bubble_with_the_same_actions_is_still_waiting() {
    let actions = ["Finalizar Acordo", "Cancelar negociações"];
    let before = parse_card(&agent_card("Primeira.", &actions, None));
    assert!(card_answer(&agent_card("Segunda.", &actions, None), &before).is_none());
}

#[test]
fn a_contract_card_reads_the_staff_counts() {
    let texts = [
        text("c/0", Some("Name"), "Chris Hernández", &[]),
        text(
            "c/1",
            Some("primary-text"),
            "Ordenado",
            &["primary-text-visible"],
        ),
        text("c/2", None, "2 900 € p/s", &["combobox"]),
        text("c/3", Some("RecruitmentStaffCount"), "7", &[]),
        text("c/4", Some("RecruitmentStaffMax"), "10", &[]),
    ];
    let contract = parse_contract(&texts);
    assert_eq!(
        contract["terms"],
        json!([{"label": "Ordenado", "values": ["2 900 € p/s"]}])
    );
    assert_eq!(contract["staff"], json!({"recruitment": "7/10"}));
}

#[test]
fn a_rounded_amount_is_close_to_the_one_set() {
    assert!(close_to(1_900_000, 1_920_000));
    assert!(close_to(165_000, 165_000));
    assert!(!close_to(1_600_000, 1_900_000));
}

#[test]
fn an_old_amount_within_the_rounding_is_not_the_one_set() {
    // Live: a wage of 48 000 € set to 50 000 € first read back as the old amount.
    assert!(!shows_set(48_000, 50_000, &[48_000]));
    assert!(shows_set(50_000, 50_000, &[48_000]));
    assert!(shows_set(50_000, 50_000, &[50_000]));
    assert!(shows_set(1_900_000, 1_920_000, &[1_800_000]));
    assert!(!shows_set(1_600_000, 1_900_000, &[]));
}

#[test]
fn the_name_condition_field_is_the_one_in_its_row() {
    let labels = [
        text("0/8/1/4/0/0", Some("condition-name-text"), "Posição", &[]),
        text("0/8/2/4/0/0", Some("condition-name-text"), "Nome", &[]),
    ];
    let fields = [
        text("0/8/1/8/0/0/0/0", None, "", &["EditBox"]),
        text("0/8/2/8/0/0/0/0", None, "", &["EditBox"]),
    ];
    assert_eq!(
        condition_field(&labels, &fields, "Nome").map(|field| field.path.as_str()),
        Some("0/8/2/8/0/0/0/0")
    );
    assert_eq!(condition_field(&labels, &fields, "Clube"), None);
    assert_eq!(condition_field(&labels, &[], "Nome"), None);
}

#[test]
fn a_short_name_is_searched_by_its_last_name() {
    assert_eq!(search_text("Michael Hoyos"), "Michael Hoyos");
    assert_eq!(search_text("O. Larraz"), "Larraz");
    assert_eq!(search_text("  Hugo   Lloris "), "Hugo Lloris");
}

#[test]
fn a_tab_title_counts_its_rows() {
    assert_eq!(selling::title_count("Propostas (2)"), Some(2));
    assert_eq!(selling::title_count("Interesse activo (0)"), Some(0));
    assert_eq!(selling::title_count("Propostas"), None);
}

#[test]
fn a_transfer_status_page_reads_its_tiles_dropdowns_and_interest() {
    let tile = |tile: &'static str| ["Frame", tile, "Transfer", "LeftFrame"];
    let texts = [
        text("s/0", Some("value"), "500m €", &tile("TransferValue")),
        text("s/1", Some("text"), "Listado", &tile("TransferStatus")),
        text("s/2", Some("text"), "Indisponível", &tile("LoanStatus")),
        text(
            "s/3",
            Some("Title"),
            "Propostas (1)",
            &["Offers", "TabButtons", "LeftFrame"],
        ),
        text(
            "s/4",
            Some("Title"),
            "Interesse activo (2)",
            &["ActiveInterests", "TabButtons", "LeftFrame"],
        ),
        text(
            "s/5",
            Some("Title"),
            "Interesse falado (0)",
            &["RumouredInterests", "TabButtons", "LeftFrame"],
        ),
        text(
            "s/6",
            Some("text"),
            "Na lista de transferências",
            &[
                "BindingExpect",
                "SelectionField",
                "SetTransferStatusDropdown",
            ],
        ),
        text(
            "s/7",
            Some("text"),
            "",
            &["BindingExpect", "SelectionField", "SetLoanStatusDropdown"],
        ),
        text(
            "s/8",
            Some("text"),
            "Preço Exigido",
            &["AskingPrice", "TransferStatus"],
        ),
        text(
            "s/9",
            None,
            "500m €",
            &[
                "combobox",
                "inputs-combobox-controls-default",
                "AskingPrice",
            ],
        ),
    ];
    let status = selling::parse_transfer_status(&texts);
    assert_eq!(status["transfer_value"], json!("500m €"));
    assert_eq!(status["transfer_tile"], json!("Listado"));
    assert_eq!(status["loan_tile"], json!("Indisponível"));
    assert_eq!(
        status["transfer_status"],
        json!("Na lista de transferências")
    );
    // The tab behind leaves its dropdown's text empty.
    assert_eq!(status["loan_status"], json!(null));
    assert_eq!(
        status["asking_price"],
        json!({"shows": "500m €", "euros": 500_000})
    );
    assert_eq!(
        status["interest"],
        json!({"offers": 1, "active": 2, "rumoured": 0})
    );
}

/// The Inter Miami trade for Felipe Andrade, as the card drew it live (2026-12-01).
fn trade_card() -> Vec<Element> {
    let bubble = ["BubbleBackground", "NPCBubbleFrame"];
    let action = [
        "TitleFrame",
        "StandardButton",
        "SpeakToOptionalActionButton",
    ];
    let row = ["SelectionField", "inputs-combobox-default-default"];
    let kind = ["primary-text-visible", "text-frame"];
    let control = ["dropdown-secondary-leading-icon-trailing-icon-label"];
    let rows: [(Option<&str>, &str, &[&str]); 25] = [
        (Some("Name"), "Pat Onstad", &["PrimarySender"]),
        (Some("Job"), "Director de Futebol", &["PrimarySender"]),
        (
            Some("text"),
            "Responder à proposta do Inter Miami.",
            &bubble,
        ),
        (
            Some("text"),
            "Houston tem 2,82M € restantes em Atribuição Geral de Fundos",
            &bubble,
        ),
        (Some("text"), "Aceitar Proposta", &action),
        (
            Some("text"),
            "Pedir opinião do Director desportivo",
            &action,
        ),
        (Some("text"), "Rejeitar Proposta", &action),
        (
            Some("mls-trade-offer-text"),
            "Proposta de Troca",
            &["top-bar-frame"],
        ),
        (
            Some("items-to-be-received-text"),
            "Itens a Ser Recebidos",
            &["Frame"],
        ),
        (
            Some("text"),
            "Inter Miami",
            &["data_display-cell-standard-small-7"],
        ),
        (Some("label"), "Adicionar", &control),
        (Some("primary-text"), "Alocação do Draft", &kind),
        (
            Some("text"),
            "'Superdraft' de 2027 1ºª ronda - Escolha do Chigaco Fire na MLS",
            &row,
        ),
        (Some("primary-text"), "Alocação do Draft", &kind),
        (
            Some("text"),
            "'Superdraft' de 2029 1ºª ronda - Escolha do Inter Miami na MLS",
            &row,
        ),
        (
            Some("assistant-recommendation-label"),
            "Recomendado",
            &["dof-recommendation-visible"],
        ),
        (None, "0 €", &["combobox"]),
        (Some("label"), "Confirmar", &["dof-recommendation-visible"]),
        (
            Some("entire-offer-text"),
            "Proposta completa",
            &["entire-offer-negotiable-visible"],
        ),
        (Some("items-offered-text"), "Itens Oferecidos", &["Frame"]),
        (
            Some("text"),
            "Houston",
            &["data_display-cell-standard-small-4"],
        ),
        (Some("label"), "Adicionar", &control),
        (Some("primary-text"), "Nome", &kind),
        (Some("text"), "Felipe Andrade", &row),
        (Some("primary-text"), "Atribuição Geral de Fundos", &kind),
    ];
    let mut texts: Vec<Element> = rows
        .iter()
        .enumerate()
        .map(|(i, (name, shown, ancestors))| text(&format!("t/{i}"), *name, shown, ancestors))
        .collect();
    texts.push(text("t/money", None, "73m €", &["combobox"]));
    texts
}

#[test]
fn a_trade_offer_reads_both_sides_the_advice_and_the_actions() {
    let offer = trade::parse_trade_offer(&trade_card());
    assert_eq!(offer["title"], json!("Proposta de Troca"));
    assert_eq!(offer["speaker"], json!("Pat Onstad"));
    assert_eq!(offer["advice"].as_array().unwrap().len(), 2);
    assert_eq!(
        offer["actions"],
        json!([
            "Aceitar Proposta",
            "Pedir opinião do Director desportivo",
            "Rejeitar Proposta"
        ])
    );
    assert_eq!(
        offer["receive"],
        json!({"club": "Inter Miami", "items": [
            {"kind": "Alocação do Draft", "value": "'Superdraft' de 2027 1ºª ronda - Escolha do Chigaco Fire na MLS"},
            {"kind": "Alocação do Draft", "value": "'Superdraft' de 2029 1ºª ronda - Escolha do Inter Miami na MLS"},
        ]})
    );
    assert_eq!(
        offer["give"],
        json!({"club": "Houston", "items": [
            {"kind": "Nome", "value": "Felipe Andrade"},
            {"kind": "Atribuição Geral de Fundos", "value": "73m €"},
        ]})
    );
}

#[test]
fn only_our_own_trade_request_has_an_outgoing_action() {
    // Another club's offer names the receiving club and answers with accept and reject.
    assert_eq!(
        trade::outgoing_action(&trade::parse_trade_offer(&trade_card())),
        None
    );
    // "Pedir para trocar para outras equipas da MLS", live 2026-12-08: no receiving club, one action.
    let request = json!({
        "kind": "trade",
        "actions": ["Fomentar o negócio"],
        "receive": {"club": null, "items": []},
        "give": {"club": "Houston", "items": [
            {"kind": "Nome", "value": "Duncan McGuire"},
            {"kind": "Valor mínimo das propostas de outros clubes", "value": "0 €"},
        ]},
    });
    assert_eq!(
        trade::outgoing_action(&request),
        Some("Fomentar o negócio".into())
    );
    let mut answered = request.clone();
    answered["actions"] = json!(["Aceitar Proposta"]);
    assert_eq!(trade::outgoing_action(&answered), None);
    let mut two = request.clone();
    two["actions"] = json!(["Fomentar o negócio", "Outra"]);
    assert_eq!(trade::outgoing_action(&two), None);
    let mut cash = request;
    cash["kind"] = json!("transfer");
    assert_eq!(trade::outgoing_action(&cash), None);
}

#[test]
fn a_trade_item_without_a_value_is_kept() {
    let mut texts = trade_card();
    texts.pop();
    let offer = trade::parse_trade_offer(&texts);
    assert_eq!(
        offer["give"]["items"][1],
        json!({"kind": "Atribuição Geral de Fundos", "value": null})
    );
}

#[test]
fn a_dynamic_card_trade_reply_reads_clubs_offer_and_player() {
    let texts = [
        text(
            "t/0",
            Some("MessageBodyText"),
            "Cincinnati are interested in a trade with Houston involving Duncan McGuire.\nThey are offering €275K from their General Allocation money to complete the trade.",
            &["MessageAttachments"],
        ),
        text(
            "t/1",
            Some("buyingclubname"),
            "<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">Cincinnati</style></link></color>",
            &["title_filter", "Team1", "Row1", "Trade Details"],
        ),
        text(
            "t/2",
            Some("sellingclubname"),
            "<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">Houston</style></link></color>",
            &["title_filter", "Team2", "Row1", "Trade Details"],
        ),
        text(
            "t/3",
            Some("MSL"),
            "Items Offered",
            &["title_filter", "ItemsOffered", "Row2", "Trade Details"],
        ),
        text(
            "t/4",
            Some("MSL"),
            "€275K (General Allocation money)",
            &["ItemsOffered", "Row2", "Trade Details"],
        ),
        text(
            "t/5",
            Some("MSL"),
            "Items Traded Out",
            &["title_filter", "ItemsTradedOut", "Row2", "Trade Details"],
        ),
        text(
            "t/6",
            Some("MSL"),
            "<color=\"#FFFFFF\"><link=\"0\"><style=\"Norml\">Duncan McGuire</style></link></color>",
            &["ItemsTradedOut", "Row2", "Trade Details"],
        ),
    ];
    let reply = trade::parse_trade_reply(
        "Cincinnati propose trade with Houston",
        Some("msg-1"),
        None,
        &texts,
        true,
    );
    assert_eq!(reply["kind"], json!("trade_reply"));
    assert_eq!(reply["read_only"], json!(true));
    assert_eq!(reply["message_id"], json!("msg-1"));
    assert_eq!(
        reply["title"],
        json!("Cincinnati propose trade with Houston")
    );
    assert_eq!(reply["from_club"], json!("Cincinnati"));
    assert_eq!(reply["to_club"], json!("Houston"));
    assert_eq!(
        reply["offered"],
        json!([{"value": "€275K", "kind": "General Allocation money"}])
    );
    assert_eq!(
        reply["traded_out"],
        json!([{"value": "Duncan McGuire", "kind": null}])
    );
    assert_eq!(reply["complete"], json!(true));
    assert!(reply["body"].as_str().unwrap().contains("€275K"));
    assert!(
        reply["next_step"]
            .as_str()
            .unwrap()
            .contains("inbox options")
    );
    assert!(trade::has_trade_details(&texts));
    assert!(!trade::has_trade_details(&[text(
        "t/0",
        Some("MSL"),
        "Duncan McGuire",
        &["ItemsTradedOut", "Row2"],
    )]));
}

#[test]
fn trade_reply_inbox_options_identify_accept_and_reject() {
    let reply = json!({
        "index": 2,
        "can_respond": true,
        "responded": false,
        "note": null,
        "options": [
            {"index": 0, "label": "View Offer", "action_id": 44, "disabled": false, "dispatchable": false, "simple": true, "needs_navigation": true, "needs_popup": false, "response_id": 0, "response_value": null},
            {"index": 1, "label": "Reject", "action_id": -1, "disabled": false, "dispatchable": true, "simple": true, "needs_navigation": false, "needs_popup": false, "response_id": 0, "response_value": 5},
            {"index": 2, "label": "Accept", "action_id": -1, "disabled": false, "dispatchable": true, "simple": true, "needs_navigation": false, "needs_popup": false, "response_id": 0, "response_value": 0}
        ]
    });
    let context = json!({"kind": "trade_reply"});
    let (index, label, _) = trade::inbox_reply_option_from(&reply, 2, "accept", &context).unwrap();
    assert_eq!((index, label.as_str()), (2, "Accept"));
    let (index, label, _) = trade::inbox_reply_option_from(&reply, 2, "reject", &context).unwrap();
    assert_eq!((index, label.as_str()), (1, "Reject"));
    assert!(trade::is_inbox_reject_option(&json!({
        "label": "Rejeitar", "action_id": -1, "response_value": 5
    })));
    assert!(trade::is_inbox_reject_option(&json!({
        "label": "", "action_id": -1, "response_value": 5
    })));
    assert!(!trade::is_inbox_reject_option(&json!({
        "label": "Accept", "action_id": -1, "response_value": 0
    })));
    let mut disabled = reply.clone();
    disabled["options"][1]["disabled"] = json!(true);
    assert_eq!(
        trade::inbox_reply_option_from(&disabled, 2, "reject", &context)
            .unwrap_err()
            .code,
        Code::PreconditionFailed
    );
    let mut responded = reply.clone();
    responded["responded"] = json!(true);
    assert_eq!(
        trade::inbox_reply_option_from(&responded, 2, "accept", &context)
            .unwrap_err()
            .code,
        Code::PreconditionFailed
    );
}

#[test]
fn trade_reply_with_options_marks_answerable_and_answered_replies() {
    let message = json!({"can_respond": true, "responded": false});
    let reply = trade::parse_trade_reply("title", Some("id"), None, &[], true);
    let options = vec![
        json!({"index": 0, "label": "View Offer", "action_id": 44, "disabled": false, "dispatchable": false, "simple": true, "needs_navigation": true, "needs_popup": false, "response_id": 0, "response_value": null}),
        json!({"index": 1, "label": "Reject", "action_id": -1, "disabled": false, "dispatchable": true, "simple": true, "needs_navigation": false, "needs_popup": false, "response_id": 0, "response_value": 5}),
        json!({"index": 2, "label": "Accept", "action_id": -1, "disabled": false, "dispatchable": true, "simple": true, "needs_navigation": false, "needs_popup": false, "response_id": 0, "response_value": 0}),
    ];
    let enriched = trade::trade_reply_with_options(reply.clone(), &message, options);
    assert_eq!(enriched["read_only"], json!(false));
    assert_eq!(enriched["options"].as_array().unwrap().len(), 3);
    assert!(
        enriched["next_step"]
            .as_str()
            .unwrap()
            .contains("action accept or reject")
    );

    let answered = json!({"can_respond": true, "responded": true});
    let done = trade::trade_reply_with_options(reply.clone(), &answered, vec![]);
    assert_eq!(done["read_only"], json!(true));
    assert!(
        done["next_step"]
            .as_str()
            .unwrap()
            .contains("already been answered")
    );

    let no_options = trade::trade_reply_with_options(reply, &message, vec![]);
    assert_eq!(no_options["read_only"], json!(true));
    assert!(
        no_options["next_step"]
            .as_str()
            .unwrap()
            .contains("no accept or reject")
    );
}

#[test]
fn verify_pending_offer_message_uses_a_present_message_in_a_partial_inbox() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    let present = Arc::new(AtomicBool::new(true));
    let srv_present = present.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        assert_eq!(request["op"], json!("inbox_list"));
        let message = if srv_present.load(Ordering::SeqCst) {
            json!({"index": 0, "id": "m:1", "title": "Toronto FC keen to trade with Houston", "body": "", "can_respond": true, "responded": false})
        } else {
            json!({"index": 5, "id": "m:2", "title": "Other", "body": "", "can_respond": true, "responded": false})
        };
        json!({
            "id": id_of(line),
            "ok": true,
            "result": {"partial": true, "messages": [message]},
        })
        .to_string()
    });
    let _env = BridgeEnv::set(server.addr());

    let (id, _) = trade::verify_pending_offer_message(0, Some("m:1")).unwrap();
    assert_eq!(id, "m:1");
    present.store(false, Ordering::SeqCst);
    assert_eq!(
        trade::verify_pending_offer_message(0, Some("m:1"))
            .unwrap_err()
            .code,
        Code::PreconditionFailed
    );
}

#[test]
fn trade_reply_answer_previews_without_responding_and_applies_via_inbox_option() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    let responded = Arc::new(AtomicBool::new(false));
    let responds = Arc::new(AtomicU32::new(0));
    let srv_responded = responded.clone();
    let srv_responds = responds.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "inbox_list" => json!({
                "partial": true,
                "messages": [{
                    "index": 2,
                    "id": "m:2",
                    "title": "Toronto FC keen to trade with Houston",
                    "body": "Toronto FC are interested in a trade with Houston involving Felipe Andrade.",
                    "can_respond": true,
                    "responded": srv_responded.load(Ordering::SeqCst),
                }]
            }),
            "inbox_options" => json!({
                "index": 2,
                "can_respond": true,
                "responded": false,
                "note": null,
                "options": [
                    {"index": 0, "label": "View Offer", "action_id": 44, "disabled": false, "dispatchable": false, "simple": true, "needs_navigation": true, "needs_popup": false, "response_id": 0, "response_value": null},
                    {"index": 1, "label": "Reject", "action_id": -1, "disabled": false, "dispatchable": true, "simple": true, "needs_navigation": false, "needs_popup": false, "response_id": 0, "response_value": 5},
                    {"index": 2, "label": "Accept", "action_id": -1, "disabled": false, "dispatchable": true, "simple": true, "needs_navigation": false, "needs_popup": false, "response_id": 0, "response_value": 0}
                ]
            }),
            "inbox_respond" => {
                assert_eq!(request["index"], json!(2));
                assert_eq!(request["option_index"], json!(1));
                assert_eq!(request["confirm"], json!(true));
                assert_eq!(request["accept_confirmation"], json!(true));
                srv_responds.fetch_add(1, Ordering::SeqCst);
                srv_responded.store(true, Ordering::SeqCst);
                json!({"dispatched": true, "responded": true, "verified": true})
            }
            other => panic!("unexpected op {other}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());

    let reply = json!({"kind": "trade_reply", "message_id": "m:2"});
    let preview = trade::answer_trade_reply(2, Some("m:2"), "reject", &reply, false).unwrap();
    assert_eq!(preview["dry_run"], json!(true));
    assert_eq!(preview["applied"], json!(false));
    assert_eq!(preview["option_label"], json!("Reject"));
    assert_eq!(preview["pressed"], Value::Null);
    assert_eq!(responds.load(Ordering::SeqCst), 0);
    crate::tools::assert_reply_declared("game_trade_offer", &preview);

    let applied = trade::answer_trade_reply(2, Some("m:2"), "reject", &reply, true).unwrap();
    assert_eq!(applied["applied"], json!(true));
    assert_eq!(applied["closed"], json!(true));
    assert_eq!(applied["action"], json!("reject"));
    assert_eq!(applied["option_label"], json!("Reject"));
    assert_eq!(applied["message"]["responded"], json!(true));
    assert_eq!(responds.load(Ordering::SeqCst), 1);
    crate::tools::assert_reply_declared("game_trade_offer", &applied);
}

#[test]
fn a_trade_reply_item_keeps_a_parenthesised_name() {
    let texts = [
        text(
            "t/0",
            Some("MSL"),
            "John (Jr)",
            &["ItemsTradedOut", "Row2", "Trade Details"],
        ),
        text(
            "t/1",
            Some("MSL"),
            "1st Round Pick (2027)",
            &["ItemsTradedOut", "Row2", "Trade Details"],
        ),
    ];
    let reply = trade::parse_trade_reply("title", None, None, &texts, true);
    assert_eq!(
        reply["traded_out"],
        json!([
            {"value": "John (Jr)", "kind": null},
            {"value": "1st Round Pick (2027)", "kind": null}
        ])
    );
}

#[test]
fn a_cash_offer_for_our_player_reads_as_an_incoming_transfer() {
    let action = ["TitleFrame", "StandardButton"];
    let texts = [
        text("c/0", Some("Name"), "Pat Onstad", &[]),
        text("c/1", Some("Job"), "Director de Futebol", &[]),
        text(
            "c/2",
            Some("text"),
            "Esta proposta é de 425m € garantidos.",
            &["NPCBubbleFrame"],
        ),
        text("c/3", Some("text"), "Aceitar Proposta", &action),
        text("c/4", Some("text"), "Adiar Proposta", &action),
        text("c/5", Some("text"), "Rejeitar Proposta", &action),
        text("c/6", Some("club-player-text"), "Stoke", &[]),
        text("c/7", Some("player-text"), "(Lawrence Ennali)", &[]),
        text(
            "c/8",
            Some("primary-text"),
            "Valor",
            &["primary-text-visible"],
        ),
        text("c/9", None, "325m €", &["combobox"]),
        text("c/10", Some("Text_TransferCostValue"), "325m €", &[]),
        text("c/11", Some("Text_TotalCostValue"), "500m €", &[]),
        text(
            "c/12",
            Some("text"),
            "Jogador de equipa que ainda pode melhorar.",
            &["comments-list"],
        ),
    ];
    let offer = trade::parse_incoming_transfer(&texts);
    assert_eq!(offer["kind"], json!("transfer"));
    assert_eq!(offer["club"], json!("Stoke"));
    assert_eq!(offer["player"], json!("Lawrence Ennali"));
    assert_eq!(
        offer["advice"],
        json!(["Esta proposta é de 425m € garantidos."])
    );
    assert_eq!(
        offer["terms"],
        json!([{"label": "Valor", "values": ["325m €"]}])
    );
    assert_eq!(
        offer["total_cost"],
        json!({"text": "500m €", "euros": 500_000})
    );
    assert_eq!(
        offer["notes"],
        json!(["Jogador de equipa que ainda pode melhorar."])
    );
}

#[test]
fn our_own_offer_card_is_not_an_incoming_offer() {
    let labels = |labels: &[&str]| {
        labels
            .iter()
            .map(|label| label.to_string())
            .collect::<Vec<_>>()
    };
    assert!(trade::is_incoming(&labels(&[
        "Aceitar Proposta",
        "Adiar Proposta",
        "Rejeitar Proposta"
    ])));
    assert!(!trade::is_incoming(&labels(&[
        "Apresentar Proposta",
        "Sugerir Termos",
        "Usar sugestão de Onstad"
    ])));
}

#[test]
fn an_edited_incoming_offer_reads_as_incoming_by_its_negotiate_action() {
    let labels =
        |all: &[&str]| -> Vec<String> { all.iter().map(|label| label.to_string()).collect() };
    // Live 2026-12-04: one edit swaps accept and reject for these, in Portuguese and English.
    assert!(trade::is_incoming(&labels(&[
        "Negociar Proposta",
        "Sugerir Termos",
        "Usar sugestão de Mário Branco"
    ])));
    assert!(trade::is_incoming(&labels(&[
        "Negotiate Offer",
        "Suggest Terms",
        "Use Mário Branco's Suggestion",
        "Reject Offer"
    ])));
}

#[test]
fn the_directors_suggestion_is_told_by_its_label_in_both_languages() {
    assert!(trade::is_suggestion("Usar sugestão de Mário Branco"));
    assert!(trade::is_suggestion("Use Mário Branco's Suggestion"));
    assert!(!trade::is_suggestion("Sugerir Termos"));
    assert!(!trade::is_suggestion("Suggest Terms"));
    assert!(!trade::is_suggestion("Aceitar Proposta"));
}

#[test]
fn a_counteroffer_needs_its_message_and_an_explicit_submit() {
    let request = trade::counter_request(&json!({"index": 1, "submit": false})).unwrap();
    assert_eq!(
        request,
        trade::CounterRequest {
            index: 1,
            submit: false,
            suggestion: false,
            fee: None
        }
    );
    assert!(trade::counter_request(&json!({"submit": true})).is_err());
    assert!(trade::counter_request(&json!({"index": 1})).is_err());
    assert!(
        trade::counter_request(
            &json!({"index": 1, "submit": true, "fee": 5, "use_suggestion": true})
        )
        .is_err()
    );
    assert!(trade::counter_request(&json!({"index": 1, "submit": true, "fee": -1})).is_err());
    let fee = trade::counter_request(&json!({"index": 0, "submit": true, "fee": 2000000})).unwrap();
    assert_eq!(fee.fee, Some(2_000_000));
}

#[test]
fn a_disabled_loan_button_is_refused_with_the_cards_reason() {
    let reason = "De momento não é possível fazer propostas de empréstimo. O Houston não pode receber jogadores por empréstimo fora do período de transferências.";
    let offer = json!({"player": "Harry Milne", "club": "Hearts", "considerations": [reason]});
    let mut button = text("c/9", Some(LOAN_BUTTON), "Proposta de empréstimo", &[]);
    assert!(loan_refused(&button, &offer).is_none());
    button.enabled = false;
    let error = loan_refused(&button, &offer).unwrap();
    assert_eq!(error.code, Code::PreconditionFailed);
    let details = error.details.as_deref().unwrap();
    assert_eq!(details["considerations"], json!([reason]));
    assert_eq!(details["player"], json!("Harry Milne"));
}

fn result(path: &str, id: u64, name: &str) -> Element {
    text(
        path,
        Some("primary-text"),
        &format!("<link=\"{id}\">{name}</link>"),
        &["PlayerResult"],
    )
}

#[test]
fn one_player_by_the_name_is_picked() {
    let found = vec![result("s/0", 7, "Erling Haaland")];
    assert!(matches!(
        pick_player(found, "Erling Haaland"),
        Pick::One(link) if link.path == "s/0"
    ));
    assert_eq!(pick_player(Vec::new(), "Erling Haaland"), Pick::None);
}

#[test]
fn two_links_to_one_player_are_one_player() {
    let found = vec![
        result("s/0", 7, "Erling Haaland"),
        result("s/3", 7, "E. Haaland"),
    ];
    assert!(matches!(pick_player(found, "E. Haaland"), Pick::One(_)));
}

#[test]
fn namesakes_are_never_guessed_between() {
    let found = vec![
        result("s/0", 11, "João Silva"),
        result("s/1", 12, "João Silva"),
    ];
    assert_eq!(
        pick_player(found, "João Silva"),
        Pick::Ambiguous(vec![("João Silva".into(), 11), ("João Silva".into(), 12)])
    );
    // In live FM 27, every GlobalSearchCard PlayerResult carries `<link="0">`: two distinct rows
    // with the same name must still be reported as ambiguous (#71).
    let link_zero = vec![
        result("s/0/name", 0, "Rui Silva"),
        result("s/1/name", 0, "Rui Silva"),
    ];
    assert_eq!(
        pick_player(link_zero, "Rui Silva"),
        Pick::Ambiguous(vec![("Rui Silva".into(), 0), ("Rui Silva".into(), 0)])
    );
    // An initial reads as several players: none is chosen.
    let found = vec![
        result("s/0", 11, "João Silva"),
        result("s/1", 13, "Jorge Silva"),
    ];
    assert!(matches!(pick_player(found, "J. Silva"), Pick::Ambiguous(seen) if seen.len() == 2));
}

#[test]
fn the_whole_name_wins_over_an_abbreviated_reading() {
    let found = vec![
        result("s/0", 13, "J. Silva"),
        result("s/1", 11, "Jorge Silva"),
    ];
    assert!(matches!(
        pick_player(found, "Jorge Silva"),
        Pick::One(link) if link.path == "s/1"
    ));
}

#[test]
fn offer_terms_requests_read_fees_and_clauses() {
    use offer_terms::{Section, TermRequest, parse_requests};
    let requests = parse_requests(
        &json!({
            "fees": [{"type": " Prestações (a cada 12 meses) ", "amount": 6_000_000, "option": 2}],
            "clauses": [
                {"type": "Percentagem do lucro de venda futura", "options": [1, null]},
                {"type": "Preço de recompra", "amount": 90_000_000}
            ]
        }),
        &Section::TRANSFER,
    );
    let requests = requests.unwrap();
    assert_eq!(
        requests,
        vec![
            TermRequest {
                section: Section::Fees,
                kind: "Prestações (a cada 12 meses)".into(),
                choice: None,
                amount: Some(6_000_000),
                options: vec![Some(2)],
                remove: false,
            },
            TermRequest {
                section: Section::Clauses,
                kind: "Percentagem do lucro de venda futura".into(),
                choice: None,
                amount: None,
                options: vec![Some(1), None],
                remove: false,
            },
            TermRequest {
                section: Section::Clauses,
                kind: "Preço de recompra".into(),
                choice: None,
                amount: Some(90_000_000),
                options: Vec::new(),
                remove: false,
            },
        ]
    );
    assert!(
        parse_requests(&json!({}), &Section::TRANSFER)
            .unwrap()
            .is_empty()
    );
    assert!(
        parse_requests(&json!({"fees": null}), &Section::TRANSFER)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn offer_terms_requests_refuse_what_cannot_be_set() {
    use offer_terms::{Section, parse_requests};
    for bad in [
        json!({"fees": {"type": "x"}}),
        json!({"fees": [{"amount": 1}]}),
        json!({"fees": [{"type": "  "}]}),
        json!({"fees": [{"type": "A"}, {"type": " a "}]}),
        json!({"fees": [{"type": "A", "amount": -1}]}),
        json!({"fees": [{"type": "A", "amount": 1.5}]}),
        json!({"fees": [{"type": "A", "option": 1, "options": [1]}]}),
        json!({"fees": [{"type": "A", "option": -1}]}),
        json!({"clauses": [{"type": "A", "options": 1}]}),
        json!({"clauses": [{"type": "A", "options": ["1"]}]}),
    ] {
        let error = parse_requests(&bad, &Section::TRANSFER).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument, "{bad}");
    }
    // The same type may sit in both sections; each section keeps its own rows.
    assert_eq!(
        parse_requests(
            &json!({"fees": [{"type": "A"}], "clauses": [{"type": "A"}]}),
            &Section::TRANSFER
        )
        .unwrap()
        .len(),
        2
    );
}

#[test]
fn offer_terms_type_position_ignores_case_and_space() {
    let types = vec![
        "Preço de recompra".to_string(),
        "Vender jogador primeiro".to_string(),
    ];
    assert_eq!(
        offer_terms::type_position(&types, " vender JOGADOR primeiro "),
        Some(1)
    );
    assert_eq!(offer_terms::type_position(&types, "Marcar Amigável"), None);
}

#[test]
fn offer_terms_row_reads_type_chosen_options_and_amount() {
    let mut amount = text("r/2", None, "6M €", &["frames-contract-terms"]);
    amount.classes = vec!["si-combobox__preview-element".into()];
    let row = vec![
        text(
            "r/0",
            Some("primary-text"),
            "Prestações (a cada 12 meses)",
            &["primary-text-visible", "frames-contract-terms"],
        ),
        text(
            "r/1",
            Some("fixed-text"),
            "3 prestações (2M € cada)",
            &["value-list-visible", "frames-contract-terms"],
        ),
        amount,
        // A primary text outside the type frame and a fixed text outside an option frame
        // are not the row's.
        text(
            "r/3",
            Some("primary-text"),
            "Moreirense",
            &["frames-contract-terms"],
        ),
        text(
            "r/4",
            Some("fixed-text"),
            "Extra",
            &["frames-contract-terms"],
        ),
        text(
            "r/5",
            Some("fixed-text"),
            "20 jogos",
            &["secondary-value-list-visible", "frames-contract-terms"],
        ),
    ];
    assert_eq!(
        offer_terms::parse_row(&row),
        json!({
            "type": "Prestações (a cada 12 meses)",
            "chosen": ["3 prestações (2M € cada)", "20 jogos"],
            "amount": {"euros": 6_000_000, "text": "6M €"}
        })
    );
    assert_eq!(
        offer_terms::parse_row(&[]),
        json!({"type": null, "chosen": [], "amount": null})
    );
}

#[test]
fn offer_terms_loan_requests_read_terms_clauses_and_removals() {
    use offer_terms::{Section, TermRequest, parse_requests};
    let requests = parse_requests(
        &json!({
            "loan_terms": [{"type": "Taxa mensal por utilização", "amount": 20_000}],
            "clauses": [{"type": "Tempo de jogo acordado", "option": 3}],
            "loan_options": [{"type": "Pode disputar jogos da taça", "remove": true}]
        }),
        &Section::LOAN,
    )
    .unwrap();
    assert_eq!(
        requests,
        vec![
            TermRequest {
                section: Section::LoanTerms,
                kind: "Taxa mensal por utilização".into(),
                choice: None,
                amount: Some(20_000),
                options: Vec::new(),
                remove: false,
            },
            TermRequest {
                section: Section::LoanClauses,
                kind: "Tempo de jogo acordado".into(),
                choice: None,
                amount: None,
                options: vec![Some(3)],
                remove: false,
            },
            TermRequest {
                section: Section::LoanOptions,
                kind: "Pode disputar jogos da taça".into(),
                choice: None,
                amount: None,
                options: Vec::new(),
                remove: true,
            },
        ]
    );
    // Distinct submenu choices on the same clause type are allowed; duplicate choice is refused.
    let choices = parse_requests(
        &json!({
            "clauses": [
                {"type": "Bónus de Prémios", "choice": " Bota de Ouro ", "amount": 50_000},
                {"type": "Bónus de Prémios", "choice": "Fair Play", "amount": 25_000}
            ]
        }),
        &Section::LOAN,
    )
    .unwrap();
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[0].choice.as_deref(), Some("Bota de Ouro"));
    assert_eq!(choices[1].choice.as_deref(), Some("Fair Play"));
    for bad in [
        // A loan's own terms are always on the card: they are set, never removed.
        json!({"loan_terms": [{"type": "Duração", "remove": true}]}),
        json!({"loan_terms": [{"type": "Duração", "choice": "x"}]}),
        json!({"loan_options": [{"type": "A", "remove": true, "option": 1}]}),
        json!({"clauses": [{"type": "A", "remove": true, "choice": "x"}]}),
        json!({"clauses": [{"type": "A", "choice": "   "}]}),
        json!({"clauses": [{"type": "A", "choice": "X"}, {"type": "a", "choice": " x "}]}),
        json!({"clauses": [{"type": "A", "remove": "yes"}]}),
    ] {
        let error = parse_requests(&bad, &Section::LOAN).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument, "{bad}");
    }
    // Removing is a loan's: a transfer's terms go back with Undo.
    let error = parse_requests(
        &json!({"clauses": [{"type": "A", "remove": true}]}),
        &Section::TRANSFER,
    )
    .unwrap_err();
    assert_eq!(error.code, Code::InvalidArgument);
}

#[test]
fn an_offer_refuses_the_other_kinds_terms_before_touching_the_game() {
    let error = transfer_offer(&json!({
        "name": "Salis Abdul Samed",
        "kind": "loan",
        "fees": [{"type": "Prestações", "amount": 1_000_000}]
    }))
    .unwrap_err();
    assert_eq!(error.code, Code::InvalidArgument);
    assert!(
        error
            .message
            .contains("fees is set on a transfer offer only")
    );
    for key in ["loan_terms", "loan_options"] {
        let error = transfer_offer(&json!({
            "name": "Salis Abdul Samed",
            key: [{"type": "Duração"}]
        }))
        .unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        assert!(error.message.contains("on a loan offer only"), "{key}");
    }
}

#[test]
fn offer_terms_a_card_is_editable_while_either_add_menu_lists_a_type() {
    let open = json!({"fees": ["Prestações"], "clauses": []});
    assert!(offer_terms::editable(&open));
    let clauses_only = json!({"fees": [], "clauses": ["Vender jogador primeiro"]});
    assert!(offer_terms::editable(&clauses_only));
    let locked = json!({"fees": [], "clauses": []});
    assert!(!offer_terms::editable(&locked));
    assert!(!offer_terms::editable(&json!({})));
}

fn control(path: &str, name: &str, shown: bool, enabled: bool) -> Element {
    let mut element = text(path, Some(name), "", &[]);
    element.text = None;
    element.shown = shown;
    element.enabled = enabled;
    element
}

#[test]
fn contract_terms_edits_run_adds_then_sets_then_removals() {
    let edits = contract_terms::parse_edits(&json!({
        "remove_terms": ["Bónus por Presença"],
        "set_terms": [{"term": "Duração do contrato", "option": 2}, {"term": "Ordenado", "amount": 80_000}],
        "clauses": [{"type": "Cláusula de Rescisão", "amount": 50_000_000}],
        "bonuses": [{"type": "Bónus por Golo marcado"}],
    }))
    .unwrap();
    use contract_terms::{AddMenu, Edit, RowRef, TermValue};
    assert_eq!(
        edits,
        vec![
            Edit::Add {
                menu: AddMenu::Bonuses,
                kind: "Bónus por Golo marcado".into(),
                choice: None,
                further: vec![],
                value: None
            },
            Edit::Add {
                menu: AddMenu::Clauses,
                kind: "Cláusula de Rescisão".into(),
                choice: None,
                further: vec![],
                value: Some(TermValue::Amount(50_000_000))
            },
            Edit::Set {
                target: RowRef {
                    term: Some("Duração do contrato".into()),
                    index: None,
                    occurrence: None,
                },
                value: TermValue::Option(2)
            },
            Edit::Set {
                target: RowRef {
                    term: Some("Ordenado".into()),
                    index: None,
                    occurrence: None,
                },
                value: TermValue::Amount(80_000)
            },
            Edit::Remove {
                target: RowRef {
                    term: Some("Bónus por Presença".into()),
                    index: None,
                    occurrence: None,
                }
            },
        ]
    );
    assert!(contract_terms::parse_edits(&json!({})).unwrap().is_empty());
    assert_eq!(
        contract_terms::parse_edits(&json!({"promises": [{"type": "Será nomeado(a) capitã(ã)"}]}))
            .unwrap(),
        vec![Edit::Add {
            menu: AddMenu::Promises,
            kind: "Será nomeado(a) capitã(ã)".into(),
            choice: None,
            further: vec![],
            value: None
        }]
    );
}

#[test]
fn contract_terms_edits_read_a_choice_for_a_type_with_a_submenu() {
    use contract_terms::{AddMenu, Edit};
    let edits = contract_terms::parse_edits(&json!({"bonuses": [
        {"type": "Bónus de Prémios", "choice": " Fair Play ", "amount": 97000},
        {"type": "Bónus de Prémios", "choice": "Outro"},
    ]}))
    .unwrap();
    assert!(matches!(
        &edits[0],
        Edit::Add { menu: AddMenu::Bonuses, choice: Some(choice), .. } if choice == "Fair Play"
    ));
    // The same type with another choice is a second row, not a repeat.
    assert_eq!(edits.len(), 2);
    assert!(
        contract_terms::parse_edits(&json!({"bonuses": [
            {"type": "Bónus de Prémios", "choice": "Fair Play"},
            {"type": "Bónus de Prémios", "choice": "fair play"},
        ]}))
        .is_err()
    );
    assert!(
        contract_terms::parse_edits(
            &json!({"bonuses": [{"type": "Bónus de Prémios", "choice": 4}]})
        )
        .is_err()
    );
    assert!(
        contract_terms::parse_edits(
            &json!({"bonuses": [{"type": "Bónus de Prémios", "choice": " "}]})
        )
        .is_err()
    );
}

#[test]
fn contract_terms_edits_refuse_a_bad_shape() {
    let refused = |arguments: serde_json::Value| contract_terms::parse_edits(&arguments).is_err();
    // A term named twice, even across inputs.
    assert!(refused(json!({
        "bonuses": [{"type": "Bónus por Golo marcado"}],
        "remove_terms": ["bónus por golo marcado"],
    })));
    // A set with no value, or with both.
    assert!(refused(json!({"set_terms": [{"term": "Ordenado"}]})));
    assert!(refused(
        json!({"set_terms": [{"term": "Ordenado", "amount": 1, "option": 0}]})
    ));
    assert!(refused(
        json!({"set_terms": [{"term": "Ordenado", "amount": -5}]})
    ));
    assert!(refused(json!({"bonuses": [{"amount": 5}]})));
    assert!(refused(json!({"remove_terms": "Ordenado"})));
    assert!(refused(json!({"remove_terms": [""]})));
    assert!(refused(json!({"remove_terms": [{"occurrence": 0}]})));
    assert!(refused(
        json!({"set_terms": [{"occurrence": 1, "amount": 500}]})
    ));
}

#[test]
fn contract_terms_parse_edits_supports_duplicate_row_indices_and_occurrences() {
    use contract_terms::{Edit, RowRef, TermValue};
    let edits = contract_terms::parse_edits(&json!({
        "set_terms": [
            {"term": "Salário após alcançar os jogos da liga de clube", "occurrence": 0, "option": 1},
            {"index": 7, "amount": 5000}
        ],
        "remove_terms": [
            {"term": "Salário após alcançar os jogos da liga de clube", "occurrence": 1},
            9
        ]
    }))
    .unwrap();
    assert_eq!(
        edits,
        vec![
            Edit::Set {
                target: RowRef {
                    term: Some("Salário após alcançar os jogos da liga de clube".into()),
                    index: None,
                    occurrence: Some(0),
                },
                value: TermValue::Option(1),
            },
            Edit::Set {
                target: RowRef {
                    term: None,
                    index: Some(7),
                    occurrence: None,
                },
                value: TermValue::Amount(5000),
            },
            Edit::Remove {
                target: RowRef {
                    term: Some("Salário após alcançar os jogos da liga de clube".into()),
                    index: None,
                    occurrence: Some(1),
                },
            },
            Edit::Remove {
                target: RowRef {
                    term: None,
                    index: Some(9),
                    occurrence: None,
                },
            },
        ]
    );
    // Same duplicate label with same occurrence is still refused.
    assert!(
        contract_terms::parse_edits(&json!({
            "remove_terms": [
                {"term": "Salário após alcançar os jogos da liga de clube", "occurrence": 1},
                {"term": "Salário após alcançar os jogos da liga de clube", "occurrence": 1}
            ]
        }))
        .is_err()
    );
}

#[test]
fn parse_card_reports_action_states_can_propose_and_capped_terms() {
    let mut disabled_propose = text(
        "0/1/0",
        Some("text"),
        "Sugerir Termos",
        &["StandardButton", "TitleFrame"],
    );
    disabled_propose.enabled = false;
    let enabled_cancel = text(
        "0/1/1",
        Some("text"),
        "Cancelar negociações",
        &["StandardButton", "TitleFrame"],
    );
    let card = parse_card(&[disabled_propose, enabled_cancel]);
    assert_eq!(card["can_propose"], json!(false));
    assert_eq!(
        card["action_states"],
        json!([
            {"label": "Sugerir Termos", "enabled": false},
            {"label": "Cancelar negociações", "enabled": true}
        ])
    );

    let rows = json!([
        {"index": 0, "occurrence": 0, "term": "Ordenado", "value": "15 250 € p/s", "removable": false, "notes": ["Excede o máximo autorizado pela direcção"]},
        {"index": 6, "occurrence": 0, "term": "Salário após alcançar os jogos da liga de clube", "value": "20 jogos", "removable": true, "notes": []},
        {"index": 7, "occurrence": 1, "term": "Salário após alcançar os jogos da liga de clube", "value": "25 jogos", "removable": true, "notes": ["Excederia vencimento máximo permitido"]}
    ]);
    let capped = capped_term_rows(Some(&rows));
    assert_eq!(capped.len(), 2);
    assert_eq!(capped[0]["index"], json!(0));
    assert_eq!(capped[1]["index"], json!(7));
    assert_eq!(capped[1]["occurrence"], json!(1));
}

#[test]
fn contract_terms_a_row_is_what_a_label_shares_with_its_nearest_delete_button() {
    // Two main rows (the delete button sits beside the label frame) and two add-on rows.
    let labels = vec![
        text(
            "c/3/0/0/0/0/0/0/0/4/0/0",
            Some("primary-text"),
            "Ordenado",
            &["wage-term"],
        ),
        text(
            "c/7/0/0/0/0/0/0/0/3/0/0",
            Some("primary-text"),
            "Duração do contrato",
            &["contract-length-term"],
        ),
        text(
            "c/9/v/0/0/0/0/0/1/0/0/0",
            Some("primary-text"),
            "Bónus por Presença",
            &["add-on-list"],
        ),
        text(
            "c/9/v/1/0/0/0/0/1/0/0/0",
            Some("primary-text"),
            "Aumento Salarial Anual",
            &["add-on-list"],
        ),
        // A label with no delete button of its own shares only the card with the others.
        text("c/12/0/0", Some("primary-text"), "Benfica", &["ClubLink"]),
    ];
    let deletes = vec![
        control(
            "c/3/0/0/0/0/0/3/0",
            "buttons-controls-pc-default",
            false,
            true,
        ),
        control(
            "c/7/0/0/0/0/0/3/0",
            "buttons-controls-pc-default",
            false,
            true,
        ),
        control(
            "c/9/v/0/0/0/0/0/2/0/0",
            "buttons-controls-pc-default",
            true,
            true,
        ),
        control(
            "c/9/v/1/0/0/0/0/2/0/0",
            "buttons-controls-pc-default",
            true,
            true,
        ),
    ];
    assert_eq!(
        contract_terms::row_paths(&labels, &deletes),
        vec![
            (0, "c/3/0/0/0/0/0".to_string()),
            (1, "c/7/0/0/0/0/0".to_string()),
            (2, "c/9/v/0/0/0/0/0".to_string()),
            (3, "c/9/v/1/0/0/0/0".to_string()),
        ]
    );
}

#[test]
fn contract_terms_a_row_reads_its_amount_or_choice_and_whether_it_goes() {
    let mut preview = text("r/1/2/0/0", None, "37,5m\u{a0}€", &[]);
    preview.classes = vec!["si-combobox__preview-element".into()];
    let amount = contract_terms::Row {
        path: "r".into(),
        label: "Bónus por Golo marcado".into(),
        section: "add_on",
        elements: vec![
            text(
                "r/1/0/0",
                Some("primary-text"),
                "Bónus por Golo marcado",
                &[],
            ),
            preview,
            text("r/1/2/1/0", None, "-", &[]),
            text("r/1/2/1/1", None, "+", &[]),
            control("r/2/0/0", "buttons-controls-pc-default", true, true),
        ],
    };
    assert_eq!(
        amount.reading(),
        json!({"term": "Bónus por Golo marcado", "section": "add_on", "value": "37,5m\u{a0}€",
               "euros": 37_500, "choice": false, "removable": true, "notes": []})
    );
    let choice = contract_terms::Row {
        path: "q".into(),
        label: "Duração do contrato".into(),
        section: "main",
        elements: vec![
            text(
                "q/0/3/0/0",
                Some("primary-text"),
                "Duração do contrato",
                &[],
            ),
            control("q/1/0/0/0", "inputs-combobox-default-default", true, true),
            text(
                "q/1/0/0/0/0/1",
                Some("text"),
                "2 anos (Dez 2029 - Jun 2031)",
                &[],
            ),
            text(
                "q/2/0/0",
                Some("dateNotSelectedText"),
                "Sem Prazo de Expiração",
                &[],
            ),
            control("q/3/0", "buttons-controls-pc-default", false, true),
        ],
    };
    assert_eq!(
        choice.reading(),
        json!({"term": "Duração do contrato", "section": "main", "value": "2 anos (Dez 2029 - Jun 2031)",
               "euros": null, "choice": true, "removable": false, "notes": ["Sem Prazo de Expiração"]})
    );
}

#[test]
fn contract_terms_an_added_row_is_the_label_that_gained_a_row() {
    let before = vec![("Bónus por Presença".to_string(), 1)];
    let after = vec![
        ("Bónus por Presença".to_string(), 1),
        ("Bónus por Golo marcado".to_string(), 1),
    ];
    assert_eq!(
        contract_terms::new_labels(&before, &after),
        vec!["Bónus por Golo marcado".to_string()]
    );
    assert!(contract_terms::new_labels(&after, &after).is_empty());
    let twice = vec![("Bónus por Presença".to_string(), 2)];
    assert_eq!(
        contract_terms::new_labels(&before, &twice),
        vec!["Bónus por Presença".to_string()]
    );
}

#[test]
fn a_disabled_sign_says_nothing_was_sent_and_keeps_the_edits() {
    let reply = json!({"wage": {"euros": 3000}, "terms_set": [{"term": "Ordenado"}]});
    let disabled = ToolError::new(
        Code::BackendError,
        Backend::GameBridge,
        "InvalidOperationException: the button is disabled",
        "Call game_state to see where the game is, then retry.",
    );
    let error = disabled_sign(disabled, Some("Sugerir Termos"), &reply);
    assert_eq!(error.code, Code::PreconditionFailed);
    assert!(
        error
            .message
            .contains("\"Sugerir Termos\" action is disabled")
    );
    assert_eq!(
        error.details.as_deref().unwrap()["wage"]["euros"],
        json!(3000)
    );
    let other = ToolError::new(Code::BackendError, Backend::GameBridge, "timeout", "retry");
    assert_eq!(disabled_sign(other, None, &reply).message, "timeout");
}

#[test]
fn an_open_offer_card_is_matched_to_its_message_by_player_and_club() {
    let message = |id: &str, body: &str, responded: bool| {
        json!({"id": id, "title": "Santa Clara make loan approach for Afonso Ferreirinha",
            "body": body, "responded": responded})
    };
    let pending = message(
        "1970170212:639835",
        "Santa Clara have made an offer to loan Benfica's Afonso Ferreirinha.",
        false,
    );
    assert!(trade::message_names_offer(
        &pending,
        "Afonso Ferreirinha",
        "Santa Clara"
    ));
    // Another club bidding for the same player.
    assert!(!trade::message_names_offer(
        &pending,
        "Afonso Ferreirinha",
        "Torreense"
    ));
    assert!(!trade::message_names_offer(
        &pending,
        "João Silva",
        "Santa Clara"
    ));
    let answered = message(
        "1970170212:639835",
        "Benfica have decided to negotiate.",
        true,
    );
    assert!(!trade::message_names_offer(
        &answered,
        "Afonso Ferreirinha",
        "Santa Clara"
    ));
    let no_id = message("", "Santa Clara have made an offer.", false);
    assert!(!trade::message_names_offer(
        &no_id,
        "Afonso Ferreirinha",
        "Santa Clara"
    ));
    assert!(!trade::message_names_offer(&pending, "", ""));
}

#[test]
fn player_database_opens_by_select_subtab_event() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    let mut db_open = false;
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "ui_find" if request["name"] == "NationalPoolButton" => json!({"matches":[]}),
            "game_state" => {
                let mut panels = vec![RECRUITMENT];
                if db_open {
                    panels.push(PLAYER_DATABASE);
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "open_tab" => {
                assert_eq!(request["panel"], json!(RECRUITMENT));
                json!({"dispatched": true})
            }
            "open_bound_secondary_tab" => {
                assert_eq!(request["panel"], json!(PLAYER_DATABASE));
                assert_eq!(
                    request["asset_guid"],
                    json!("bfe5117deac3c454f8970018733ac664")
                );
                db_open = true;
                json!({"dispatched": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    open_player_database().unwrap();
}

#[test]
fn player_database_falls_back_to_label_id_on_older_bridges() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    labels::testing::set(&[]);
    labels::testing::translate("base de dados de jogadores", "Spielerdatenbank");
    let mut db_open = false;
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let op = request["op"].as_str().unwrap();
        if op == "open_bound_secondary_tab" {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'open_bound_secondary_tab'"
            })
            .to_string();
        }
        let result = match op {
            "game_state" => {
                let mut panels = vec![RECRUITMENT];
                if db_open {
                    panels.push(PLAYER_DATABASE);
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "open_tab" => json!({"dispatched": true}),
            "ui_find" => match request["name"].as_str() {
                Some("NationalPoolButton") => json!({"matches":[]}),
                Some(SCOUT_BLOCK) => json!({"matches": [
                    {"path": "0/5/block", "name": SCOUT_BLOCK, "shown": true, "enabled": true}
                ]}),
                None => json!({"matches": [
                    {"path": "0/3/db", "type": "SIText", "text": "Spielerdatenbank", "shown": true, "enabled": true, "ancestors": [SECONDARY_TABS]}
                ]}),
                other => panic!("unexpected ui_find name {other:?}"),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/3/db"));
                db_open = true;
                json!({"pressed": true})
            }
            _ => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let outcome = open_player_database();
    labels::testing::set(&[]);
    outcome.unwrap();
}

#[test]
fn transfer_status_opens_by_select_subtab_event_from_player_report() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    let mut status_open = false;
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec![PLAYER_REPORT];
                if status_open {
                    panels.push("TransferStatus");
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "open_bound_secondary_tab" => {
                assert_eq!(request["panel"], json!("TransferStatus"));
                assert_eq!(
                    request["asset_guid"],
                    json!("4e92c72ee28a583469674458c2a78141")
                );
                status_open = true;
                json!({"dispatched": true})
            }
            "ui_find" => match request["name"].as_str() {
                Some(TITLE_PLAYER_NAME) => json!({"matches": [
                    {"path": "0/3/name", "name": TITLE_PLAYER_NAME, "text": "Heorhii Sudakov", "shown": true, "enabled": true}
                ]}),
                Some("TransferStatus") => json!({"matches": [
                    {"path": "0/8/0", "name": "TransferStatus", "type": "Panel", "shown": status_open, "enabled": true}
                ]}),
                Some("transfer-status-tab") => json!({"matches": [
                    {"path": "0/8/0/tab", "name": "transfer-status-tab", "shown": status_open, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    assert_eq!(selling::open_status("Heorhii Sudakov").unwrap(), "0/8/0");
}

#[test]
fn transfer_status_dispatches_when_hidden_behind_same_players_report() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    // PlayerReport is already on Heorhii Sudakov while TransferStatus remains in open_panels
    // behind it (not visibly in front).
    let dispatched = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&dispatched);
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let in_front = seen.load(Ordering::SeqCst);
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                json!({"phase": "in_game", "open_panels": [PLAYER_REPORT, "TransferStatus"]})
            }
            "open_bound_secondary_tab" => {
                assert_eq!(request["panel"], json!("TransferStatus"));
                seen.store(true, Ordering::SeqCst);
                json!({"dispatched": true})
            }
            "ui_find" => match request["name"].as_str() {
                Some(TITLE_PLAYER_NAME) => json!({"matches": [
                    {"path": "0/3/name", "name": TITLE_PLAYER_NAME, "text": "Heorhii Sudakov", "shown": true, "enabled": true}
                ]}),
                Some("TransferStatus") => json!({"matches": [
                    {"path": "0/8/0", "name": "TransferStatus", "type": "Panel", "shown": in_front, "enabled": true}
                ]}),
                Some("transfer-status-tab") => json!({"matches": [
                    {"path": "0/8/0/tab", "name": "transfer-status-tab", "shown": in_front, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    assert_eq!(selling::open_status("Heorhii Sudakov").unwrap(), "0/8/0");
    assert!(dispatched.load(Ordering::SeqCst));
}

#[test]
fn transfer_status_rebinds_when_open_for_another_player() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    // TransferStatus is open for Vangelis Pavlidis; asking for Heorhii Sudakov looks in
    // SquadScreen first (#71), opens Sudakov's PlayerReport (hiding TransferStatus), and
    // dispatches open_bound_secondary_tab to rebind it.
    let mut current_player = "Vangelis Pavlidis";
    let mut status_in_front = true;
    let mut squad_open = false;
    let dispatched = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&dispatched);
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec![PLAYER_REPORT, "TransferStatus"];
                if squad_open {
                    panels.push(SQUAD_SCREEN);
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "open_tab" => {
                assert_eq!(request["panel"], json!(SQUAD_SCREEN));
                squad_open = true;
                json!({"opened": true})
            }
            "open_bound_secondary_tab" => {
                assert_eq!(request["panel"], json!("TransferStatus"));
                seen.store(true, Ordering::SeqCst);
                status_in_front = true;
                json!({"dispatched": true})
            }
            "ui_find" => match request["name"].as_str() {
                Some(TITLE_PLAYER_NAME) => json!({"matches": [
                    {"path": "0/3/name", "name": TITLE_PLAYER_NAME, "text": current_player, "shown": true, "enabled": true}
                ]}),
                Some("TransferStatus") => json!({"matches": [
                    {"path": "0/8/0", "name": "TransferStatus", "type": "Panel", "shown": status_in_front, "enabled": true}
                ]}),
                Some("transfer-status-tab") => json!({"matches": [
                    {"path": "0/8/0/tab", "name": "transfer-status-tab", "shown": status_in_front, "enabled": true}
                ]}),
                Some(TERM_LABEL) => json!({"matches": [
                    {"path": "0/5/link", "name": TERM_LABEL, "type": "SIText", "text": "<link=\"71108249\">Heorhii Sudakov</link>", "shown": true, "enabled": true, "ancestors": [PLAYER_NAME_CELL]}
                ]}),
                _ => json!({"matches": []}),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/5/link"));
                current_player = "Heorhii Sudakov";
                status_in_front = false;
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    assert_eq!(selling::open_status("Heorhii Sudakov").unwrap(), "0/8/0");
    assert!(dispatched.load(Ordering::SeqCst));
}

#[test]
fn transfer_status_falls_back_to_transfer_menu_on_older_bridges() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    labels::testing::set(&[]);
    labels::testing::translate("transferência", "Transfers");
    let mut menu_open = false;
    let mut status_open = false;
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let op = request["op"].as_str().unwrap();
        if op == "open_bound_secondary_tab" {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'open_bound_secondary_tab'"
            })
            .to_string();
        }
        let result = match op {
            "game_state" => {
                let mut panels = vec![PLAYER_REPORT];
                if status_open {
                    panels.push("TransferStatus");
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(TITLE_PLAYER_NAME), _) => json!({"matches": [
                    {"path": "0/3/name", "name": TITLE_PLAYER_NAME, "text": "Heorhii Sudakov", "shown": true, "enabled": true}
                ]}),
                (None, None) => json!({"matches": [
                    {"path": "0/3/tr", "type": "SIText", "text": "Transfers", "shown": true, "enabled": true, "ancestors": [SECONDARY_TABS]}
                ]}),
                (Some(MENU), _) => json!({"matches": if menu_open {
                    vec![json!({"path": "0/19", "name": MENU, "shown": true, "enabled": true})]
                } else {
                    vec![]
                }}),
                (Some("NavEntry"), Some("0/19")) => json!({"matches": [
                    {"path": "0/19/nav", "name": "NavEntry", "shown": true, "enabled": true}
                ]}),
                (Some("TransferStatus"), _) => json!({"matches": [
                    {"path": "0/8/0", "name": "TransferStatus", "type": "Panel", "shown": status_open, "enabled": true}
                ]}),
                (Some("transfer-status-tab"), Some("0/8/0")) => json!({"matches": [
                    {"path": "0/8/0/tab", "name": "transfer-status-tab", "shown": status_open, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            "ui_press" => {
                match request["path"].as_str() {
                    Some("0/3/tr") => menu_open = true,
                    Some("0/19/nav") => status_open = true,
                    other => panic!("unexpected press {other:?}"),
                }
                json!({"pressed": true})
            }
            _ => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let outcome = selling::open_status("Heorhii Sudakov");
    labels::testing::set(&[]);
    assert_eq!(outcome.unwrap(), "0/8/0");
}

#[test]
fn transfer_status_falls_back_when_event_not_dispatched() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    labels::testing::set(&[]);
    labels::testing::translate("transferência", "Transfers");
    let mut menu_open = false;
    let mut status_open = false;
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "open_bound_secondary_tab" => json!({"dispatched": false}),
            "game_state" => {
                let mut panels = vec![PLAYER_REPORT];
                if status_open {
                    panels.push("TransferStatus");
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(TITLE_PLAYER_NAME), _) => json!({"matches": [
                    {"path": "0/3/name", "name": TITLE_PLAYER_NAME, "text": "Heorhii Sudakov", "shown": true, "enabled": true}
                ]}),
                (None, None) => json!({"matches": [
                    {"path": "0/3/tr", "type": "SIText", "text": "Transfers", "shown": true, "enabled": true, "ancestors": [SECONDARY_TABS]}
                ]}),
                (Some(MENU), _) => json!({"matches": if menu_open {
                    vec![json!({"path": "0/19", "name": MENU, "shown": true, "enabled": true})]
                } else {
                    vec![]
                }}),
                (Some("NavEntry"), Some("0/19")) => json!({"matches": [
                    {"path": "0/19/nav", "name": "NavEntry", "shown": true, "enabled": true}
                ]}),
                (Some("TransferStatus"), _) => json!({"matches": [
                    {"path": "0/8/0", "name": "TransferStatus", "type": "Panel", "shown": status_open, "enabled": true}
                ]}),
                (Some("transfer-status-tab"), Some("0/8/0")) => json!({"matches": [
                    {"path": "0/8/0/tab", "name": "transfer-status-tab", "shown": status_open, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            "ui_press" => {
                match request["path"].as_str() {
                    Some("0/3/tr") => menu_open = true,
                    Some("0/19/nav") => status_open = true,
                    other => panic!("unexpected press {other:?}"),
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let outcome = selling::open_status("Heorhii Sudakov");
    labels::testing::set(&[]);
    assert_eq!(outcome.unwrap(), "0/8/0");
}

#[test]
fn contract_renewal_resolves_contract_tab_via_label_id() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    labels::testing::set(&[]);
    labels::testing::translate("contrato", "Vertrag");
    let mut menu_open = false;
    let mut contract_open = false;
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec![PLAYER_REPORT];
                if contract_open {
                    panels.push(CONTRACT_TOOL);
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(TITLE_PLAYER_NAME), _) => json!({"matches": [
                    {"path": "0/3/name", "name": TITLE_PLAYER_NAME, "text": "Heorhii Sudakov", "shown": true, "enabled": true}
                ]}),
                (None, None) => json!({"matches": [
                    {"path": "0/3/ct", "type": "SIText", "text": "Vertrag", "shown": true, "enabled": true, "ancestors": [SECONDARY_TABS]}
                ]}),
                (Some(MENU), _) => json!({"matches": if menu_open {
                    vec![json!({"path": "0/19", "name": MENU, "shown": true, "enabled": true})]
                } else {
                    vec![]
                }}),
                (None, Some("0/19")) => json!({"matches": [
                    {"path": "0/19/entry", "type": "SIText", "text": "Vertragsverhandlungen aufnehmen", "shown": true, "enabled": true, "ancestors": [MENU_ACTION]}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            "ui_press" => {
                match request["path"].as_str() {
                    Some("0/3/ct") => menu_open = true,
                    Some("0/19/entry") => contract_open = true,
                    other => panic!("unexpected press {other:?}"),
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let outcome = open_contract_renewal("Heorhii Sudakov", Some("Vertragsverhandlungen aufnehmen"));
    labels::testing::set(&[]);
    let (entry, dialog) = outcome.unwrap();
    assert_eq!(entry, "Vertragsverhandlungen aufnehmen");
    assert!(dialog.is_none());
}

#[test]
fn trade_offer_with_index_reuses_matching_open_card_for_read_and_reject() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let open = Arc::new(AtomicBool::new(true));
    let open_srv = open.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let panels = if open_srv.load(Ordering::SeqCst) {
                    vec![OFFER_TOOL]
                } else {
                    vec!["PortalScreen"]
                };
                json!({"phase": "in_game", "open_panels": panels})
            }
            "inbox_list" => json!({
                "messages": [{
                    "index": 0,
                    "id": "1970170212:639835",
                    "title": "Stoke make offer for Lawrence Ennali",
                    "body": "Stoke have made an offer for Lawrence Ennali.",
                    "responded": false
                }]
            }),
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(OFFER_TOOL), _) => json!({"matches": [
                    {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/offer")) => json!({"matches": [
                    {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": "Aceitar Proposta", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                    {"path": "0/offer/a2", "name": "text", "type": "SIText", "text": "Rejeitar Proposta", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                    {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": "Stoke", "shown": true, "enabled": true},
                    {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Lawrence Ennali)", "shown": true, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            "ui_bindings" => json!({
                "records": [
                    {"path": "x.NewsResponseOptionalButtons1.items0.0.Action", "record": {"ActionTitle": "Aceitar Proposta", "ActionResponseValue": 1_852_268_912_i64}},
                    {"path": "x.NewsResponseOptionalButtons1.items0.1.Action", "record": {"ActionTitle": "Rejeitar Proposta", "ActionResponseValue": 1_852_273_258_i64}}
                ]
            }),
            "ui_press" => {
                assert_eq!(request["path"], json!("0/offer/a2"));
                open_srv.store(false, Ordering::SeqCst);
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let stale =
        trade::trade_offer(&json!({"index": 0, "message_id": "different", "action": "reject"}))
            .unwrap_err();
    assert_eq!(stale.code, Code::PreconditionFailed);
    assert!(open.load(Ordering::SeqCst));

    let read = trade::trade_offer(&json!({
        "index": 9, "message_id": "1970170212:639835", "action": "read"
    }))
    .unwrap();
    assert_eq!(read["club"], json!("Stoke"));
    assert_eq!(read["player"], json!("Lawrence Ennali"));
    assert!(open.load(Ordering::SeqCst));

    let rejected =
        trade::trade_offer(&json!({"index": 0, "action": "reject", "apply": true})).unwrap();
    assert_eq!(rejected["pressed"], json!("Rejeitar Proposta"));
    assert_eq!(rejected["applied"], json!(true));
    assert_eq!(rejected["via"], json!("card"));
    assert_eq!(rejected["action"], json!("reject"));
    assert_eq!(rejected["closed"], json!(true));
    assert!(!open.load(Ordering::SeqCst));
}

/// A freshly opened cash offer binds the offering club after the rest of the card (#199): Inter's
/// offer for Mosquera read `club: null` straight after "Ver Prop." and "Inter" moments later.
#[test]
fn trade_offer_read_waits_for_the_offering_club_to_bind() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    };

    let reads = Arc::new(AtomicU32::new(0));
    let reads_srv = reads.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({"phase": "in_game", "open_panels": [OFFER_TOOL]}),
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(OFFER_TOOL), _) => json!({"matches": [
                    {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/offer")) => {
                    // The card's first two reads (recognising it, then parsing it) come before
                    // the club is bound.
                    let read = reads_srv.fetch_add(1, Ordering::SeqCst) + 1;
                    let club = if read >= 3 { "Inter" } else { "" };
                    json!({"matches": [
                        {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": "Aceitar Proposta", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                        {"path": "0/offer/a2", "name": "text", "type": "SIText", "text": "Rejeitar Proposta", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                        {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": club, "shown": true, "enabled": true},
                        {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Cristhian Mosquera)", "shown": true, "enabled": true}
                    ]})
                }
                other => panic!("unexpected ui_find {other:?}"),
            },
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let read = trade::trade_offer(&json!({"action": "read"})).unwrap();
    assert_eq!(read["club"], json!("Inter"));
    assert_eq!(read["player"], json!("Cristhian Mosquera"));
    assert_eq!(
        reads.load(Ordering::SeqCst),
        3,
        "reading stops once the club is bound"
    );
}

/// A cash offer whose card never names a club is still read, with `club: null`, after a bounded
/// number of reads.
#[test]
fn trade_offer_read_gives_up_on_a_club_that_never_binds() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    };

    let reads = Arc::new(AtomicU32::new(0));
    let reads_srv = reads.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({"phase": "in_game", "open_panels": [OFFER_TOOL]}),
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(OFFER_TOOL), _) => json!({"matches": [
                    {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/offer")) => {
                    reads_srv.fetch_add(1, Ordering::SeqCst);
                    json!({"matches": [
                        {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": "Aceitar Proposta", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                        {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Cristhian Mosquera)", "shown": true, "enabled": true}
                    ]})
                }
                other => panic!("unexpected ui_find {other:?}"),
            },
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let read = trade::trade_offer(&json!({"action": "read"})).unwrap();
    assert_eq!(read["club"], Value::Null);
    assert_eq!(read["player"], json!("Cristhian Mosquera"));
    assert!(reads.load(Ordering::SeqCst) <= 2 + 6, "the wait is bounded");
}

#[test]
fn trade_offer_with_index_closes_non_matching_open_card_before_opening_inbox() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let card_open = Arc::new(AtomicBool::new(true));
    let card_open_srv = card_open.clone();
    let left_card = Arc::new(AtomicBool::new(false));
    let left_card_srv = left_card.clone();
    let inbox_read_after_close = Arc::new(AtomicBool::new(false));
    let inbox_read_after_close_srv = inbox_read_after_close.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let panels = if card_open_srv.load(Ordering::SeqCst) {
                    vec![OFFER_TOOL]
                } else {
                    vec!["PortalScreen"]
                };
                json!({"phase": "in_game", "open_panels": panels})
            }
            "inbox_list" => {
                if !card_open_srv.load(Ordering::SeqCst) {
                    inbox_read_after_close_srv.store(true, Ordering::SeqCst);
                }
                json!({
                    "messages": [{
                        "index": 0,
                        "id": "1970170212:639835",
                        "title": "Stoke make offer for Lawrence Ennali",
                        "body": "Stoke have made an offer for Lawrence Ennali.",
                        "responded": false
                    }]
                })
            }
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(OFFER_TOOL), _) => json!({"matches": [
                    {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/offer")) => json!({"matches": [
                    {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": "Aceitar Proposta", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                    {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": "Stoke", "shown": true, "enabled": true},
                    {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Lawrence Ennali)", "shown": true, "enabled": true}
                ]}),
                (Some(BACK_BUTTON), _) => json!({"matches": [
                    {"path": "0/bar/back", "name": BACK_BUTTON, "type": "SIButton", "shown": true, "enabled": true}
                ]}),
                _ => json!({"matches": []}),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/bar/back"));
                card_open_srv.store(false, Ordering::SeqCst);
                left_card_srv.store(true, Ordering::SeqCst);
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let err = trade::trade_offer(&json!({"index": 1, "action": "read"})).unwrap_err();
    assert!(left_card.load(Ordering::SeqCst));
    assert!(!card_open.load(Ordering::SeqCst));
    assert!(inbox_read_after_close.load(Ordering::SeqCst));
    assert_eq!(err.code, Code::NotFound);
    assert!(
        err.message.contains("no message with index 1"),
        "got {}",
        err.message
    );
}

#[test]
fn transfer_status_succeeds_without_loan_tab_and_refuses_loan_change() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let menu_open = Arc::new(AtomicBool::new(false));
    let menu_open_srv = menu_open.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game",
                "open_panels": [PLAYER_REPORT, "TransferStatus"]
            }),
            "ui_find" => match (request["name"].as_str(), request["type"].as_str()) {
                (Some(TITLE_PLAYER_NAME), _) => json!({"matches": [
                    {"path": "0/title/name", "name": TITLE_PLAYER_NAME, "type": "SIText", "text": "Josh Wynder", "shown": true, "enabled": true}
                ]}),
                (Some("TransferStatus"), Some("Panel")) => json!({"matches": [
                    {"path": "0/status", "name": "TransferStatus", "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (Some("transfer-status-tab"), _) => json!({"matches": [
                    {"path": "0/status/ttab", "name": "transfer-status-tab", "type": "SIButton", "shown": true, "enabled": true}
                ]}),
                // No loan-status-tab on this player's page (#71).
                (Some("loan-status-tab"), _) => json!({"matches": []}),
                (Some("SetTransferStatusDropdown"), _) => json!({"matches": [
                    {"path": "0/status/tdd", "name": "SetTransferStatusDropdown", "type": "VisualElement", "shown": true, "enabled": true}
                ]}),
                (None, Some("SIDropdown")) => json!({"matches": [
                    {"path": "0/status/tdd/dd", "name": null, "type": "SIDropdown", "shown": true, "enabled": true}
                ]}),
                (Some(MENU), _) => json!({"matches": if menu_open_srv.load(Ordering::SeqCst) {
                    vec![json!({"path": "0/menu", "name": MENU, "type": "VisualElement", "shown": true, "enabled": true})]
                } else {
                    vec![]
                }}),
                (None, Some("SIText")) if request["under"].as_str() == Some("0/menu") => {
                    json!({"matches": [
                        {"path": "0/menu/o0", "name": "text", "type": "SIText", "text": "Not set", "shown": true, "enabled": true, "ancestors": ["floating-element-root"]},
                        {"path": "0/menu/o1", "name": "text", "type": "SIText", "text": "Transfer Listed", "shown": true, "enabled": true, "ancestors": ["floating-element-root"]}
                    ]})
                }
                (None, Some("SIText")) if request["under"].as_str() == Some("0/status") => {
                    json!({"matches": [
                        {"path": "0/status/tdd/sel", "name": "text", "type": "SIText", "text": "Not set", "shown": true, "enabled": true, "ancestors": ["SetTransferStatusDropdown", "SelectionField"]},
                        {"path": "0/status/val", "name": "value", "type": "SIText", "text": "€5M", "shown": true, "enabled": true, "ancestors": ["LeftFrame", "TransferValue"]}
                    ]})
                }
                _ => json!({"matches": []}),
            },
            "ui_press" => {
                match request["path"].as_str() {
                    Some("0/status/tdd/dd") => menu_open_srv.store(true, Ordering::SeqCst),
                    Some("0/menu/o0") => menu_open_srv.store(false, Ordering::SeqCst),
                    Some("0/status/ttab") => {}
                    other => panic!("unexpected press {other:?}"),
                }
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());

    // Read succeeds with loan_status absent instead of failing with "shows no loan-status-tab".
    let read = selling::transfer_status(&json!({"name": "Josh Wynder"})).unwrap();
    assert_eq!(read["status"]["transfer_status"], json!("Not set"));
    assert_eq!(read["status"]["loan_status"], Value::Null);
    assert_eq!(read["options"]["loan_status"], json!([]));

    // Explicitly requesting loan_status refuses cleanly with PreconditionFailed.
    let err = selling::transfer_status(&json!({
        "name": "Josh Wynder",
        "loan_status": "Available for Loan"
    }))
    .unwrap_err();
    assert_eq!(err.code, Code::PreconditionFailed);
}

#[test]
fn open_player_retries_once_after_settling_when_first_pass_misses() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    let report_open = Arc::new(AtomicBool::new(false));
    let report_open_srv = report_open.clone();
    let settled_polls = Arc::new(AtomicUsize::new(0));
    let settled_polls_srv = settled_polls.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                // Report busy once right after advance, then settled.
                let poll = settled_polls_srv.fetch_add(1, Ordering::SeqCst);
                json!({
                    "phase": "in_game",
                    "is_processing": poll == 0,
                    "open_panels": if report_open_srv.load(Ordering::SeqCst) {
                        vec![PLAYER_REPORT]
                    } else {
                        vec!["PortalScreen"]
                    }
                })
            }
            "ui_find" => json!({"matches": if report_open_srv.load(Ordering::SeqCst) {
                vec![json!({"path": "0/title/name", "name": TITLE_PLAYER_NAME, "type": "SIText", "text": "Mohamed Lecat", "shown": true, "enabled": true})]
            } else {
                vec![]
            }}),
            "ui_press" => {
                assert_eq!(request["path"], json!("0/row/p"));
                assert_eq!(request["link"], json!(42));
                report_open_srv.store(true, Ordering::SeqCst);
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let mut attempts = 0usize;
    let opened = open_player_with("Mohamed Lecat", |_| {
        attempts += 1;
        if attempts == 1 {
            Ok(Err(Vec::new()))
        } else {
            Ok(Ok(text(
                "0/row/p",
                Some("primary-text"),
                "<link=\"42\">Mohamed Lecat</link>",
                &[],
            )))
        }
    })
    .unwrap();
    assert_eq!(opened, "Mohamed Lecat");
    assert_eq!(attempts, 2);
    assert!(settled_polls.load(Ordering::SeqCst) >= 2);
}

#[test]
fn is_exit_only_matches_exit_cards_and_ignores_real_negotiations() {
    labels::testing::set(&[]);
    labels::testing::translate("exit", "Verlassen");
    assert!(is_exit_only(&[]));
    assert!(is_exit_only(&["Sair".into()]));
    assert!(is_exit_only(&["Exit".into()]));
    assert!(is_exit_only(&["Verlassen".into()]));
    assert!(!is_exit_only(&["Sugerir Termos".into()]));
    assert!(!is_exit_only(&["Finalizar Acordo".into(), "Sair".into()]));
    assert!(RENEWAL_ENTRIES.contains(&"Enter Contract Negotiations"));
    labels::testing::set(&[]);
}

#[test]
fn contract_sign_refuses_exit_only_card_and_cancel_closes_it() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    let open = Arc::new(AtomicBool::new(true));
    let open_srv = open.clone();
    let presses = Arc::new(AtomicUsize::new(0));
    let presses_srv = presses.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({
                "phase": "in_game",
                "open_panels": if open_srv.load(Ordering::SeqCst) {
                    vec![CONTRACT_TOOL]
                } else {
                    vec![PLAYER_REPORT]
                }
            }),
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(CONTRACT_TOOL), _) => json!({"matches": [
                    {"path": "0/contract", "name": CONTRACT_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/contract")) => json!({"matches": [
                    {"path": "0/contract/n", "name": "Name", "type": "SIText", "text": "João Rego", "shown": true, "enabled": true},
                    {"path": "0/contract/s", "name": "text", "type": "SIText", "text": "My client is not interested in entering contract negotiations.", "shown": true, "enabled": true, "ancestors": ["NPCBubbleFrame"]},
                    {"path": "0/contract/exit", "name": "text", "type": "SIText", "text": "Sair", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]}
                ]}),
                _ => json!({"complete":true,"matches": []}),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/contract/exit"));
                presses_srv.fetch_add(1, Ordering::SeqCst);
                open_srv.store(false, Ordering::SeqCst);
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());

    // Sign refuses without pressing "Sair", leaving the card open.
    let err = contract_negotiate(&json!({"action": "sign"})).unwrap_err();
    assert_eq!(err.code, Code::PreconditionFailed);
    assert_eq!(presses.load(Ordering::SeqCst), 0);
    assert!(open.load(Ordering::SeqCst));

    // Cancel presses the single "Sair" button and closes cleanly.
    let cancelled = contract_negotiate(&json!({"action": "cancel"})).unwrap();
    assert_eq!(cancelled["pressed"], json!("Sair"));
    assert_eq!(cancelled["outcome"]["closed"], json!(true));
    assert_eq!(presses.load(Ordering::SeqCst), 1);
    assert!(!open.load(Ordering::SeqCst));
}

#[test]
fn ambiguous_common_name_refuses_instead_of_opening_another_clubs_player() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let search_open = Arc::new(AtomicBool::new(false));
    let search_open_srv = search_open.clone();
    let on_squad = Arc::new(AtomicBool::new(false));
    let on_squad_srv = on_squad.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec!["PortalScreen"];
                if search_open_srv.load(Ordering::SeqCst) {
                    panels.push(GLOBAL_SEARCH_CARD);
                }
                if on_squad_srv.load(Ordering::SeqCst) {
                    panels.push(SQUAD_SCREEN);
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "open_tab" => {
                // Must only ever open SquadScreen to check own squad — never RecruitmentScreen /
                // PlayerDatabase once global_search already proved the name is ambiguous (#71).
                assert_eq!(request["panel"], json!(SQUAD_SCREEN));
                on_squad_srv.store(true, Ordering::SeqCst);
                json!({"opened": true})
            }
            "ui_find" => match (
                request["name"].as_str(),
                request["type"].as_str(),
                request["under"].as_str(),
            ) {
                (Some(GLOBAL_SEARCH_BUTTON), _, _) => json!({"matches": [
                    {"path": "0/search_btn", "name": GLOBAL_SEARCH_BUTTON, "type": "SIButton", "shown": true, "enabled": true}
                ]}),
                (Some(GLOBAL_SEARCH_CARD), _, _) => json!({"matches": [
                    {"path": "0/search", "name": GLOBAL_SEARCH_CARD, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("TextField"), Some("0/search")) => json!({"matches": [
                    {"path": "0/search/input", "name": null, "type": "TextField", "value": "", "shown": true, "enabled": true, "ancestors": ["SearchInputPanel"]}
                ]}),
                (Some("primary-text"), _, Some("0/search")) => json!({"matches": [
                    {"path": "0/search/r0", "name": "primary-text", "type": "SIText", "text": "<link=\"101\">Rui Silva</link>", "shown": true, "enabled": true, "ancestors": ["PlayerResult"]},
                    {"path": "0/search/r1", "name": "primary-text", "type": "SIText", "text": "<link=\"202\">Rui Silva</link>", "shown": true, "enabled": true, "ancestors": ["PlayerResult"]}
                ]}),
                _ => json!({"matches": []}),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/search_btn"));
                search_open_srv.store(true, Ordering::SeqCst);
                json!({"pressed": true})
            }
            "ui_set_value" => json!({"value": request["value"]}),
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let err = open_player("Rui Silva").unwrap_err();
    assert_eq!(err.code, Code::InvalidArgument);
    assert!(
        err.message.contains("2 players match"),
        "got {}",
        err.message
    );
}

#[test]
fn open_own_player_checks_squad_screen_before_global_search() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let squad_open = Arc::new(AtomicBool::new(false));
    let squad_open_srv = squad_open.clone();
    let report_open = Arc::new(AtomicBool::new(false));
    let report_open_srv = report_open.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec!["PortalScreen"];
                if squad_open_srv.load(Ordering::SeqCst) {
                    panels.push(SQUAD_SCREEN);
                }
                if report_open_srv.load(Ordering::SeqCst) {
                    panels.push(PLAYER_REPORT);
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "open_tab" => {
                assert_eq!(request["panel"], json!(SQUAD_SCREEN));
                squad_open_srv.store(true, Ordering::SeqCst);
                json!({"opened": true})
            }
            "ui_find" => match request["name"].as_str() {
                Some(GLOBAL_SEARCH_BUTTON) => {
                    panic!("open_own_player must check SquadScreen before global search (#71)")
                }
                Some(TITLE_PLAYER_NAME) if report_open_srv.load(Ordering::SeqCst) => {
                    json!({"matches": [
                        {"path": "0/3/name", "name": TITLE_PLAYER_NAME, "text": "João Silva", "shown": true, "enabled": true}
                    ]})
                }
                Some(TERM_LABEL) => json!({"matches": [
                    {"path": "0/5/row0", "name": TERM_LABEL, "type": "SIText", "text": "<link=\"0\">João Silva</link>", "shown": true, "enabled": true, "ancestors": [PLAYER_NAME_CELL]}
                ]}),
                _ => json!({"matches": []}),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/5/row0"));
                report_open_srv.store(true, Ordering::SeqCst);
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    assert_eq!(open_own_player("João Silva").unwrap(), "João Silva");
}

#[test]
fn open_own_player_refuses_ambiguous_squad_matches() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let squad_open = Arc::new(AtomicBool::new(false));
    let squad_open_srv = squad_open.clone();
    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        if request["op"] == json!("ui_bindings") {
            return json!({
                "id": id_of(line),
                "ok": false,
                "error": "NotSupportedException: unknown op 'ui_bindings'"
            })
            .to_string();
        }
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let mut panels = vec!["PortalScreen"];
                if squad_open_srv.load(Ordering::SeqCst) {
                    panels.push(SQUAD_SCREEN);
                }
                json!({"phase": "in_game", "open_panels": panels})
            }
            "open_tab" => {
                assert_eq!(request["panel"], json!(SQUAD_SCREEN));
                squad_open_srv.store(true, Ordering::SeqCst);
                json!({"opened": true})
            }
            "ui_find" => match request["name"].as_str() {
                Some(TERM_LABEL) => json!({"matches": [
                    {"path": "0/5/row0", "name": TERM_LABEL, "type": "SIText", "text": "<link=\"0\">João Silva</link>", "shown": true, "enabled": true, "ancestors": [PLAYER_NAME_CELL]},
                    {"path": "0/5/row1", "name": TERM_LABEL, "type": "SIText", "text": "<link=\"0\">Jorge Silva</link>", "shown": true, "enabled": true, "ancestors": [PLAYER_NAME_CELL]}
                ]}),
                _ => json!({"matches": []}),
            },
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let err = open_own_player("J. Silva").unwrap_err();
    assert_eq!(err.code, Code::InvalidArgument);
    assert!(
        err.message.contains("2 players match"),
        "got {}",
        err.message
    );
}

#[test]
fn a_submenu_is_the_level_the_hover_opened_not_a_panel_left_from_before() {
    // Live (2026-12-09, #187): the panels earlier hovers opened stayed in the menu, and every
    // entry outside the hovered type's own panel was read as its choices.
    let entry = |path: &str, label: &str| text(path, Some("text"), label, &[]);
    let texts = vec![
        entry("0/19/0/0/t", "Bónus Competição"),
        entry("0/19/0/1/t", "Bónus de Prémios"),
        entry("0/19/1/0/t", "UEFA Champions League"),
        entry("0/19/1/1/t", "Premier League"),
        entry("0/19/2/0/t", "Ballon d'Or"),
        entry("0/19/2/1/t", "Fair Play"),
        text("0/19/2/1/tip", Some("TooltipLabel"), "?", &[]),
    ];
    let levels = offer_terms::levels_of("0/19", texts);
    assert_eq!(
        levels
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>(),
        ["0/19/0", "0/19/1", "0/19/2"]
    );
    let key = |at: usize| -> (String, Vec<String>) {
        let (path, entries) = &levels[at];
        (path.clone(), entries.iter().filter_map(plain).collect())
    };
    let before = vec![key(0), key(1)];
    let opened = offer_terms::opened_level(&levels, "0/19/0", &before).unwrap();
    assert_eq!(
        opened.iter().filter_map(plain).collect::<Vec<_>>(),
        ["Ballon d'Or", "Fair Play"]
    );
    // Nothing new: the hover has not opened its panel yet.
    let all = vec![key(0), key(1), key(2)];
    assert!(offer_terms::opened_level(&levels, "0/19/0", &all).is_none());
    // A level above or at the hovered entry's own is never its submenu.
    assert!(offer_terms::opened_level(&levels, "0/19/2", &before).is_none());
}

#[test]
fn a_row_without_a_label_yet_is_not_the_added_row() {
    // Live (2026-12-09, #187): the add took a row still binding, labelled "", and its amount
    // was never read back.
    let before = vec![("Bónus por Presença".to_string(), 1)];
    let binding = vec![("Bónus por Presença".to_string(), 1), (String::new(), 1)];
    assert!(contract_terms::new_labels(&before, &binding).is_empty());
    let bound = vec![
        ("Bónus por Presença".to_string(), 1),
        ("Bónus por Golo marcado".to_string(), 1),
    ];
    assert_eq!(
        contract_terms::new_labels(&before, &bound),
        ["Bónus por Golo marcado"]
    );
}

#[test]
fn contract_terms_a_choice_array_names_each_submenu_level() {
    use contract_terms::Edit;
    let edits = contract_terms::parse_edits(&json!({"bonuses": [
        {"type": "Bónus Competição", "choice": ["UEFA Champions League", " Final "], "amount": 500000},
        {"type": "Bónus Competição", "choice": ["UEFA Champions League", "Meias-finais"]},
        {"type": "Bónus Competição", "choice": "Premier League"},
    ]}))
    .unwrap();
    assert!(matches!(
        &edits[0],
        Edit::Add { choice: Some(choice), further, .. }
            if choice == "UEFA Champions League" && further == &["Final".to_string()]
    ));
    assert!(matches!(&edits[2], Edit::Add { further, .. } if further.is_empty()));
    let refused = |arguments: serde_json::Value| contract_terms::parse_edits(&arguments).is_err();
    assert!(refused(
        json!({"bonuses": [{"type": "Bónus Competição", "choice": []}]})
    ));
    assert!(refused(
        json!({"bonuses": [{"type": "Bónus Competição", "choice": ["UEFA Champions League", " "]}]})
    ));
    assert!(refused(json!({"bonuses": [
        {"type": "Bónus Competição", "choice": ["UEFA Champions League", "Final"]},
        {"type": "Bónus Competição", "choice": ["uefa champions league", "final"]},
    ]})));
}

/// A contract card's add-bonus menu, scripted: level 0 lists the types; hovering an entry's
/// `ChildDropdown` opens its submenu as a new level and, as live (#187), leaves every panel an
/// earlier hover opened in the menu. "Bónus Competição" → "UEFA Champions League" opens a third
/// level, the stage.
mod add_menu {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};

    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use crate::reply::Code;

    /// `(label, children)`: the entries a node's submenu lists.
    fn tree() -> Vec<(&'static str, Vec<usize>)> {
        vec![
            ("", vec![1, 2, 3]),
            ("Bónus por Golo marcado", vec![]),
            ("Bónus Competição", vec![4, 5]),
            ("Bónus de Prémios", vec![8, 9]),
            ("UEFA Champions League", vec![6, 7]),
            ("Premier League", vec![]),
            ("Fase de Grupos", vec![]),
            ("Final", vec![]),
            ("Ballon d'Or", vec![]),
            ("Fair Play", vec![]),
        ]
    }

    /// A row the card shows for an added term: its label, which reads empty for `binding` more
    /// reads of the card's rows, and the amount its preview shows.
    struct CardRow {
        label: String,
        binding: usize,
        amount: Option<String>,
    }

    struct Menu {
        tree: Vec<(&'static str, Vec<usize>)>,
        /// The levels shown, each the node whose entries it lists.
        levels: Vec<usize>,
        pressed: Vec<String>,
        hovered: Vec<String>,
        /// Nodes the menu greys out: shown, with their toggle, but a hover opens nothing.
        disabled: Vec<usize>,
        /// A hover replaces the levels below the hovered entry's own, so a panel can come back
        /// at the same path (as two cups whose stages read the same would).
        reuse_slots: bool,
        rows: Vec<CardRow>,
        /// What the amount preview shows after a write of `asked`; `None` ignores the write.
        write: fn(i64) -> Option<String>,
    }

    impl Default for Menu {
        fn default() -> Self {
            Self {
                tree: tree(),
                levels: Vec::new(),
                pressed: Vec::new(),
                hovered: Vec::new(),
                disabled: Vec::new(),
                reuse_slots: false,
                rows: Vec::new(),
                write: |asked| Some(format!("{asked} €")),
            }
        }
    }

    fn el(path: &str, kind: &str, name: Option<&str>, text: Option<&str>, enabled: bool) -> Value {
        json!({
            "path": path, "type": kind, "name": name, "text": text,
            "shown": true, "enabled": enabled, "children": 0, "ancestors": [], "classes": [],
        })
    }

    fn row_elements(menu: &Menu) -> Vec<Value> {
        let mut out = Vec::new();
        for (k, row) in menu.rows.iter().enumerate() {
            let at = format!("0/card/list/r{k}");
            let label = if row.binding > 0 {
                ""
            } else {
                row.label.as_str()
            };
            let mut text = el(
                &format!("{at}/l"),
                "SIText",
                Some(TERM_LABEL),
                Some(label),
                true,
            );
            text["ancestors"] = json!(["add-on-list"]);
            out.push(text);
            out.push(el(
                &format!("{at}/x"),
                "SIButton",
                Some("buttons-controls-pc-default"),
                None,
                true,
            ));
            out.push(el(&format!("{at}/f"), MONEY_FIELD, None, None, true));
            if let Some(amount) = &row.amount {
                let mut preview = el(&format!("{at}/p"), "SIText", None, Some(amount), true);
                preview["classes"] = json!(["si-combobox__preview-element"]);
                out.push(preview);
            }
        }
        out
    }

    fn elements(menu: &Menu) -> Vec<Value> {
        let tree = &menu.tree;
        let mut out = vec![
            el(
                "0/card",
                "VisualElement",
                Some("ContractNegotiationTool"),
                None,
                true,
            ),
            el(
                "0/card/list",
                "VisualElement",
                Some("add-on-list"),
                None,
                true,
            ),
            el(
                "0/card/bonus",
                "SIDropdown",
                Some("add-bonus-dropdown"),
                None,
                true,
            ),
            el(
                "0/card/bonus/t",
                "SIText",
                None,
                Some("Adicionar bónus"),
                true,
            ),
            el(
                "0/card/clause",
                "SIDropdown",
                Some("add-clause-dropdown"),
                None,
                false,
            ),
        ];
        out.extend(row_elements(menu));
        if menu.levels.is_empty() {
            return out;
        }
        out.push(el(
            "0/19",
            "VisualElement",
            Some("FloatingElement"),
            None,
            true,
        ));
        for (level, node) in menu.levels.iter().enumerate() {
            for (i, child) in tree[*node].1.iter().enumerate() {
                let row = format!("0/19/{level}/{i}");
                let enabled = !menu.disabled.contains(child);
                out.push(el(
                    &format!("{row}/t"),
                    "SIText",
                    Some("text"),
                    Some(tree[*child].0),
                    enabled,
                ));
                if !tree[*child].1.is_empty() {
                    out.push(el(
                        &format!("{row}/cd"),
                        "SIDropdown",
                        Some("ChildDropdown"),
                        None,
                        true,
                    ));
                }
            }
        }
        out
    }

    /// The level and node at `level`/`row` of the menu as it shows.
    fn node_at(menu: &Menu, path: &str, suffix: &str) -> Option<(usize, usize)> {
        let (level, row) = path
            .strip_prefix("0/19/")?
            .strip_suffix(suffix)?
            .split_once('/')?;
        let level = level.parse::<usize>().ok()?;
        let node = *menu.levels.get(level)?;
        let child = menu.tree[node].1.get(row.parse::<usize>().ok()?).copied()?;
        Some((level, child))
    }

    fn server() -> (ScriptedServer, Arc<Mutex<Menu>>) {
        server_with(|_| {})
    }

    fn server_with(setup: impl FnOnce(&mut Menu)) -> (ScriptedServer, Arc<Mutex<Menu>>) {
        let mut menu = Menu::default();
        setup(&mut menu);
        let state = Arc::new(Mutex::new(menu));
        let shared = state.clone();
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let mut menu = shared.lock().unwrap();
            let path = request["path"].as_str().unwrap_or_default().to_string();
            let result = match request["op"].as_str().unwrap() {
                "ui_find" => {
                    let found = crate::game::ui::fake::find(&elements(&menu), &request);
                    // One read of the card's rows: a row still binding shows its label after.
                    if request["name"] == TERM_LABEL && request["under"] == "0/card" {
                        for row in &mut menu.rows {
                            row.binding = row.binding.saturating_sub(1);
                        }
                    }
                    found
                }
                "ui_hover" => {
                    let (level, node) = node_at(&menu, &path, "/cd").expect("hover on a toggle");
                    let label = menu.tree[node].0.to_string();
                    menu.hovered.push(label);
                    if !menu.disabled.contains(&node) {
                        if menu.reuse_slots {
                            menu.levels.truncate(level + 1);
                        }
                        // The panel opens as a new level; unless slots are reused, the earlier
                        // ones stay.
                        menu.levels.push(node);
                    }
                    json!({"hovered": true})
                }
                "ui_press" => {
                    if path == "0/card/bonus/t" {
                        menu.levels = if menu.levels.is_empty() {
                            vec![0]
                        } else {
                            vec![]
                        };
                    } else if let Some((_, node)) = node_at(&menu, &path, "/t") {
                        let label = menu.tree[node].0.to_string();
                        menu.pressed.push(label);
                        if menu.tree[node].1.is_empty() {
                            // A leaf adds its type's row, still binding, with the default amount.
                            let kind = menu.tree[menu.tree[0]
                                .1
                                .iter()
                                .copied()
                                .find(|t| reaches(&menu.tree, *t, node))
                                .unwrap()]
                            .0
                            .to_string();
                            menu.rows.push(CardRow {
                                label: kind,
                                binding: 2,
                                amount: Some("2 500 €".into()),
                            });
                            menu.levels.clear();
                        }
                    } else if let Some(k) = path
                        .strip_prefix("0/card/list/r")
                        .and_then(|rest| rest.strip_suffix("/x"))
                    {
                        menu.rows.remove(k.parse::<usize>().unwrap());
                    }
                    json!({"pressed": true})
                }
                "ui_set_value" => {
                    let k: usize = path
                        .strip_prefix("0/card/list/r")
                        .and_then(|rest| rest.strip_suffix("/f"))
                        .unwrap()
                        .parse()
                        .unwrap();
                    if let Some(shows) = (menu.write)(request["value"].as_i64().unwrap()) {
                        menu.rows[k].amount = Some(shows);
                    }
                    json!({"value": request["value"]})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        (server, state)
    }

    /// Whether `node` is `from` or under it in `tree`.
    fn reaches(tree: &[(&str, Vec<usize>)], from: usize, node: usize) -> bool {
        from == node || tree[from].1.iter().any(|child| reaches(tree, *child, node))
    }

    #[test]
    fn a_read_lists_each_types_own_choices_and_a_third_level() {
        let (server, state) = server();
        let _env = BridgeEnv::set(server.addr());
        let reply = contract_terms::read("0/card", true).unwrap();
        let types = &reply["bonus_types"];
        assert_eq!(
            types[0],
            json!({"type": "Bónus por Golo marcado", "available": true})
        );
        assert_eq!(
            types[1]["choices"],
            json!(["UEFA Champions League", "Premier League"])
        );
        assert_eq!(
            types[1]["further_choices"],
            json!([{"choice": "UEFA Champions League", "choices": ["Fase de Grupos", "Final"]}])
        );
        assert_eq!(
            types[2]["choices"],
            json!(["Ballon d'Or", "Fair Play"]),
            "the competition panels left open are not the award bonus's choices"
        );
        assert!(
            state.lock().unwrap().levels.is_empty(),
            "the menu was left open"
        );
    }

    #[test]
    fn a_choice_that_opens_a_third_level_is_refused_with_its_choices() {
        let (server, state) = server();
        let _env = BridgeEnv::set(server.addr());
        let edits = contract_terms::parse_edits(&json!({"bonuses": [
            {"type": "Bónus Competição", "choice": "UEFA Champions League", "amount": 500000},
        ]}))
        .unwrap();
        let error = contract_terms::validate("0/card", &edits).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
        let details = error.details.as_deref().unwrap();
        assert_eq!(details["choice_path"], json!(["UEFA Champions League"]));
        assert_eq!(details["choices"], json!(["Fase de Grupos", "Final"]));
        let menu = state.lock().unwrap();
        assert!(menu.pressed.is_empty(), "a check presses no entry");
        assert!(menu.levels.is_empty());
    }

    #[test]
    fn a_choice_array_down_to_the_stage_is_accepted() {
        let (server, _state) = server();
        let _env = BridgeEnv::set(server.addr());
        let edits = contract_terms::parse_edits(&json!({"bonuses": [
            {"type": "Bónus Competição", "choice": ["UEFA Champions League", "Final"]},
        ]}))
        .unwrap();
        contract_terms::validate("0/card", &edits).unwrap();
        let past_a_leaf = contract_terms::parse_edits(&json!({"bonuses": [
            {"type": "Bónus Competição", "choice": ["Premier League", "Final"]},
        ]}))
        .unwrap();
        let error = contract_terms::validate("0/card", &past_a_leaf).unwrap_err();
        assert_eq!(error.code, Code::InvalidArgument);
    }

    fn edits(bonus: Value) -> Vec<contract_terms::Edit> {
        contract_terms::parse_edits(&json!({ "bonuses": [bonus] })).unwrap()
    }

    #[test]
    fn an_add_down_a_choice_array_presses_the_stage_waits_for_the_label_and_sets_the_amount() {
        let (server, state) = server();
        let _env = BridgeEnv::set(server.addr());
        let done = contract_terms::apply(
            "0/card",
            &edits(json!({
                "type": "Bónus Competição",
                "choice": ["UEFA Champions League", "Final"],
                "amount": 10000,
            })),
        )
        .unwrap();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0]["term"], json!("Bónus Competição"));
        assert_eq!(done[0]["added"], json!(true));
        assert_eq!(done[0]["euros"], json!(10000));
        assert!(done[0].get("clamped").is_none());
        let menu = state.lock().unwrap();
        assert_eq!(menu.hovered, ["Bónus Competição", "UEFA Champions League"]);
        assert_eq!(menu.pressed, ["Final"], "only the leaf is pressed");
        assert_eq!(menu.rows.len(), 1);
        assert_eq!(menu.rows[0].amount.as_deref(), Some("10000 €"));
    }

    #[test]
    fn an_amount_the_game_clamps_reports_asked_and_clamped() {
        let (server, _state) = server_with(|menu| menu.write = |_| Some("5 000 €".into()));
        let _env = BridgeEnv::set(server.addr());
        let done = contract_terms::apply(
            "0/card",
            &edits(json!({
                "type": "Bónus Competição",
                "choice": ["UEFA Champions League", "Final"],
                "amount": 10000,
            })),
        )
        .unwrap();
        assert_eq!(done[0]["euros"], json!(5000));
        assert_eq!(done[0]["asked"], json!(10000));
        assert_eq!(done[0]["clamped"], json!(true));
    }

    #[test]
    fn an_amount_the_game_ignores_is_not_confirmed_with_its_details_kept() {
        let (server, state) = server_with(|menu| menu.write = |_| None);
        let _env = BridgeEnv::set(server.addr());
        let error = contract_terms::apply(
            "0/card",
            &edits(
                json!({"type": "Bónus Competição", "choice": "Premier League", "amount": 10000}),
            ),
        )
        .unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        let details = error.details.as_deref().unwrap();
        // set_value's own details survive add's.
        assert_eq!(details["asked"], json!(10000));
        assert_eq!(details["shows"], json!("2 500 €"));
        assert_eq!(details["before"], json!([2500]));
        assert_eq!(details["added"], json!("Bónus Competição"));
        assert_eq!(details["removed_again"], json!(true));
        assert!(details["failed"].is_object());
        assert!(state.lock().unwrap().rows.is_empty(), "the added row stays");
    }

    #[test]
    fn a_read_does_not_hover_a_greyed_out_competition() {
        // UEFA Champions League is already on the card: greyed out, its toggle still shown.
        let (server, state) = server_with(|menu| menu.disabled = vec![4]);
        let _env = BridgeEnv::set(server.addr());
        let reply = contract_terms::read("0/card", true).unwrap();
        let types = &reply["bonus_types"];
        assert_eq!(
            types[1]["choices"],
            json!(["UEFA Champions League", "Premier League"])
        );
        assert!(
            types[1].get("further_choices").is_none(),
            "a greyed-out competition lists no further level"
        );
        assert!(
            !state
                .lock()
                .unwrap()
                .hovered
                .iter()
                .any(|label| label == "UEFA Champions League"),
            "a greyed-out entry was hovered"
        );
    }

    #[test]
    fn two_cups_with_the_same_stages_in_one_panel_slot_are_both_read() {
        // Two cups list the same stages, and a hover replaces the panel at the same path: the
        // second cup's panel never shows as new, so it is read alone on a fresh menu.
        let (server, state) = server_with(|menu| {
            menu.reuse_slots = true;
            menu.tree[2].1 = vec![4, 10];
            menu.tree.push(("FA Cup", vec![6, 7]));
        });
        let _env = BridgeEnv::set(server.addr());
        let reply = contract_terms::read("0/card", true).unwrap();
        assert_eq!(
            reply["bonus_types"][1]["further_choices"],
            json!([
                {"choice": "UEFA Champions League", "choices": ["Fase de Grupos", "Final"]},
                {"choice": "FA Cup", "choices": ["Fase de Grupos", "Final"]},
            ])
        );
        assert!(
            state.lock().unwrap().levels.is_empty(),
            "the menu was left open"
        );
    }
}

/// One bonus row's amount on a contract card, scripted: the label, the hidden `SILongField` and
/// the amount preview, which shows `shows` (nothing while the row is still binding). A write sets
/// the preview to `write(asked)`, or is ignored when that is `None`.
mod set_amount {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};

    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use crate::reply::Code;

    const LABEL: &str = "Bónus por Golo marcado";

    struct Amount {
        /// What the preview shows, read by read: the last entry stays.
        shows: Vec<Option<&'static str>>,
        write: fn(i64) -> Option<&'static str>,
    }

    fn el(
        path: &str,
        kind: &str,
        name: Option<&str>,
        text: Option<&str>,
        classes: &[&str],
    ) -> Value {
        json!({
            "path": path, "type": kind, "name": name, "text": text,
            "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": classes,
        })
    }

    fn elements(shows: Option<&str>) -> Vec<Value> {
        let mut out = vec![
            el("0/row/l", "SIText", Some(TERM_LABEL), Some(LABEL), &[]),
            el("0/row/f", MONEY_FIELD, None, None, &[]),
        ];
        if let Some(shows) = shows {
            out.push(el(
                "0/row/p",
                "SIText",
                None,
                Some(shows),
                &["si-combobox__preview-element"],
            ));
        }
        out
    }

    fn row(shows: Option<&str>) -> contract_terms::Row {
        contract_terms::Row {
            path: "0/row".into(),
            label: LABEL.into(),
            section: "add_on",
            elements: elements(shows).iter().map(Element::parse).collect(),
        }
    }

    fn server(amount: Amount) -> ScriptedServer {
        let state = Arc::new(Mutex::new(amount));
        ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let mut state = state.lock().unwrap();
            let result = match request["op"].as_str().unwrap() {
                "ui_find" => {
                    let shows = if state.shows.len() > 1 {
                        state.shows.remove(0)
                    } else {
                        state.shows[0]
                    };
                    crate::game::ui::fake::find(&elements(shows), &request)
                }
                "ui_set_value" => {
                    if let Some(shows) = (state.write)(request["value"].as_i64().unwrap()) {
                        state.shows = vec![Some(shows)];
                    }
                    json!({"value": request["value"]})
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        })
    }

    fn set(shown: Option<&str>, amount: Amount, asked: i64) -> Result<Value, ToolError> {
        let server = server(amount);
        let _env = BridgeEnv::set(server.addr());
        contract_terms::set_value(&row(shown), &contract_terms::TermValue::Amount(asked))
            .map(|row| row.reading())
    }

    #[test]
    fn an_ignored_write_on_a_shown_amount_is_not_confirmed() {
        let error = set(
            Some("130 000 €"),
            Amount {
                shows: vec![Some("130 000 €")],
                write: |_| None,
            },
            10_000,
        )
        .unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert_eq!(
            error.details.as_deref().unwrap()["before"],
            json!([130_000])
        );
    }

    #[test]
    fn an_ignored_write_on_a_row_still_binding_its_default_is_not_confirmed() {
        // The row is added with no amount showing yet; the write is ignored and the game's
        // default binds in after it. That default is not a value the game kept from the write.
        let error = set(
            None,
            Amount {
                shows: vec![None, None, Some("130 000 €")],
                write: |_| None,
            },
            10_000,
        )
        .unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
    }

    #[test]
    fn a_default_read_before_the_write_tells_an_ignored_write_apart() {
        // The row object carried no amount, but the default shows by the time it is read again.
        let error = set(
            None,
            Amount {
                shows: vec![Some("130 000 €")],
                write: |_| None,
            },
            10_000,
        )
        .unwrap_err();
        assert_eq!(error.code, Code::NotConfirmed);
        assert_eq!(
            error.details.as_deref().unwrap()["before"],
            json!([130_000])
        );
    }

    #[test]
    fn a_write_the_game_clamps_away_from_the_amount_before_is_taken() {
        let reading = set(
            Some("130 000 €"),
            Amount {
                shows: vec![Some("130 000 €")],
                write: |_| Some("50 000 €"),
            },
            10_000,
        )
        .unwrap();
        assert_eq!(reading["euros"], json!(50_000));
    }

    #[test]
    fn a_write_shown_as_asked_is_taken() {
        let reading = set(
            None,
            Amount {
                shows: vec![None],
                write: |_| Some("10 000 €"),
            },
            10_000,
        )
        .unwrap();
        assert_eq!(reading["euros"], json!(10_000));
    }
}

#[test]
fn contract_negotiate_input_schema_takes_a_choice_string_or_array_and_nothing_else() {
    let check = |choice: serde_json::Value| {
        crate::tools::check_arguments(
            "game_contract_negotiate",
            &json!({"bonuses": [{"type": "Bónus Competição", "choice": choice}]}),
        )
    };
    assert!(check(json!("Premier League")).is_ok());
    assert!(check(json!(["UEFA Champions League", "Final"])).is_ok());
    for bad in [
        json!([]),
        json!(5),
        json!([3]),
        json!(""),
        json!(["UEFA Champions League", ""]),
    ] {
        let error = check(bad.clone()).unwrap_err();
        assert_eq!(error.code, crate::reply::Code::InvalidArgument, "{bad}");
    }
    assert!(
        crate::tools::check_arguments(
            "game_contract_negotiate",
            &json!({"clauses": [{"type": "Cláusula", "choice": ["A", "B"], "amount": 1}]}),
        )
        .is_ok()
    );
}

#[test]
fn contract_negotiate_output_schema_declares_the_new_term_and_type_fields() {
    let reply = json!({
        "terms_set": [
            {"term": "Bónus por Golo marcado", "section": "add_on", "value": "50 000 €", "euros": 50000,
             "choice": false, "removable": true, "notes": [], "added": true, "asked": 10000, "clamped": true},
        ],
        "bonus_types": [
            {"type": "Bónus Competição", "available": true, "choices": ["UEFA Champions League"],
             "further_choices": [{"choice": "UEFA Champions League", "choices": ["Final"]}]},
        ],
        "clause_types": [],
    });
    crate::tools::assert_reply_declared("game_contract_negotiate", &reply);
    let declared = crate::tools::schema_output_for_test("game_contract_negotiate");
    let items = &declared["terms_set"]["items"]["properties"];
    for field in ["asked", "clamped", "added", "euros"] {
        assert!(items.get(field).is_some(), "terms_set items lack {field}");
    }
    let types = &declared["bonus_types"]["items"]["properties"];
    for field in ["choices", "further_choices"] {
        assert!(types.get(field).is_some(), "bonus_types items lack {field}");
    }
}

#[test]
fn inbox_accept_option_matching_en_pt_localized_and_fail_closed_cases() {
    let opt = |index: i64, label: &str, action_id: i64, response_value: i64, dispatchable: bool| {
        json!({
            "index": index,
            "label": label,
            "action_id": action_id,
            "response_id": 1,
            "response_value": response_value,
            "disabled": false,
            "simple": true,
            "needs_popup": false,
            "needs_navigation": !dispatchable,
            "requires_confirmation": false,
            "dispatchable": dispatchable,
        })
    };
    let before = json!({"actions": ["Negotiate Offer"]});

    // EN "Accept" and PT "Aceitar" match uniquely and never match Reject/Negotiate/View/Board/Withdraw.
    for (accept_label, reject_label, view_label) in [
        ("Accept", "Reject", "View Offer"),
        ("Aceitar", "Rejeitar", "Ver Prop."),
        ("Accept Offer", "Reject Offer", "View Offer"),
        ("Aceitar Proposta", "Rejeitar Proposta", "Ver Proposta"),
    ] {
        let reply = json!({
            "index": 0,
            "can_respond": true,
            "responded": false,
            "note": null,
            "options": [
                opt(0, view_label, 6, -1, false),
                opt(1, reject_label, -1, 1, true),
                opt(2, accept_label, -1, 2, true),
            ]
        });
        let (idx, label, _) =
            trade::inbox_accept_option_from(&reply, 0, &before).expect(accept_label);
        assert_eq!(idx, 2);
        assert_eq!(label, accept_label);
    }

    // Bound RESPONSE_ACCEPT ("ngap") matches even in another language without string table.
    let bound_reply = json!({
        "index": 0,
        "can_respond": true,
        "responded": false,
        "note": null,
        "options": [
            opt(0, "Angebot ansehen", 6, -1, false),
            opt(1, "Ablehnen", -1, 1_852_273_258_i64, true),
            opt(2, "Annehmen", -1, 1_852_268_912_i64, true),
        ]
    });
    let (idx, label, _) = trade::inbox_accept_option_from(&bound_reply, 0, &before).unwrap();
    assert_eq!(idx, 2);
    assert_eq!(label, "Annehmen");

    // Localized via ADR 0013 string table (id 21117 -> "Annehmen").
    labels::testing::set(&[(21117, "Annehmen")]);
    let localized_reply = json!({
        "index": 0,
        "can_respond": true,
        "responded": false,
        "note": null,
        "options": [
            opt(0, "Angebot ansehen", 6, -1, false),
            opt(1, "Annehmen", -1, 2, true),
        ]
    });
    let localized_res = trade::inbox_accept_option_from(&localized_reply, 0, &before);
    labels::testing::set(&[]);
    let (idx, label, _) = localized_res.unwrap();
    assert_eq!(idx, 1);
    assert_eq!(label, "Annehmen");

    // Non-accept options must NEVER match.
    for bad in [
        opt(0, "Reject", -1, 1, true),
        opt(0, "Rejeitar", -1, 1, true),
        opt(0, "Negotiate Offer", -1, 1_852_272_231_i64, true),
        opt(0, "Negociar Proposta", -1, 2, true),
        opt(0, "View Offer", 6, 2, true),
        opt(0, "Interact with Board", 19, 2, true),
        opt(0, "Withdraw", -1, 3, true),
        opt(0, "Desistir", -1, 3, true),
        opt(0, "Accept All", -1, 2, true),
        opt(0, "Aceitar Todas", -1, 2, true),
        opt(0, "Accept", -1, 1_852_273_258_i64, true), // RESPONSE_REJECT FourCC overrides label
    ] {
        assert!(!trade::is_inbox_accept_option(&bad), "must not match {bad}");
    }

    // Fail closed: 0 accept options -> InvalidArgument.
    let no_accept = json!({
        "index": 0,
        "can_respond": true,
        "responded": false,
        "note": null,
        "options": [
            opt(0, "Interact with Board", 19, -2, false),
            opt(1, "View Offer", 6, -1, false),
            opt(2, "Withdraw", -1, 3, true),
        ]
    });
    assert_eq!(
        trade::inbox_accept_option_from(&no_accept, 0, &before)
            .unwrap_err()
            .code,
        Code::InvalidArgument
    );

    // Fail closed: >1 accept options -> PreconditionFailed.
    let ambiguous = json!({
        "index": 0,
        "can_respond": true,
        "responded": false,
        "note": null,
        "options": [
            opt(0, "Accept", -1, 2, true),
            opt(1, "Accept Offer", -1, 3, true),
        ]
    });
    assert_eq!(
        trade::inbox_accept_option_from(&ambiguous, 0, &before)
            .unwrap_err()
            .code,
        Code::PreconditionFailed
    );

    // Fail closed: disabled or non-dispatchable accept option -> PreconditionFailed.
    let mut disabled = opt(0, "Accept", -1, 2, true);
    disabled["disabled"] = json!(true);
    let disabled_reply = json!({
        "index": 0,
        "can_respond": true,
        "responded": false,
        "note": null,
        "options": [disabled]
    });
    assert_eq!(
        trade::inbox_accept_option_from(&disabled_reply, 0, &before)
            .unwrap_err()
            .code,
        Code::PreconditionFailed
    );

    // Fail closed: already responded or note present -> PreconditionFailed.
    let already_responded = json!({
        "index": 0,
        "can_respond": true,
        "responded": true,
        "note": null,
        "options": [opt(0, "Accept", -1, 2, true)]
    });
    assert_eq!(
        trade::inbox_accept_option_from(&already_responded, 0, &before)
            .unwrap_err()
            .code,
        Code::PreconditionFailed
    );
}

#[test]
fn trade_offer_counteroffer_reply_accept_preview_en_and_pt() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    };

    for (card_action, view_lbl, reject_lbl, accept_lbl, title) in [
        (
            "Negotiate Offer",
            "View Offer",
            "Reject",
            "Accept",
            "Santa Clara reply to counteroffer for Afonso Ferreirinha",
        ),
        (
            "Negociar Proposta",
            "Ver Prop.",
            "Rejeitar",
            "Aceitar",
            "Santa Clara responde à contraproposta por Afonso Ferreirinha",
        ),
    ] {
        let respond_calls = Arc::new(AtomicU32::new(0));
        let press_calls = Arc::new(AtomicU32::new(0));
        let respond_srv = respond_calls.clone();
        let press_srv = press_calls.clone();
        let card_action_s = card_action.to_string();
        let view_s = view_lbl.to_string();
        let reject_s = reject_lbl.to_string();
        let accept_s = accept_lbl.to_string();
        let title_s = title.to_string();

        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => json!({"phase": "in_game", "open_panels": [OFFER_TOOL]}),
                "ui_bindings" => json!({
                    "records": [
                        {"path": "x.NewsResponseOptionalButtons1.items0.0.Action", "record": {"ActionTitle": card_action_s, "ActionResponseValue": 1_852_272_231_i64}}
                    ]
                }),
                "inbox_list" => json!({
                    "partial": false,
                    "messages": [{
                        "index": 0,
                        "id": "500:1",
                        "title": title_s,
                        "body": "Santa Clara have responded to our counteroffer for Afonso Ferreirinha.",
                        "can_respond": true,
                        "responded": false
                    }]
                }),
                "inbox_options" => {
                    assert_eq!(request["index"], json!(0));
                    assert_eq!(request["chain"], json!(true));
                    json!({
                        "index": 0,
                        "can_respond": true,
                        "responded": false,
                        "note": null,
                        "options": [
                            {"index": 0, "label": view_s, "action_id": 6, "response_id": -1, "response_value": -1, "disabled": false, "simple": false, "needs_popup": false, "needs_navigation": true, "requires_confirmation": false, "dispatchable": false},
                            {"index": 1, "label": reject_s, "action_id": -1, "response_id": 1, "response_value": 1, "disabled": false, "simple": true, "needs_popup": false, "needs_navigation": false, "requires_confirmation": false, "dispatchable": true},
                            {"index": 2, "label": accept_s, "action_id": -1, "response_id": 1, "response_value": 2, "disabled": false, "simple": true, "needs_popup": false, "needs_navigation": false, "requires_confirmation": false, "dispatchable": true}
                        ]
                    })
                }
                "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                    (Some(OFFER_TOOL), _) => json!({"matches": [
                        {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                    ]}),
                    (None, Some("0/offer")) => json!({"matches": [
                        {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": card_action_s, "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                        {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": "Santa Clara", "shown": true, "enabled": true},
                        {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Afonso Ferreirinha)", "shown": true, "enabled": true}
                    ]}),
                    other => panic!("unexpected ui_find {other:?}"),
                },
                "inbox_respond" => {
                    respond_srv.fetch_add(1, Ordering::SeqCst);
                    panic!("inbox_respond must never be called on apply: false")
                }
                "ui_press" => {
                    press_srv.fetch_add(1, Ordering::SeqCst);
                    panic!("ui_press must never be called on apply: false")
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let preview = trade::trade_offer(&json!({
            "action": "accept",
            "index": 0,
            "message_id": "500:1",
            "apply": false
        }))
        .unwrap();
        assert_eq!(preview["applied"], json!(false));
        assert_eq!(preview["dry_run"], json!(true));
        assert_eq!(preview["via"], json!("inbox_option"));
        assert_eq!(preview["option_label"], json!(accept_lbl));
        assert_eq!(preview["option_index"], json!(2));
        assert_eq!(preview["index"], json!(0));
        assert_eq!(preview["message_id"], json!("500:1"));
        assert_eq!(preview["closed"], json!(false));
        assert_eq!(preview["pressed"], Value::Null);
        assert_eq!(preview["offer"]["club"], json!("Santa Clara"));
        assert_eq!(respond_calls.load(Ordering::SeqCst), 0);
        assert_eq!(press_calls.load(Ordering::SeqCst), 0);
        crate::tools::assert_reply_declared("game_trade_offer", &preview);
    }
}

#[test]
fn trade_offer_counteroffer_reply_accept_apply_en_verifies_responded_readback() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    };

    let card_open = Arc::new(AtomicBool::new(true));
    let responded = Arc::new(AtomicBool::new(false));
    let post_dispatch_reads = Arc::new(AtomicU32::new(0));
    let respond_calls = Arc::new(AtomicU32::new(0));

    let card_open_srv = card_open.clone();
    let responded_srv = responded.clone();
    let post_reads_srv = post_dispatch_reads.clone();
    let respond_srv = respond_calls.clone();

    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let panels = if card_open_srv.load(Ordering::SeqCst) {
                    vec![OFFER_TOOL]
                } else {
                    vec!["PortalMessagesTool"]
                };
                json!({"phase": "in_game", "open_panels": panels})
            }
            "ui_bindings" => json!({
                "records": [
                    {"path": "x.NewsResponseOptionalButtons1.items0.0.Action", "record": {"ActionTitle": "Negotiate Offer", "ActionResponseValue": 1_852_272_231_i64}}
                ]
            }),
            "inbox_list" => {
                let is_responded = if responded_srv.load(Ordering::SeqCst) {
                    // Simulate eventual consistency: first read still false, second read true.
                    post_reads_srv.fetch_add(1, Ordering::SeqCst) >= 1
                } else {
                    false
                };
                json!({
                    "partial": false,
                    "messages": [{
                        "index": 0,
                        "id": "600:1",
                        "title": "Santa Clara respond to counteroffer for Afonso Ferreirinha",
                        "body": "Santa Clara have improved their offer for Afonso Ferreirinha.",
                        "can_respond": !is_responded,
                        "responded": is_responded
                    }]
                })
            }
            "inbox_options" => json!({
                "index": 0,
                "can_respond": true,
                "responded": false,
                "note": null,
                "options": [
                    {"index": 0, "label": "View Offer", "action_id": 6, "response_id": -1, "response_value": -1, "disabled": false, "simple": false, "needs_popup": false, "needs_navigation": true, "requires_confirmation": false, "dispatchable": false},
                    {"index": 1, "label": "Reject", "action_id": -1, "response_id": 1, "response_value": 1, "disabled": false, "simple": true, "needs_popup": false, "needs_navigation": false, "requires_confirmation": false, "dispatchable": true},
                    {"index": 2, "label": "Accept", "action_id": -1, "response_id": 1, "response_value": 2, "disabled": false, "simple": true, "needs_popup": false, "needs_navigation": false, "requires_confirmation": false, "dispatchable": true}
                ]
            }),
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(OFFER_TOOL), _) => json!({"matches": [
                    {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/offer")) => json!({"matches": [
                    {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": "Negotiate Offer", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                    {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": "Santa Clara", "shown": true, "enabled": true},
                    {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Afonso Ferreirinha)", "shown": true, "enabled": true}
                ]}),
                (Some(BACK_BUTTON), _) => json!({"matches": [
                    {"path": "0/bar/back", "name": BACK_BUTTON, "type": "SIButton", "shown": true, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/bar/back"));
                card_open_srv.store(false, Ordering::SeqCst);
                json!({"pressed": true})
            }
            "inbox_respond" => {
                assert!(
                    !card_open_srv.load(Ordering::SeqCst),
                    "card closed before dispatch"
                );
                assert_eq!(request["index"], json!(0));
                assert_eq!(request["option_index"], json!(2));
                assert_eq!(request["confirm"], json!(true));
                assert_eq!(request["accept_confirmation"], json!(true));
                respond_srv.fetch_add(1, Ordering::SeqCst);
                responded_srv.store(true, Ordering::SeqCst);
                json!({"dispatched": true, "responded": true, "can_respond": false, "verified": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let accepted = trade::trade_offer(&json!({
        "action": "accept",
        "index": 0,
        "message_id": "600:1",
        "apply": true
    }))
    .unwrap();
    assert_eq!(accepted["applied"], json!(true));
    assert_eq!(accepted["via"], json!("inbox_option"));
    assert_eq!(accepted["pressed"], json!("Accept"));
    assert_eq!(accepted["option_label"], json!("Accept"));
    assert_eq!(accepted["option_index"], json!(2));
    assert_eq!(accepted["index"], json!(0));
    assert_eq!(accepted["message_id"], json!("600:1"));
    assert_eq!(accepted["closed"], json!(true));
    assert_eq!(accepted["message"]["responded"], json!(true));
    assert_eq!(respond_calls.load(Ordering::SeqCst), 1);
    assert!(!card_open.load(Ordering::SeqCst));
    assert!(post_dispatch_reads.load(Ordering::SeqCst) >= 2);
    crate::tools::assert_reply_declared("game_trade_offer", &accepted);
}

#[test]
fn trade_offer_counteroffer_reply_accept_apply_pt_with_reindexed_message_id() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    };

    let card_open = Arc::new(AtomicBool::new(true));
    let responded = Arc::new(AtomicBool::new(false));
    let respond_calls = Arc::new(AtomicU32::new(0));

    let card_open_srv = card_open.clone();
    let responded_srv = responded.clone();
    let respond_srv = respond_calls.clone();

    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let panels = if card_open_srv.load(Ordering::SeqCst) {
                    vec![OFFER_TOOL]
                } else {
                    vec!["PortalMessagesTool"]
                };
                json!({"phase": "in_game", "open_panels": panels})
            }
            "ui_bindings" => json!({
                "records": [
                    {"path": "x.NewsResponseOptionalButtons1.items0.0.Action", "record": {"ActionTitle": "Negociar Proposta", "ActionResponseValue": 1_852_272_231_i64}}
                ]
            }),
            "inbox_list" => {
                let is_responded = responded_srv.load(Ordering::SeqCst);
                json!({
                    "partial": false,
                    "messages": [
                        {
                            "index": 0,
                            "id": "700:0",
                            "title": "Relatório de treino",
                            "body": "Resumo semanal.",
                            "can_respond": false,
                            "responded": false
                        },
                        {
                            "index": 1,
                            "id": "700:7",
                            "title": "Santa Clara responde à contraproposta por Afonso Ferreirinha",
                            "body": "O Santa Clara apresentou nova resposta por Afonso Ferreirinha.",
                            "can_respond": !is_responded,
                            "responded": is_responded
                        }
                    ]
                })
            }
            "inbox_options" => {
                assert_eq!(request["index"], json!(1), "resolved by stable message_id");
                json!({
                    "index": 1,
                    "can_respond": true,
                    "responded": false,
                    "note": null,
                    "options": [
                        {"index": 0, "label": "Ver Prop.", "action_id": 6, "response_id": -1, "response_value": -1, "disabled": false, "simple": false, "needs_popup": false, "needs_navigation": true, "requires_confirmation": false, "dispatchable": false},
                        {"index": 1, "label": "Rejeitar", "action_id": -1, "response_id": 1, "response_value": 1, "disabled": false, "simple": true, "needs_popup": false, "needs_navigation": false, "requires_confirmation": false, "dispatchable": true},
                        {"index": 2, "label": "Aceitar", "action_id": -1, "response_id": 1, "response_value": 2, "disabled": false, "simple": true, "needs_popup": false, "needs_navigation": false, "requires_confirmation": false, "dispatchable": true}
                    ]
                })
            }
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(OFFER_TOOL), _) => json!({"matches": [
                    {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/offer")) => json!({"matches": [
                    {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": "Negociar Proposta", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                    {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": "Santa Clara", "shown": true, "enabled": true},
                    {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Afonso Ferreirinha)", "shown": true, "enabled": true}
                ]}),
                (Some(BACK_BUTTON), _) => json!({"matches": [
                    {"path": "0/bar/back", "name": BACK_BUTTON, "type": "SIButton", "shown": true, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/bar/back"));
                card_open_srv.store(false, Ordering::SeqCst);
                json!({"pressed": true})
            }
            "inbox_respond" => {
                assert_eq!(request["index"], json!(1));
                assert_eq!(request["option_index"], json!(2));
                respond_srv.fetch_add(1, Ordering::SeqCst);
                responded_srv.store(true, Ordering::SeqCst);
                json!({"dispatched": true, "responded": true, "can_respond": false, "verified": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    // Caller passes stale index 0, but message_id "700:7" resolves to index 1.
    let accepted = trade::trade_offer(&json!({
        "action": "accept",
        "index": 0,
        "message_id": "700:7",
        "apply": true
    }))
    .unwrap();
    assert_eq!(accepted["applied"], json!(true));
    assert_eq!(accepted["via"], json!("inbox_option"));
    assert_eq!(accepted["pressed"], json!("Aceitar"));
    assert_eq!(accepted["option_label"], json!("Aceitar"));
    assert_eq!(accepted["index"], json!(1));
    assert_eq!(accepted["message_id"], json!("700:7"));
    assert_eq!(accepted["message"]["responded"], json!(true));
    assert_eq!(respond_calls.load(Ordering::SeqCst), 1);
    crate::tools::assert_reply_declared("game_trade_offer", &accepted);
}

#[test]
fn trade_offer_accept_refuses_when_neither_card_nor_inbox_has_accept() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    };

    for (card_action, board_lbl, view_lbl, withdraw_lbl) in [
        (
            "Negotiate Offer",
            "Interact with Board",
            "View Offer",
            "Withdraw",
        ),
        (
            "Negociar Proposta",
            "Interagir com a Direcção",
            "Ver Prop.",
            "Desistir",
        ),
    ] {
        let respond_calls = Arc::new(AtomicU32::new(0));
        let respond_srv = respond_calls.clone();
        let card_s = card_action.to_string();
        let board_s = board_lbl.to_string();
        let view_s = view_lbl.to_string();
        let withdraw_s = withdraw_lbl.to_string();

        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let result = match request["op"].as_str().unwrap() {
                "game_state" => json!({"phase": "in_game", "open_panels": [OFFER_TOOL]}),
                "ui_bindings" => json!({
                    "records": [
                        {"path": "x.NewsResponseOptionalButtons1.items0.0.Action", "record": {"ActionTitle": card_s, "ActionResponseValue": 1_852_272_231_i64}}
                    ]
                }),
                "inbox_list" => json!({
                    "partial": false,
                    "messages": [{
                        "index": 0,
                        "id": "800:1",
                        "title": "Rosario Central willing to discuss deal for Franco Cervi",
                        "body": "Rosario Central are willing to discuss a deal for Franco Cervi.",
                        "can_respond": true,
                        "responded": false
                    }]
                }),
                "inbox_options" => json!({
                    "index": 0,
                    "can_respond": true,
                    "responded": false,
                    "note": null,
                    "options": [
                        {"index": 0, "label": board_s, "action_id": 19, "response_id": -1, "response_value": -2, "disabled": false, "simple": false, "needs_popup": false, "needs_navigation": true, "requires_confirmation": false, "dispatchable": false},
                        {"index": 1, "label": view_s, "action_id": 6, "response_id": -1, "response_value": -1, "disabled": false, "simple": false, "needs_popup": false, "needs_navigation": true, "requires_confirmation": false, "dispatchable": false},
                        {"index": 2, "label": withdraw_s, "action_id": -1, "response_id": 1, "response_value": 3, "disabled": false, "simple": true, "needs_popup": false, "needs_navigation": false, "requires_confirmation": false, "dispatchable": true}
                    ]
                }),
                "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                    (Some(OFFER_TOOL), _) => json!({"matches": [
                        {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                    ]}),
                    (None, Some("0/offer")) => json!({"matches": [
                        {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": card_s, "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                        {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": "Rosario Central", "shown": true, "enabled": true},
                        {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Franco Cervi)", "shown": true, "enabled": true}
                    ]}),
                    other => panic!("unexpected ui_find {other:?}"),
                },
                "inbox_respond" => {
                    respond_srv.fetch_add(1, Ordering::SeqCst);
                    panic!("inbox_respond must never be called without an accept option")
                }
                op => panic!("unexpected op {op}"),
            };
            json!({"id": id_of(line), "ok": true, "result": result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        for apply in [false, true] {
            let err = trade::trade_offer(&json!({
                "action": "accept",
                "index": 0,
                "message_id": "800:1",
                "apply": apply
            }))
            .unwrap_err();
            assert_eq!(err.code, Code::InvalidArgument);
            assert!(
                err.message.contains("no accept option"),
                "got {}",
                err.message
            );
        }
        assert_eq!(respond_calls.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn trade_offer_accept_refuses_when_index_and_message_id_omitted() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => json!({"phase": "in_game", "open_panels": [OFFER_TOOL]}),
            "ui_bindings" => json!({
                "records": [
                    {"path": "x.NewsResponseOptionalButtons1.items0.0.Action", "record": {"ActionTitle": "Negotiate Offer", "ActionResponseValue": 1_852_272_231_i64}}
                ]
            }),
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(OFFER_TOOL), _) => json!({"matches": [
                    {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/offer")) => json!({"matches": [
                    {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": "Negotiate Offer", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                    {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": "Santa Clara", "shown": true, "enabled": true},
                    {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Afonso Ferreirinha)", "shown": true, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            op => panic!("unexpected op {op} (must not probe inbox without index/message_id)"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    for apply in [false, true] {
        let err = trade::trade_offer(&json!({
            "action": "accept",
            "apply": apply
        }))
        .unwrap_err();
        assert_eq!(err.code, Code::InvalidArgument);
        assert!(
            err.message.contains("the offer shows no \"accept\" action"),
            "got {}",
            err.message
        );
    }
}

#[test]
fn trade_offer_accept_refuses_when_message_id_shifted_before_dispatch() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    };

    let card_open = Arc::new(AtomicBool::new(true));
    let shifted = Arc::new(AtomicBool::new(false));
    let respond_calls = Arc::new(AtomicU32::new(0));

    let card_open_srv = card_open.clone();
    let shifted_srv = shifted.clone();
    let respond_srv = respond_calls.clone();

    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let panels = if card_open_srv.load(Ordering::SeqCst) {
                    vec![OFFER_TOOL]
                } else {
                    vec!["PortalMessagesTool"]
                };
                json!({"phase": "in_game", "open_panels": panels})
            }
            "ui_bindings" => json!({
                "records": [
                    {"path": "x.NewsResponseOptionalButtons1.items0.0.Action", "record": {"ActionTitle": "Negotiate Offer", "ActionResponseValue": 1_852_272_231_i64}}
                ]
            }),
            "inbox_list" => {
                if shifted_srv.load(Ordering::SeqCst) {
                    // A new message arrived at index 0 right before dispatch, pushing 900:1 to index 1!
                    json!({
                        "partial": false,
                        "messages": [
                            {
                                "index": 0,
                                "id": "900:99",
                                "title": "Another club offer for a different player",
                                "body": "New offer arrived.",
                                "can_respond": true,
                                "responded": false
                            },
                            {
                                "index": 1,
                                "id": "900:1",
                                "title": "Santa Clara respond to counteroffer for Afonso Ferreirinha",
                                "body": "Santa Clara have improved their offer for Afonso Ferreirinha.",
                                "can_respond": true,
                                "responded": false
                            }
                        ]
                    })
                } else {
                    json!({
                        "partial": false,
                        "messages": [{
                            "index": 0,
                            "id": "900:1",
                            "title": "Santa Clara respond to counteroffer for Afonso Ferreirinha",
                            "body": "Santa Clara have improved their offer for Afonso Ferreirinha.",
                            "can_respond": true,
                            "responded": false
                        }]
                    })
                }
            }
            "inbox_options" => json!({
                "index": 0,
                "can_respond": true,
                "responded": false,
                "note": null,
                "options": [
                    {"index": 0, "label": "View Offer", "action_id": 6, "response_id": -1, "response_value": -1, "disabled": false, "simple": false, "needs_popup": false, "needs_navigation": true, "requires_confirmation": false, "dispatchable": false},
                    {"index": 1, "label": "Accept", "action_id": -1, "response_id": 1, "response_value": 2, "disabled": false, "simple": true, "needs_popup": false, "needs_navigation": false, "requires_confirmation": false, "dispatchable": true}
                ]
            }),
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(OFFER_TOOL), _) => json!({"matches": [
                    {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/offer")) => json!({"matches": [
                    {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": "Negotiate Offer", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                    {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": "Santa Clara", "shown": true, "enabled": true},
                    {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Afonso Ferreirinha)", "shown": true, "enabled": true}
                ]}),
                (Some(BACK_BUTTON), _) => json!({"matches": [
                    {"path": "0/bar/back", "name": BACK_BUTTON, "type": "SIButton", "shown": true, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/bar/back"));
                card_open_srv.store(false, Ordering::SeqCst);
                shifted_srv.store(true, Ordering::SeqCst);
                json!({"pressed": true})
            }
            "inbox_respond" => {
                respond_srv.fetch_add(1, Ordering::SeqCst);
                panic!("inbox_respond must never fire after message_id shifted")
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());
    let err = trade::trade_offer(&json!({
        "action": "accept",
        "index": 0,
        "message_id": "900:1",
        "apply": true
    }))
    .unwrap_err();
    assert_eq!(err.code, Code::PreconditionFailed);
    assert!(err.message.contains("shifted"), "got {}", err.message);
    assert_eq!(respond_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn trade_offer_card_level_accept_respects_apply_flag() {
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    };

    let open = Arc::new(AtomicBool::new(true));
    let presses = Arc::new(AtomicU32::new(0));
    let open_srv = open.clone();
    let presses_srv = presses.clone();

    let server = ScriptedServer::start(move |line| {
        let request: Value = serde_json::from_str(line).unwrap();
        let result = match request["op"].as_str().unwrap() {
            "game_state" => {
                let panels = if open_srv.load(Ordering::SeqCst) {
                    vec![OFFER_TOOL]
                } else {
                    vec!["PortalScreen"]
                };
                json!({"phase": "in_game", "open_panels": panels})
            }
            "ui_bindings" => json!({
                "records": [
                    {"path": "x.NewsResponseOptionalButtons1.items0.0.Action", "record": {"ActionTitle": "Accept Offer", "ActionResponseValue": 1_852_268_912_i64}},
                    {"path": "x.NewsResponseOptionalButtons1.items0.1.Action", "record": {"ActionTitle": "Reject Offer", "ActionResponseValue": 1_852_273_258_i64}}
                ]
            }),
            "ui_find" => match (request["name"].as_str(), request["under"].as_str()) {
                (Some(OFFER_TOOL), _) => json!({"matches": [
                    {"path": "0/offer", "name": OFFER_TOOL, "type": "Panel", "shown": true, "enabled": true}
                ]}),
                (None, Some("0/offer")) => json!({"matches": [
                    {"path": "0/offer/a1", "name": "text", "type": "SIText", "text": "Accept Offer", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                    {"path": "0/offer/a2", "name": "text", "type": "SIText", "text": "Reject Offer", "shown": true, "enabled": true, "ancestors": ["TitleFrame", "StandardButton"]},
                    {"path": "0/offer/club", "name": "club-player-text", "type": "SIText", "text": "Stoke", "shown": true, "enabled": true},
                    {"path": "0/offer/player", "name": "player-text", "type": "SIText", "text": "(Lawrence Ennali)", "shown": true, "enabled": true}
                ]}),
                other => panic!("unexpected ui_find {other:?}"),
            },
            "ui_press" => {
                assert_eq!(request["path"], json!("0/offer/a1"));
                presses_srv.fetch_add(1, Ordering::SeqCst);
                open_srv.store(false, Ordering::SeqCst);
                json!({"pressed": true})
            }
            op => panic!("unexpected op {op}"),
        };
        json!({"id": id_of(line), "ok": true, "result": result}).to_string()
    });
    let _env = BridgeEnv::set(server.addr());

    let reject_preview = trade::trade_offer(&json!({"action": "reject", "apply": false})).unwrap();
    assert_eq!(reject_preview["applied"], json!(false));
    assert_eq!(reject_preview["dry_run"], json!(true));
    assert_eq!(reject_preview["via"], json!("card"));
    assert_eq!(reject_preview["action"], json!("reject"));
    assert_eq!(reject_preview["action_label"], json!("Reject Offer"));
    assert_eq!(reject_preview["pressed"], Value::Null);
    assert_eq!(presses.load(Ordering::SeqCst), 0);
    assert!(open.load(Ordering::SeqCst));
    crate::tools::assert_reply_declared("game_trade_offer", &reject_preview);

    let preview = trade::trade_offer(&json!({"action": "accept", "apply": false})).unwrap();
    assert_eq!(preview["applied"], json!(false));
    assert_eq!(preview["dry_run"], json!(true));
    assert_eq!(preview["via"], json!("card"));
    assert_eq!(preview["action_label"], json!("Accept Offer"));
    assert_eq!(preview["pressed"], Value::Null);
    assert_eq!(presses.load(Ordering::SeqCst), 0);
    assert!(open.load(Ordering::SeqCst));
    crate::tools::assert_reply_declared("game_trade_offer", &preview);

    let applied = trade::trade_offer(&json!({"action": "accept", "apply": true})).unwrap();
    assert_eq!(applied["applied"], json!(true));
    assert_eq!(applied["via"], json!("card"));
    assert_eq!(applied["pressed"], json!("Accept Offer"));
    assert_eq!(applied["closed"], json!(true));
    assert_eq!(presses.load(Ordering::SeqCst), 1);
    assert!(!open.load(Ordering::SeqCst));
    crate::tools::assert_reply_declared("game_trade_offer", &applied);
}

mod bug_history;

mod contract_cards;
mod issue158;

/// A choice row's dropdown on a contract card, scripted: pressing the row's dropdown toggles the
/// floating menu, and picking an entry changes the row's value while leaving the menu open (as
/// the game does live 2026-12-24). `set_value` must close the menu so the next read can open it.
mod set_choice {
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};

    use super::*;
    use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

    struct Choice {
        open: bool,
        value: &'static str,
    }

    fn el(path: &str, kind: &str, name: Option<&str>, text: Option<&str>) -> Value {
        json!({
            "path": path, "type": kind, "name": name, "text": text,
            "shown": true, "enabled": true, "children": 0, "ancestors": [], "classes": [],
        })
    }

    fn elements(choice: &Choice) -> Vec<Value> {
        let mut out = vec![
            el(
                "0/row/l",
                "SIText",
                Some(TERM_LABEL),
                Some("Contract Status"),
            ),
            el(
                "0/row/d",
                "SIDropdown",
                Some("inputs-combobox-default-default"),
                None,
            ),
            el("0/row/d/value", "SIText", Some("text"), Some(choice.value)),
        ];
        if choice.open {
            out.push(el("0/menu", "VisualElement", Some("FloatingElement"), None));
            out.push(el("0/menu/0/t", "SIText", Some("text"), Some("Senior")));
            out.push(el("0/menu/1/t", "SIText", Some("text"), Some("Designated")));
        }
        out
    }

    fn row(choice: &Choice) -> contract_terms::Row {
        contract_terms::Row {
            path: "0/row".into(),
            label: "Contract Status".into(),
            section: "main",
            elements: elements(choice).iter().map(Element::parse).collect(),
        }
    }

    fn server() -> (ScriptedServer, Arc<Mutex<Choice>>) {
        let state = Arc::new(Mutex::new(Choice {
            open: false,
            value: "Designated",
        }));
        let shared = state.clone();
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            let mut choice = shared.lock().unwrap();
            let path = request["path"].as_str().unwrap_or_default().to_string();
            let result = match request["op"].as_str().unwrap() {
                "ui_find" => crate::game::ui::fake::find(&elements(&choice), &request),
                "ui_press" => {
                    if path == "0/row/d" {
                        choice.open = !choice.open;
                    } else if path == "0/menu/0/t" {
                        choice.value = "Senior";
                    } else if path == "0/menu/1/t" {
                        choice.value = "Designated";
                    }
                    json!({ "dispatched": true })
                }
                op => panic!("unexpected op {op}"),
            };
            json!({ "id": id_of(line), "ok": true, "result": result }).to_string()
        });
        (server, state)
    }

    #[test]
    fn setting_a_choice_closes_the_menu_so_the_next_read_can_open_it() {
        let (server, state) = server();
        let _env = BridgeEnv::set(server.addr());
        let initial = row(&state.lock().unwrap());
        let updated =
            contract_terms::set_value(&initial, &contract_terms::TermValue::Option(0)).unwrap();
        assert_eq!(updated.reading()["value"], json!("Senior"));
        assert!(
            !state.lock().unwrap().open,
            "the choice menu was left open after picking an entry"
        );
        let updated =
            contract_terms::set_value(&updated, &contract_terms::TermValue::Option(1)).unwrap();
        assert_eq!(updated.reading()["value"], json!("Designated"));
        assert!(!state.lock().unwrap().open);
    }
}
