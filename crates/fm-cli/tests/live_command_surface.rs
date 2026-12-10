//! Exercise the actual dispatch/help/guard entry point. The loopback port cannot host FM.
use serde_json::{Value, json};
use std::process::{Command, Output, Stdio};
fn fm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fm"))
        .args(args)
        .env("FM_BRIDGE_ADDR", "127.0.0.1:0")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn success(args: &[&str]) -> String {
    let o = fm(args);
    assert!(
        o.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn mutations_preview_without_the_game_even_with_yes() {
    for (args, tool, planned) in [
        (
            vec!["inbox", "--json", "mark", "007", "important", "--yes"],
            "game_inbox_mark",
            json!({"message_id":"007","action":"important"}),
        ),
        (
            vec!["tactic-slot", "2", "rename", "--name", "Team A", "--json"],
            "game_tactic_slot_manage",
            json!({"slot":2,"new_name":"Team A","action":"rename"}),
        ),
        (
            vec!["adverts", "remove", "First Team Assistant", "--json"],
            "game_staff_adverts_manage",
            json!({"action":"remove","advert":"First Team Assistant"}),
        ),
    ] {
        let v: Value = serde_json::from_str(&success(&args)).unwrap();
        assert_eq!(v["dry_run"], true);
        assert_eq!(v["applied"], false);
        assert_eq!(v["tool"], tool);
        assert_eq!(v["planned"], planned);
    }
    assert!(success(&["inbox", "mark", "008", "read", "--text"]).contains("dry_run: true"));
    for args in [
        vec!["inbox", "mark", "8", "fake"],
        vec!["tactic-slot", "0", "delete"],
        vec!["national", "pool", "--apply"],
    ] {
        assert_eq!(fm(&args).status.code(), Some(2));
    }
}

#[test]
fn new_help_and_completion_candidates_are_reachable_in_the_binary() {
    let inbox = success(&["help", "inbox"]);
    assert!(inbox.contains("--limit") && inbox.contains("mark <message-id>"));
    for c in ["adverts", "tactic-slot", "national", "completions"] {
        assert!(success(&[c, "--help"]).contains(c));
    }
    assert_eq!(
        success(&["__complete", "im", "inbox", "mark", "007"]),
        "important\n"
    );
    assert_eq!(
        success(&["__complete", "--gender=w", "catalog-players"]),
        "--gender=women\n"
    );
    for shell in ["bash", "fish", "zsh"] {
        assert!(success(&["completions", shell]).contains("__complete"));
    }
    assert!(success(&["completions", "fish"]).contains("-l apply"));
    assert_eq!(fm(&["completions", "invalid"]).status.code(), Some(2));
}
