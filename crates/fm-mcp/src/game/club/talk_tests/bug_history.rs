//! #184/#202: a folder choice has the same target via explicit or path syntax, with or without tooltip.
use super::*;
use crate::game::club::{TALK_MEETING_CARD, player_talk};
#[test]
fn player_talk_selects_only_the_requested_leaf_in_both_card_flows() {
    for (sub, label) in ["Promessa de reforço na defesa", "Tempo de jogo"]
        .into_iter()
        .enumerate()
    {
        for tooltips in [false, true] {
            for flow in [Opens::QuickChat, Opens::Meeting] {
                for path in [false, true] {
                    let (server, state) = talk_server_with(flow, tooltips);
                    let _env = BridgeEnv::set(server.addr());
                    let mut args =
                        json!({"player":"Nico Williams","topic":"Discutir Preocupações"});
                    if path {
                        args["topic"] = json!(format!("Discutir Preocupações > {label}"));
                    } else {
                        args["subtopic"] = json!(label);
                    }
                    let reply = player_talk(&args).unwrap();
                    assert_eq!(reply["subtopic"], label);
                    assert_eq!(reply["finished"], flow == Opens::QuickChat);
                    let expected = format!("0/menu/3/s{sub}/lbl");
                    let leaves: Vec<_> = pressed(&server)
                        .into_iter()
                        .filter(|s| s.starts_with("0/menu/3/s"))
                        .collect();
                    assert_eq!(leaves, [expected], "only the requested leaf is selected");
                    assert_eq!(
                        state.lock().unwrap().card,
                        (flow == Opens::Meeting).then_some(TALK_MEETING_CARD)
                    );
                }
            }
        }
    }
}
