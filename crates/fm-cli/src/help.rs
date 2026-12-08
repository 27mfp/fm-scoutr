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

/// The usage text's sections, in order: each heading (a line at the margin that ends in `:` and
/// is followed by a command) with the commands under it.
pub(super) fn sections(usage: &str) -> Vec<(&str, Vec<&str>)> {
    let mut sections: Vec<(&str, Vec<&str>)> = Vec::new();
    let lines: Vec<&str> = usage.lines().collect();
    for (at, line) in lines.iter().enumerate() {
        let heading = !line.starts_with(' ')
            && line.ends_with(':')
            && lines
                .get(at + 1)
                .is_some_and(|next| next.starts_with("  fm "));
        if heading {
            sections.push((line.trim_end_matches(':'), Vec::new()));
        } else if let Some(rest) = line.strip_prefix("  fm ")
            && let Some((_, names)) = sections.last_mut()
            && let Some(name) = rest.split_whitespace().next()
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    sections
}

/// What `fm` alone prints: the first line of the usage text and each section's commands, so the
/// whole set fits on one screen.
pub(super) fn overview(usage: &str, colour: bool) -> String {
    use super::style::{bold, cyan, dim};
    const WIDTH: usize = 92;
    let sections = sections(usage);
    let label = sections
        .iter()
        .map(|(title, _)| title.chars().count())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    out.push_str(usage.lines().next().unwrap_or_default());
    out.push_str("\n\n");
    for (title, names) in &sections {
        let mut rows: Vec<Vec<&str>> = vec![Vec::new()];
        let mut used = 0;
        for name in names {
            let wide = name.chars().count() + 2;
            if used > 0 && label + 2 + used + wide > WIDTH {
                rows.push(Vec::new());
                used = 0;
            }
            if let Some(row) = rows.last_mut() {
                row.push(name);
            }
            used += wide;
        }
        for (at, row) in rows.iter().enumerate() {
            let head = if at == 0 { *title } else { "" };
            let pad = " ".repeat(label - head.chars().count());
            let names: Vec<String> = row.iter().map(|name| cyan(name, colour)).collect();
            out.push_str(&format!(
                "{}{pad}  {}\n",
                bold(head, colour),
                names.join("  ")
            ));
        }
    }
    out.push('\n');
    out.push_str(&dim(
        "`fm help` describes every command, `fm help <command>` one of them.",
        colour,
    ));
    out
}

/// The usage text for reading on a terminal: headings bold and each command's name cyan.
pub(super) fn painted(usage: &str, colour: bool) -> String {
    use super::style::{bold, cyan};
    if !colour {
        return usage.to_owned();
    }
    let headings: Vec<&str> = sections(usage).iter().map(|(title, _)| *title).collect();
    usage
        .lines()
        .map(|line| {
            if let Some(rest) = line.strip_prefix("  fm ") {
                let name = rest.split_whitespace().next().unwrap_or_default();
                format!("  fm {}{}", cyan(name, colour), &rest[name.len()..])
            } else if line == "Usage:"
                || line
                    .strip_suffix(':')
                    .is_some_and(|title| headings.contains(&title))
            {
                bold(line, colour)
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The help for a command, or for a ported table name the help for `fm table`.
pub(super) fn topic_help(usage: &str, topic: &str) -> Option<String> {
    command_help(usage, topic).or_else(|| {
        fm_core::tables::is_implemented(topic)
            .then(|| command_help(usage, "table"))
            .flatten()
    })
}

/// How many single-character edits turn one word into another.
fn distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (at, left) in left.chars().enumerate() {
        let mut previous = row[0];
        row[0] = at + 1;
        for (column, right) in right.iter().enumerate() {
            let replaced = previous + usize::from(left != *right);
            previous = row[column + 1];
            row[column + 1] = replaced.min(previous + 1).min(row[column] + 1);
        }
    }
    row[right.len()]
}

/// The command, or ported table name, nearest to a mistyped one, if one is near enough.
/// A short word may be one edit off or the start of a name; a longer one may be further off.
pub(super) fn suggest<'a>(usage: &'a str, word: &str) -> Option<&'a str> {
    let length = word.chars().count();
    let limit = if length < 5 { 1 } else { (length / 3).max(2) };
    let names = || {
        commands(usage)
            .into_iter()
            .chain(fm_core::tables::IMPLEMENTED.iter().copied())
    };
    names()
        .map(|name| (distance(word, name), name))
        .filter(|(distance, _)| *distance <= limit)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, name)| name)
        .or_else(|| {
            (length >= 3)
                .then(|| {
                    names()
                        .filter(|name| name.starts_with(word))
                        .min_by_key(|name| name.len())
                })
                .flatten()
        })
}

/// An unknown command's error, with the nearest command when one is close.
pub(super) fn unknown(usage: &str, command: &str) {
    match suggest(usage, command) {
        Some(near) => fail!("no command is named {command:?}; did you mean `fm {near}`?"),
        None => fail!("no command is named {command:?}"),
    }
    eprintln!("`fm help` lists every command.");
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
                println!("{}", painted(usage, super::style::out()));
                return Some(ExitCode::SUCCESS);
            }
            [topic] => topic.as_str(),
            _ => return Some(super::usage_error()),
        },
        _ if asked(rest) => command,
        _ => return None,
    };
    // A ported table name is its own command, documented under `fm table`.
    Some(match topic_help(usage, topic) {
        Some(help) => {
            println!(
                "{}",
                painted(&format!("Usage:\n{help}"), super::style::out())
            );
            ExitCode::SUCCESS
        }
        None => {
            unknown(usage, topic);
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
    fn the_real_usage_falls_into_sections_that_hold_every_command() {
        let usage = super::super::USAGE;
        let sections = sections(usage);
        assert!(sections.len() >= 5);
        let grouped: Vec<&str> = sections
            .iter()
            .flat_map(|(_, names)| names.iter().copied())
            .collect();
        assert_eq!(grouped, commands(usage));
        assert!(sections.iter().all(|(_, names)| !names.is_empty()));
        let overview = overview(usage, false);
        assert!(overview.contains("catalog-players") && !overview.contains('\x1b'));
        assert!(overview.lines().all(|line| line.chars().count() <= 92));
    }

    #[test]
    fn a_mistyped_command_finds_its_nearest_name() {
        let usage = super::super::USAGE;
        assert_eq!(suggest(usage, "catalg"), Some("catalog"));
        assert_eq!(
            suggest(usage, "catalog-player-comapre"),
            Some("catalog-player-compare")
        );
        assert_eq!(suggest(usage, "doctr"), Some("doctor"));
        assert_eq!(suggest(usage, "xyzzyplugh"), None);
        assert_eq!(suggest(usage, "sav"), Some("saves"));
        assert_eq!(suggest(usage, "list"), None);
        assert_eq!(suggest(usage, "x"), None);
        assert_eq!(distance("kitten", "sitting"), 3);
    }

    #[test]
    fn painting_leaves_the_text_alone_without_colour() {
        let usage = super::super::USAGE;
        assert_eq!(painted(usage, false), usage);
        let coloured = painted(usage, true);
        assert!(coloured.contains("  fm \x1b[36mcatalog-players\x1b[0m [<catalog.sqlite>]"));
        assert!(coloured.contains("\x1b[1mHelp:\x1b[0m"));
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
            "tui",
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
