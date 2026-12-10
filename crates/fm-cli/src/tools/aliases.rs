//! Translate command-line vocabulary to the same guarded call as `fm tool`.
use super::*;
mod management;
const COMMANDS: &[&str] = &[
    "advance",
    "inbox",
    "standings",
    "staff-live",
    "lang",
    "search-live",
    "tactic-slot",
    "adverts",
    "national",
];
pub(super) fn recognizes(s: &str) -> bool {
    COMMANDS.contains(&s)
}

fn parse(command: &str, options: &[String]) -> Result<(CallRequest, Option<bool>), String> {
    if matches!(command, "tactic-slot" | "adverts" | "national")
        || (command == "inbox" && options.iter().any(|s| s == "mark"))
    {
        return management::parse(command, options);
    }
    let name = match command {
        "advance" => "game_advance",
        "inbox" => "game_inbox_list",
        "standings" => "game_standings_read",
        "staff-live" => "game_staff_read",
        "lang" => "game_preferences_set",
        "search-live" => "game_player_search",
        _ => return Err("unknown live command".into()),
    };
    let mut request = CallRequest {
        name: name.into(),
        ..Default::default()
    };
    let mut output = None;
    let mut it = options.iter();
    while let Some(flag) = it.next() {
        let s = flag.as_str();
        match s {
            "--json" | "--text" if output.is_none() => output = Some(s == "--text"),
            "--apply" if matches!(command, "advance" | "lang") && !request.apply => {
                request.apply = true
            }
            "--yes" | "-y" if matches!(command, "advance" | "lang") && !request.yes => {
                request.yes = true
            }
            "english" | "portuguese" if command == "lang" => {
                request.insert("language".into(), json!(s))?
            }
            _ => {
                let key = match (command, s) {
                    ("advance", "--days") => "days_or_times",
                    ("inbox", "--limit") => "limit",
                    ("standings", "--competition") => "competition",
                    ("staff-live", "--search") => "name",
                    ("search-live", "--filter") => "quick_filter",
                    _ => {
                        return Err(format!(
                            "invalid option {s:?} for {command}; see fm help {command}"
                        ));
                    }
                };
                let value = it
                    .next()
                    .filter(|v| !v.trim().is_empty() && !v.starts_with("--"))
                    .ok_or_else(|| format!("{s} needs a value"))?;
                let value = if matches!(key, "days_or_times" | "limit") {
                    let max = if key == "limit" { 200 } else { 50 };
                    let n = value
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (1..=max).contains(n))
                        .ok_or_else(|| format!("{s} takes an integer from 1 to {max}"))?;
                    json!(n)
                } else {
                    json!(value)
                };
                request.insert(key.into(), value)?;
                if key == "name" {
                    request.name = "game_staff_search".into();
                }
            }
        }
    }
    if command == "lang" && !request.arguments.contains_key("language") {
        return Err("fm lang needs english or portuguese".into());
    }
    // Clear explicitly: this works both before and after the MCP default is corrected.
    if command == "search-live"
        && request
            .arguments
            .get("quick_filter")
            .is_some_and(|v| v == "all")
    {
        request.insert("clear".into(), json!(true))?;
    }
    Ok((request, output))
}

pub(super) fn run(command: &str, args: &[String]) -> ExitCode {
    match parse(command, args) {
        Ok((request, output)) => execute_request(
            request,
            false,
            output.unwrap_or_else(crate::table::stdout_is_terminal),
        ),
        Err(error) => {
            fail!("{error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn verbs_map_to_the_registry_with_typed_arguments() {
        for (verb, opts, name, expected) in [
            (
                "advance",
                vec!["--days", "2", "--yes"],
                "game_advance",
                json!({"days_or_times":2}),
            ),
            (
                "inbox",
                vec!["--limit", "17"],
                "game_inbox_list",
                json!({"limit":17}),
            ),
            (
                "standings",
                vec!["--competition", "Liga Portugal"],
                "game_standings_read",
                json!({"competition":"Liga Portugal"}),
            ),
            ("staff-live", vec![], "game_staff_read", json!({})),
            (
                "staff-live",
                vec!["--search", "Alex"],
                "game_staff_search",
                json!({"name":"Alex"}),
            ),
            (
                "lang",
                vec!["portuguese"],
                "game_preferences_set",
                json!({"language":"portuguese"}),
            ),
            (
                "search-live",
                vec!["--filter", "all"],
                "game_player_search",
                json!({"quick_filter":"all","clear":true}),
            ),
        ] {
            let (r, _) = parse(verb, &args(&opts)).unwrap();
            assert_eq!(r.name, name);
            assert_eq!(r.engine_arguments(), expected);
            let tool = engine::action(name).unwrap();
            for key in r.arguments.keys() {
                assert!(tool.input_schema["properties"].get(key).is_some());
            }
        }
        let (r, out) = parse("lang", &args(&["--json", "english", "--apply", "--yes"])).unwrap();
        assert_eq!(out, Some(false));
        assert_eq!(r.engine_arguments()["apply"], true);
        assert!(engine::requires_apply("game_advance", &json!({})));
    }
    #[test]
    fn invalid_flags_do_not_reach_the_engine() {
        for (cmd, opt) in [
            ("advance", vec!["--days", "51"]),
            ("inbox", vec!["--apply"]),
            ("lang", vec!["french"]),
            ("inbox", vec!["--limit", "0"]),
            ("standings", vec!["--competition", "--json"]),
            ("staff-live", vec!["--text", "--json"]),
        ] {
            assert!(parse(cmd, &args(&opt)).is_err());
        }
    }
}
