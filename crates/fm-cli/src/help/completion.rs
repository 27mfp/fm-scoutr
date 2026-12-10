//! One candidate engine for Bash, Zsh and Fish. Completing never opens the bridge, the
//! catalog, or saves; each shell keeps its own quoting and filename fallback.
use std::collections::BTreeSet;
use std::process::ExitCode;

const BASH: &str = r#"_fm() {
    local cur="${COMP_WORDS[COMP_CWORD]}" candidate
    COMPREPLY=()
    while IFS= read -r candidate; do
        COMPREPLY+=("$candidate")
    done < <(command fm __complete "$cur" "${COMP_WORDS[@]:1:COMP_CWORD-1}")
    if (( ${#COMPREPLY[@]} == 0 )); then compopt -o default 2>/dev/null || :; fi
}
complete -F _fm fm"#;
const ZSH: &str = r#"#compdef fm
_fm() {
    local -a prior choices
    if (( CURRENT > 2 )); then prior=("${(@)words[2,$((CURRENT-1))]}"); fi
    choices=("${(@f)$(command fm __complete "$PREFIX" "${prior[@]}")}")
    if [[ -n ${choices[1]} ]]; then compadd -a choices; else _files; fi
}
if [[ ${funcstack[1]} == _fm ]]; then _fm "$@"; else compdef _fm fm; fi"#;
const FISH: &str = r#"function __fm_candidates
    set -l words (commandline -opc)
    set -l cur (commandline -ct)
    if not set -q cur[1]
        set cur ''
    end
    if set -q argv[1]
        set cur "$argv[1]"
    end
    command fm __complete "$cur" $words[2..-1]
end
function __fm_no_matches
    set -l choices (__fm_candidates)
    not set -q choices[1]
end
function __fm_has_option
    set -l line (commandline -cp)
    if not set -q __fm_key; or test "$__fm_key" != "$line"
        set -g __fm_key "$line"
        set -g __fm_flags (__fm_candidates -)
    end
    contains -- "$argv[1]" $__fm_flags
end
complete -c fm -f -a '(__fm_candidates)'
complete -c fm -F -n __fm_no_matches"#;

// Fish treats a word beginning with '-' as an option rather than an argument candidate.
// Register its options natively, but ask the same candidate engine which apply at the cursor.
fn fish(usage: &str) -> String {
    use std::fmt::Write as _;
    let mut script = FISH.to_owned();
    let mut all = BTreeSet::from(["--version", "-V", "--help", "-h"]);
    for cmd in command_names(usage) {
        all.extend(flags(usage, cmd));
    }
    for flag in all {
        let (kind, word) = if let Some(long) = flag.strip_prefix("--") {
            ("-l", long)
        } else {
            ("-s", &flag[1..])
        };
        let req = if takes_value(flag) { " -r" } else { "" };
        let _ = write!(
            script,
            "\ncomplete -c fm {kind} {word}{req} -n '__fm_has_option {flag}'"
        );
    }
    script
}

pub(super) fn script(usage: &str, args: &[String]) -> ExitCode {
    let code = match args {
        [s] if s == "bash" => BASH.to_owned(),
        [s] if s == "zsh" => ZSH.to_owned(),
        [s] if s == "fish" => fish(usage),
        _ => return crate::usage_error(),
    };
    println!("{code}");
    ExitCode::SUCCESS
}

fn command_names(usage: &str) -> BTreeSet<&str> {
    super::commands(usage)
        .into_iter()
        .chain(fm_core::tables::IMPLEMENTED.iter().copied())
        .chain(["-V", "--version", "version", "--help", "-h"])
        .collect()
}

/// Only usage *syntax*, never flags mentioned in prose for a different command. Wrapped
/// continuation lines are part of the same synopsis. Table aliases use the table parser.
fn flags<'a>(usage: &'a str, command: &str) -> BTreeSet<&'a str> {
    let mut found = BTreeSet::from(["--help", "-h"]);
    let mut active = false;
    for line in usage.lines() {
        let syntax = if let Some(rest) = line.strip_prefix("  fm ") {
            let cmd = rest.split_whitespace().next().unwrap_or("");
            active = cmd == command;
            rest.split_once("  ").map_or(rest, |(args, _)| args)
        } else if active
            && line.starts_with("        ")
            && line.len() - line.trim_start().len() <= 12
        {
            line.trim()
        } else {
            active = false;
            continue;
        };
        if active {
            for word in syntax.split(|c: char| c.is_whitespace() || "[]|".contains(c)) {
                if word.starts_with("--") {
                    found.insert(word);
                }
            }
        }
    }
    if fm_core::tables::is_implemented(command) || matches!(command, "table" | "players") {
        found.extend(crate::args::accepts(command));
    }
    if found.contains("--yes") {
        found.insert("-y");
    }
    found
}

fn takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "--days"
            | "--limit"
            | "--competition"
            | "--search"
            | "--name"
            | "--filter"
            | "--args"
            | "--arg"
            | "--domain"
            | "--fog"
            | "--game-dir"
            | "--root"
            | "--set"
            | "--names"
            | "--offset"
            | "--season"
            | "--club"
            | "--position"
            | "--min-familiarity"
            | "--min-ca"
            | "--max-ca"
            | "--min-pa"
            | "--max-pa"
            | "--min-age"
            | "--max-age"
            | "--max-wage"
            | "--max-value"
            | "--contract-before"
            | "--gender"
            | "--sort"
            | "--saved-filter"
            | "--keep"
            | "--source"
            | "--table"
            | "--out"
            | "--journal"
            | "--preset"
            | "--uid"
    )
}

fn enum_values(flag: &str) -> Vec<&'static str> {
    match flag {
        "--fog" => vec!["on", "off"],
        "--gender" => vec!["men", "women"],
        "--sort" => vec!["name", "age", "ca", "pa", "value", "wage", "contract"],
        "--filter" => vec![
            "all",
            "transfer_listed",
            "loan_listed",
            "free_agents",
            "expired_contract",
            "expiring_contract",
            "no_work_permit",
            "homegrown",
            "eu",
            "non_eu",
            "unhappy",
            "two_footed",
            "goalkeepers",
            "defenders",
            "midfielders",
            "forwards",
        ],
        "--domain" => fm_mcp::engine::catalog()
            .into_iter()
            .map(|t| t.domain.slug())
            .collect(),
        _ => vec![],
    }
}

fn candidates(usage: &str, current: &str, previous: &[String]) -> Vec<String> {
    let matching = |all: Vec<&str>| -> Vec<String> {
        all.into_iter()
            .filter(|v| v.starts_with(current))
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    let Some((command, args)) = previous.split_first() else {
        return matching(command_names(usage).into_iter().collect());
    };
    if !command_names(usage).contains(command.as_str()) {
        return vec![];
    }
    if let Some((flag, start)) = current.split_once('=')
        && flags(usage, command).contains(flag)
        && takes_value(flag)
    {
        return enum_values(flag)
            .into_iter()
            .filter(|v| v.starts_with(start))
            .map(|v| format!("{flag}={v}"))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
    }
    let mut pending = None;
    let mut pos = Vec::new();
    for token in args {
        if pending.take().is_some() {
            continue;
        }
        if takes_value(token) {
            pending = Some(token.as_str());
        } else if !token.starts_with('-') {
            pos.push(token.as_str());
        }
    }
    if let Some(flag) = pending {
        return matching(enum_values(flag));
    }
    let mut offered = Vec::new();
    if current.starts_with('-') {
        let mut f = flags(usage, command);
        if command == "inbox" {
            if pos.first() == Some(&"mark") {
                f.remove("--limit");
            } else {
                for flag in ["--apply", "--yes", "-y"] {
                    f.remove(flag);
                }
            }
        }
        if command == "adverts" && pos.first() != Some(&"remove") {
            for flag in ["--apply", "--yes", "-y"] {
                f.remove(flag);
            }
        }
        if command == "tactic-slot" && !pos.contains(&"rename") {
            f.remove("--name");
        }
        offered.extend(f);
    } else {
        match (command.as_str(), pos.as_slice()) {
            ("completions", []) => offered.extend(["bash", "zsh", "fish"]),
            ("help", []) => offered.extend(command_names(usage)),
            ("inbox", []) => offered.push("mark"),
            ("inbox", ["mark", _]) => offered.extend(["read", "unread", "important"]),
            ("tactic-slot", []) => offered.extend(["1", "2", "3"]),
            ("tactic-slot", [_]) => offered.extend(["rename", "duplicate", "delete"]),
            ("adverts", []) => offered.extend(["list", "remove"]),
            ("national", []) => offered.extend(["pool", "squad"]),
            ("lang", []) => offered.extend(["english", "portuguese"]),
            ("saved-filters", []) => offered.push("remove"),
            ("presets", []) => offered.extend(["save", "remove"]),
            ("shortlist", [_]) => offered.extend(["add", "remove"]),
            ("notes", [_]) => offered.extend(["player", "club"]),
            ("tool", []) => offered.extend(fm_mcp::engine::catalog().into_iter().map(|t| t.name)),
            ("table", [_]) => offered.extend(fm_core::tables::IMPLEMENTED.iter().copied()),
            _ => {}
        }
    }
    matching(offered)
}

pub(super) fn emit(usage: &str, args: &[String]) -> ExitCode {
    if let Some((current, prev)) = args.split_first() {
        for candidate in candidates(usage, current, prev) {
            println!("{candidate}");
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    fn get(previous: &str, cur: &str) -> Vec<String> {
        candidates(
            crate::USAGE,
            cur,
            &previous
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        )
    }
    #[test]
    fn every_command_and_its_own_flags_are_completed() {
        let top = get("", "");
        for c in super::super::commands(crate::USAGE)
            .into_iter()
            .chain(fm_core::tables::IMPLEMENTED.iter().copied())
        {
            assert!(top.iter().any(|x| x == c), "{c}");
        }
        for (c, f) in [
            ("tool", "--args"),
            ("tool", "--pretty"),
            ("catalog-players", "--max-wage"),
            ("catalog-players", "--reverse"),
            ("patch", "--allow-borrowed-layout"),
            ("tui", "--live"),
            ("adverts remove", "--apply"),
            ("inbox mark", "--yes"),
            ("injuries", "--limit"),
            ("players", "--names"),
        ] {
            assert!(get(c, "--").contains(&f.into()), "{c} {f}");
        }
        for (c, f) in [
            ("national", "--apply"),
            ("inbox", "--apply"),
            ("inbox mark", "--limit"),
            ("info", "--limit"),
            ("adverts list", "--apply"),
            ("tactic-slot 1 duplicate", "--name"),
        ] {
            assert!(!get(c, "--").contains(&f.into()), "{c} {f}");
        }
    }
    #[test]
    fn handles_nested_verbs_and_enums_without_mistaking_flag_values_for_positions() {
        assert_eq!(get("inbox mark 001", "im"), ["important"]);
        assert_eq!(get("tactic-slot 2", "dup"), ["duplicate"]);
        assert_eq!(get("catalog-players --gender", "w"), ["women"]);
        assert_eq!(get("completions", "z"), ["zsh"]);
        assert_eq!(get("tool", "game_inbox_mark"), ["game_inbox_mark"]);
        assert!(get("restore --out", "--").is_empty());
    }
}
