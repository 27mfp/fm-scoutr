//! `fm --version`, `fm help <command>` (and `fm <command> --help`), and `fm completions`, all
//! read from the one usage text so a command cannot be documented in one and missing from another.

use std::process::ExitCode;

/// The usage text's command blocks: each holds the `fm ...` lines that name one or more commands,
/// their wrapped flags, and the description under them.
fn blocks(usage: &str) -> Vec<Vec<&str>> {
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    let mut open = false;
    for line in usage.lines() {
        if let Some(rest) = line.strip_prefix("  fm ") {
            // A command line continues the block above it only when that block is still a run of
            // command lines with no description yet: `catalog-clubs` and `catalog-staff` share
            // one description.
            if !open {
                blocks.push(Vec::new());
            }
            if let Some(block) = blocks.last_mut() {
                block.push(line);
            }
            open = !rest.trim_end().contains("  ");
        } else if line.starts_with("   ") && !blocks.is_empty() {
            if let Some(block) = blocks.last_mut() {
                block.push(line);
            }
            if line.len() - line.trim_start().len() > 12 {
                open = false;
            }
        } else {
            open = false;
            if !blocks.last().is_some_and(Vec::is_empty) {
                blocks.push(Vec::new());
            }
        }
    }
    blocks.retain(|block| !block.is_empty());
    blocks
}

/// The command a block's `fm ...` lines name.
fn names<'a>(block: &[&'a str]) -> impl Iterator<Item = &'a str> {
    block
        .iter()
        .filter_map(|line| line.strip_prefix("  fm "))
        .filter_map(|rest| rest.split_whitespace().next())
}

/// Every command the usage text documents, in its order, each once.
pub(super) fn commands(usage: &str) -> Vec<&str> {
    let mut seen = Vec::new();
    for block in blocks(usage) {
        for name in names(&block) {
            if !seen.contains(&name) {
                seen.push(name);
            }
        }
    }
    seen
}

/// The usage blocks that document `command`, or `None` when none does.
pub(super) fn command_help(usage: &str, command: &str) -> Option<String> {
    let found: Vec<String> = blocks(usage)
        .into_iter()
        .filter(|block| names(block).any(|name| name == command))
        .map(|block| block.join("\n"))
        .collect();
    (!found.is_empty()).then(|| found.join("\n"))
}

/// `fm help [<command>]`, `fm <command> --help` and `fm --version`, or `None` for any other
/// command line.
pub(super) fn run(usage: &str, command: &str, rest: &[String]) -> Option<ExitCode> {
    let asked = |rest: &[String]| rest.iter().any(|arg| arg == "--help" || arg == "-h");
    let topic = match command {
        "--version" | "-V" | "version" if rest.is_empty() => {
            println!("fm {}", env!("CARGO_PKG_VERSION"));
            return Some(ExitCode::SUCCESS);
        }
        "completions" => return Some(completions(usage, rest)),
        "help" | "--help" | "-h" => match rest {
            [] => {
                println!("{usage}");
                return Some(ExitCode::SUCCESS);
            }
            [topic] => topic.as_str(),
            _ => return Some(super::usage_error()),
        },
        _ if asked(rest) => command,
        _ => return None,
    };
    // A ported table name is its own command, documented under `fm table`.
    let help = command_help(usage, topic).or_else(|| {
        fm_core::tables::is_implemented(topic)
            .then(|| command_help(usage, "table"))
            .flatten()
    });
    Some(match help {
        Some(help) => {
            println!("Usage:\n{help}");
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("fm: no command is named {topic:?}; `fm help` lists them");
            ExitCode::from(2)
        }
    })
}

/// `fm completions bash|zsh|fish`: a script that completes command names, then paths.
fn completions(usage: &str, rest: &[String]) -> ExitCode {
    let words = commands(usage).join(" ");
    let script = match rest {
        [shell] if shell == "bash" => format!(
            "_fm() {{\n    if [ \"$COMP_CWORD\" -eq 1 ]; then\n        \
             COMPREPLY=($(compgen -W \"{words}\" -- \"${{COMP_WORDS[1]}}\"))\n    \
             else\n        COMPREPLY=($(compgen -f -- \"${{COMP_WORDS[COMP_CWORD]}}\"))\n    \
             fi\n}}\ncomplete -o filenames -F _fm fm"
        ),
        [shell] if shell == "zsh" => format!(
            "#compdef fm\n_fm() {{\n    if (( CURRENT == 2 )); then\n        \
             compadd -- {words}\n    else\n        _files\n    fi\n}}\n\
             if [ \"$funcstack[1]\" = \"_fm\" ]; then\n    _fm \"$@\"\nelse\n    \
             compdef _fm fm\nfi"
        ),
        [shell] if shell == "fish" => format!(
            "complete -c fm -f -n '__fish_is_first_arg' -a '{words}'\n\
             complete -c fm -F -n 'not __fish_is_first_arg'"
        ),
        _ => return super::usage_error(),
    };
    println!("{script}");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
fm does things.

Usage:
  fm info <save.fm> [--json]      game and build
  fm sections <save.fm> [--json] [--all]
                                  every section; --all adds the
                                  per-match files
  fm catalog-clubs <db> <id> [--name TEXT]
  fm catalog-staff <db> <id> [--name TEXT]
                                  the club or staff list
  fm tool <name> --schema         one tool's schema
  fm tool <name> [--args JSON]
          [--pretty]
                                  run one tool

Any table name works.";

    #[test]
    fn a_command_finds_its_own_block_and_no_other() {
        assert_eq!(
            command_help(SAMPLE, "info").as_deref(),
            Some("  fm info <save.fm> [--json]      game and build")
        );
        assert_eq!(command_help(SAMPLE, "sections").unwrap().lines().count(), 3);
        let staff = command_help(SAMPLE, "catalog-staff").unwrap();
        assert!(staff.contains("catalog-clubs") && staff.ends_with("the club or staff list"));
        let tool = command_help(SAMPLE, "tool").unwrap();
        assert!(tool.contains("--schema") && tool.ends_with("run one tool"));
        assert_eq!(command_help(SAMPLE, "nope"), None);
    }

    #[test]
    fn every_command_is_listed_once_in_usage_order() {
        assert_eq!(
            commands(SAMPLE),
            ["info", "sections", "catalog-clubs", "catalog-staff", "tool"]
        );
    }

    #[test]
    fn the_real_usage_documents_every_command_it_dispatches() {
        let listed = commands(super::super::USAGE);
        for command in [
            "tools",
            "tool",
            "live",
            "doctor",
            "saves",
            "shortlist",
            "notes",
            "saved-filters",
            "info",
            "catalog-players",
            "catalog-staff",
            "compare",
            "bulk",
        ] {
            assert!(listed.contains(&command), "{command}");
            assert!(command_help(super::super::USAGE, command).is_some());
        }
    }
}
