//! #207/#208: choices address answers rather than decorative promises, and closure is not success.
use super::*;
#[test]
fn every_answer_path_ignores_the_badge_and_uses_the_terminal_inbox_evidence() {
    for first in 0..3 {
        for second in 0..2 {
            for resolved in [false, true] {
                let server = meeting_inbox_server(true, Some(resolved));
                let _env = BridgeEnv::set(server.addr());
                let reply = meeting(&json!({"choices":[first,second]})).unwrap();
                assert_eq!(
                    reply["transcript"][0]["chosen"]["label"],
                    ["Vou falar com ele.", "Elogio", "Calma"][first]
                );
                assert_eq!(
                    reply["transcript"][1]["chosen"]["label"],
                    ["Boa", "Má"][second]
                );
                assert_eq!(reply["closed"], true);
                assert_eq!(reply["concluded"], resolved);
                assert_eq!(
                    reply["ended_with"],
                    if resolved { "completed" } else { "exit" }
                );
            }
        }
    }
}

// #210: increasing polling indices never shorten a delay, spend beyond the remaining budget,
// or wrap when a bridge reports that processing is still in progress for a very long time.
#[test]
fn processing_backoff_is_monotone_and_never_overspends_the_time_budget() {
    let budget = SETTLE * 300;
    for step in 0..=302 {
        for fraction in [Duration::ZERO, SETTLE / 2] {
            let elapsed = SETTLE * step + fraction;
            let mut previous = Duration::ZERO;
            for poll in [0, 1, 2, 3, 4, 10, 31, 255, u32::MAX] {
                let delay = processing_delay(poll, elapsed);
                if elapsed >= budget {
                    assert!(delay.is_none());
                    continue;
                }
                let delay = delay.expect("time remains");
                assert!(delay >= previous && !delay.is_zero() && delay <= SETTLE * 5);
                assert!(elapsed + delay <= budget);
                previous = delay;
            }
        }
    }
}

// #207: these labels are badges in either locale. The same words inside an answer
// remain selectable unless the UI actually marks the element as a badge.
#[test]
fn language_or_markup_never_turns_a_badge_into_an_answer_or_vice_versa() {
    for (badge, sentence) in [
        ("Promessa", "Uma promessa que posso cumprir"),
        ("Promise", "I promise to improve"),
    ] {
        for (opening, closing) in [("", ""), ("<b>", "</b>"), ("<i>", "</i>")] {
            for structural in [false, true] {
                for (raw, is_label) in [(badge, true), (sentence, false), ("OK", false)] {
                    let ancestors = if structural {
                        vec!["NewsBadge", "StandardButton"]
                    } else {
                        vec!["StandardButton"]
                    };
                    let el = Element::parse(&json!({"ancestors":ancestors}));
                    assert_eq!(
                        is_meeting_badge(&el, &format!("{opening}{raw}{closing}")),
                        structural || is_label,
                        "{raw}"
                    );
                }
            }
        }
    }
}
