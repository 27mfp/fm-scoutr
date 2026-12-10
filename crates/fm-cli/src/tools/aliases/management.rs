//! Strict adapters to the national-management and club tools. IDs stay strings, slots are
//! integers. The normal CallRequest executor owns previews, confirmations and output.
use super::*;

pub(super) fn parse(
    command: &str,
    options: &[String],
) -> Result<(CallRequest, Option<bool>), String> {
    let name = match command {
        "inbox" => "game_inbox_mark",
        "tactic-slot" => "game_tactic_slot_manage",
        "adverts" => "game_staff_adverts_manage",
        "national" => "game_national_pool_read",
        _ => return Err(format!("invalid live command {command}")),
    };
    let mut r = CallRequest {
        name: name.to_string(),
        ..Default::default()
    };
    let mut pos = Vec::new();
    let mut format = None;
    let mut new_name = None;
    let mut it = options.iter().map(String::as_str);
    while let Some(word) = it.next() {
        match word {
            "--apply" if !r.apply => r.apply = true,
            "--yes" | "-y" if !r.yes => r.yes = true,
            "--text" | "--json" if format.is_none() => format = Some(word == "--text"),
            "--name" if command == "tactic-slot" && new_name.is_none() => {
                new_name = Some(
                    it.next()
                        .filter(|s| !s.trim().is_empty() && !s.starts_with('-'))
                        .ok_or("--name needs a new tactic name")?,
                );
            }
            w if w.starts_with('-') || w.trim().is_empty() => {
                return Err(format!("unexpected argument {w:?}; see fm help {command}"));
            }
            w => pos.push(w),
        }
    }
    let mutating = match (command, pos.as_slice()) {
        ("inbox", ["mark", id, act @ ("read" | "unread" | "important")]) => {
            r.insert("message_id".into(), json!(id))?;
            r.insert("action".into(), json!(act))?;
            true
        }
        (
            "tactic-slot",
            [
                slot @ ("1" | "2" | "3"),
                act @ ("rename" | "duplicate" | "delete"),
            ],
        ) => {
            let n = slot.parse::<u8>().map_err(|_| "slot must be 1, 2 or 3")?;
            r.insert("slot".into(), json!(n))?;
            r.insert("action".into(), json!(act))?;
            match (*act, new_name) {
                ("rename", Some(s)) => r.insert("new_name".into(), json!(s))?,
                ("rename", None) => return Err("rename requires --name NEW".into()),
                (_, Some(_)) => return Err("--name applies only to rename".into()),
                _ => {}
            }
            true
        }
        ("adverts", [] | ["list"]) => {
            r.insert("action".into(), json!("list"))?;
            false
        }
        ("adverts", ["remove", title]) => {
            r.insert("action".into(), json!("remove"))?;
            r.insert("advert".into(), json!(title))?;
            true
        }
        ("national", [] | ["pool"] | ["squad"]) => {
            r.insert("view".into(), json!(pos.first().copied().unwrap_or("pool")))?;
            false
        }
        _ => {
            return Err(format!(
                "invalid arguments for {command}; see fm help {command}"
            ));
        }
    };
    if !mutating && (r.apply || r.yes) {
        return Err("--apply and --yes are only for changes".into());
    }
    Ok((r, format))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse_command(c: &str, args: &str) -> Result<(CallRequest, Option<bool>), String> {
        super::super::parse(
            c,
            &args
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>(),
        )
    }
    #[test]
    fn exact_types_and_defaults_match_engine_schema_and_write_guard() {
        for (c, args, name, v, writes) in [
            (
                "inbox",
                "mark 0017 unread --yes",
                "game_inbox_mark",
                json!({"action":"unread","message_id":"0017"}),
                true,
            ),
            (
                "inbox",
                "--limit 8",
                "game_inbox_list",
                json!({"limit":8}),
                false,
            ),
            (
                "tactic-slot",
                "1 rename --name Primary",
                "game_tactic_slot_manage",
                json!({"slot":1,"action":"rename","new_name":"Primary"}),
                true,
            ),
            (
                "tactic-slot",
                "3 duplicate",
                "game_tactic_slot_manage",
                json!({"slot":3,"action":"duplicate"}),
                true,
            ),
            (
                "adverts",
                "remove Physio",
                "game_staff_adverts_manage",
                json!({"action":"remove","advert":"Physio"}),
                true,
            ),
            (
                "adverts",
                "",
                "game_staff_adverts_manage",
                json!({"action":"list"}),
                false,
            ),
            (
                "national",
                "",
                "game_national_pool_read",
                json!({"view":"pool"}),
                false,
            ),
            (
                "national",
                "squad",
                "game_national_pool_read",
                json!({"view":"squad"}),
                false,
            ),
        ] {
            let (r, _) = parse_command(c, args).unwrap();
            assert_eq!(r.name, name);
            assert_eq!(r.engine_arguments(), v);
            assert_eq!(engine::requires_apply(name, &v), writes);
            let schema = engine::action(name).unwrap().input_schema;
            for k in v.as_object().unwrap().keys() {
                assert!(schema["properties"].get(k).is_some());
            }
        }
        let (r, out) = parse_command("inbox", "mark 7 important --apply --yes --json").unwrap();
        assert_eq!(r.engine_arguments()["apply"], true);
        assert!(r.yes);
        assert_eq!(out, Some(false));
        let (r, out) = super::super::parse(
            "adverts",
            &["remove".into(), "Assistant Coach".into(), "--text".into()],
        )
        .unwrap();
        assert_eq!(out, Some(true));
        assert_eq!(r.arguments["advert"], "Assistant Coach");
    }
    #[test]
    fn bad_shapes_are_refused_before_any_engine_call() {
        for (cmd, line) in [
            ("inbox", "mark 3 opened"),
            ("inbox", "mark 3 read --limit 5"),
            ("inbox", "mark"),
            ("tactic-slot", "0 delete"),
            ("tactic-slot", "2 rename"),
            ("tactic-slot", "1 delete --name Wrong"),
            ("tactic-slot", "2 rename --name --apply"),
            ("adverts", "list extra"),
            ("adverts", "remove"),
            ("adverts", "--apply"),
            ("national", "squad --apply"),
            ("national", "clubs"),
            ("national", "pool --json --text"),
            ("inbox", "mark 1 read --yes --yes"),
        ] {
            assert!(parse_command(cmd, line).is_err(), "{cmd} {line}");
        }
    }
}
