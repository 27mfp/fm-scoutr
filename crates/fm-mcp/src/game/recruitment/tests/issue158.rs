use super::*;
use crate::game::bridge::tests::{BridgeEnv, ScriptedServer, id_of};

#[test]
fn nonremovable_main_terms_keep_their_own_dropdowns_in_both_languages() {
    for (playing, start) in [
        ("Playing Time", "Start Date"),
        ("Tempo de jogo", "Data de início"),
    ] {
        let mk = |path: &str, name: &str, content: Option<&str>, anc: &[&str]| json!({"path":path, "name":name, "text":content, "ancestors":anc,"shown":true,"enabled":true});
        let mut elements = Vec::new();
        for (i, (container, label, choice)) in [
            ("playing-time-term", playing, "A"),
            ("start-date-term", start, "B"),
        ]
        .into_iter()
        .enumerate()
        {
            let path = format!("0/card/{i}");
            elements.extend([
                mk(&path, container, None, &[]),
                mk(
                    &format!("{path}/label"),
                    "primary-text",
                    Some(label),
                    &[container],
                ),
                mk(
                    &format!("{path}/choice"),
                    "inputs-combobox-default-default",
                    None,
                    &[container],
                ),
                mk(
                    &format!("{path}/choice/value"),
                    "text",
                    Some(choice),
                    &[container],
                ),
            ]);
        }
        let server = ScriptedServer::start(move |line| {
            let request: Value = serde_json::from_str(line).unwrap();
            assert_eq!(request["op"], "ui_find");
            json!({"id":id_of(line),"ok":true,"result":crate::game::ui::fake::find(&elements,&request)}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        let rows = contract_terms::rows("0/card").unwrap();
        assert_eq!(rows.len(), 2);
        for (i, label, value) in [(0, playing, "A"), (1, start, "B")] {
            assert_eq!(rows[i].label, label);
            assert_eq!(rows[i].reading()["value"], value);
            assert_eq!(rows[i].reading()["removable"], false);
        }
    }
}

fn outgoing_fixture(player: &str, term: &str, display: &str, shop: &str) -> Vec<Element> {
    vec![
        text(
            "c/options/btn",
            Some("text"),
            shop,
            &["TitleFrame", "StandardButton"],
        ),
        text(
            "c/receive/title",
            Some("items-to-be-received-text"),
            "R",
            &[],
        ),
        text(
            "c/misc/title",
            Some("assistant-recommendation-label"),
            "Advice",
            &[],
        ),
        text("c/misc/value", None, display, &["combobox"]),
        text("c/give/title", Some("items-offered-text"), "G", &[]),
        text("c/give/club", Some("text"), "Houston", &[]),
        text("c/give/who/label", Some("primary-text"), "Player", &[]),
        text("c/give/who/value", Some("text"), player, &[]),
        text("c/give/min/label", Some("primary-text"), term, &[]),
        text("c/give/min/combo/value", None, display, &["combobox"]),
    ]
}
#[test]
fn mls_minimum_is_bound_to_the_outgoing_player_and_the_unique_offered_euro_row() {
    for (term, display, shop) in [
        ("Minimum Value of Offers", "€400K", "Instigate Trade"),
        (
            "Valor mínimo das propostas de outros clubes",
            "400m €",
            "Fomentar o negócio",
        ),
    ] {
        let mut elems = outgoing_fixture("Duncan McGuire", term, display, shop);
        let spec = trade::TradeMinimum {
            player: "Duncan McGuire",
            term,
            euros: 400_000,
        };
        assert_eq!(
            trade::minimum_row(&elems, spec),
            Some(("c/give/min".into(), 400_000))
        );
        assert_eq!(
            trade::minimum_row(
                &elems,
                trade::TradeMinimum {
                    player: "Other",
                    ..spec
                }
            ),
            None
        );
        assert_eq!(
            trade::minimum_row(
                &elems,
                trade::TradeMinimum {
                    term: "Player",
                    ..spec
                }
            ),
            None
        );
        let value = elems.last().unwrap().clone();
        elems.push(value);
        assert_eq!(trade::minimum_row(&elems, spec), None);
        let mut elems = outgoing_fixture("Duncan McGuire", term, display, shop);
        elems.last_mut().unwrap().path = "c/give/another/value".into();
        assert_eq!(trade::minimum_row(&elems, spec), None);
        let elems = outgoing_fixture("Duncan McGuire", term, "$400K", shop);
        assert_eq!(trade::minimum_row(&elems, spec), None);
    }
}
#[test]
fn fee_cannot_silently_shop_a_player_at_zero_or_set_an_unrelated_trade() {
    assert!(trade::trade_offer(&json!({"action":"shop","fee":1000})).is_err());
    assert!(
        trade::trade_offer(&json!({"action":"shop","minimum_value":{"term":"Minimum","euros":42}}))
            .is_err()
    );
    assert!(
        trade::trade_offer(
            &json!({"action":"reject","minimum_value":{"player":"P","term":"Minimum","euros":42}})
        )
        .is_err()
    );
}

#[test]
fn mls_minimum_validates_field_receipt_and_fresh_visible_value_not_a_sibling() {
    let want = trade::TradeMinimum {
        player: "Duncan McGuire",
        term: "Valor mínimo das propostas de outros clubes",
        euros: 500_000,
    };
    for (field_value, display, expect_ok) in [
        (500_000, "500m €", true),
        (400_000, "500m €", false),
        (500_000, "400m €", false),
    ] {
        let start = outgoing_fixture(want.player, want.term, "400m €", "Fomentar o negócio");
        let after = outgoing_fixture(want.player, want.term, display, "Fomentar o negócio");
        let server = ScriptedServer::start(move |line| {
            let q: Value = serde_json::from_str(line).unwrap();
            let result = match q["op"].as_str() {
                Some("ui_find") if q["type"] == "SILongField" => {
                    assert_eq!(q["under"], "c/give/min");
                    json!({"complete":true,"matches":[{"path":"c/give/min/combo/input","enabled":true}]})
                }
                Some("ui_set_value") => {
                    assert_eq!(q["path"], "c/give/min/combo/input");
                    assert_eq!(q["value"], 500_000);
                    json!({"path":q["path"],"field":"FMCombobox","value":field_value})
                }
                Some("ui_find") if q["type"] == "SIText" && q["under"] == "c" => {
                    json!({"complete":true,"matches":after.iter().map(|el| json!({"path":el.path,"name":el.name,"text":el.text,"ancestors":el.ancestors,"shown":true,"enabled":true})).collect::<Vec<_>>()})
                }
                other => panic!("a failed check must never press a button: {other:?}"),
            };
            json!({"id":id_of(line),"ok":true,"result":result}).to_string()
        });
        let _env = BridgeEnv::set(server.addr());
        assert_eq!(trade::set_minimum("c", &start, want).is_ok(), expect_ok);
    }
}
