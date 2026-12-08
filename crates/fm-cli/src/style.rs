//! Colour for a terminal. Stdout and stderr are judged apart, so `fm catalog | less` still gets a
//! red `fm:` on an error. `NO_COLOR` (any value but empty) turns colour off and `FORCE_COLOR` (any value
//! but `0`) turns it on, as <https://no-color.org> and <https://force-color.org> ask; otherwise a
//! stream is coloured when it is a terminal whose `TERM` is not `dumb`.
//!
//! Colour is put on after a line is laid out, so padding is measured on the plain text.

use std::io::IsTerminal;
use std::sync::OnceLock;

/// Whether a stream gets colour, from the environment and whether it is a terminal.
pub(super) fn decide(
    no_color: Option<&str>,
    force_color: Option<&str>,
    term: Option<&str>,
    terminal: bool,
) -> bool {
    if no_color.is_some_and(|value| !value.is_empty()) {
        return false;
    }
    if force_color.is_some_and(|value| value != "0") {
        return true;
    }
    terminal && term != Some("dumb")
}

fn from_env(terminal: bool) -> bool {
    let var = |name| std::env::var(name).ok();
    decide(
        var("NO_COLOR").as_deref(),
        var("FORCE_COLOR").as_deref(),
        var("TERM").as_deref(),
        terminal,
    )
}

/// Whether stdout gets colour.
pub(super) fn out() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| from_env(std::io::stdout().is_terminal()))
}

/// Whether stderr gets colour.
pub(super) fn err() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| from_env(std::io::stderr().is_terminal()))
}

fn paint(code: &str, text: &str, on: bool) -> String {
    if on && !text.is_empty() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

pub(super) fn bold(text: &str, on: bool) -> String {
    paint("1", text, on)
}

pub(super) fn dim(text: &str, on: bool) -> String {
    paint("2", text, on)
}

pub(super) fn red(text: &str, on: bool) -> String {
    paint("31", text, on)
}

/// Bold red, for an error's `fm:` and a failed check.
pub(super) fn alarm(text: &str, on: bool) -> String {
    paint("1;31", text, on)
}

pub(super) fn green(text: &str, on: bool) -> String {
    paint("32", text, on)
}

pub(super) fn yellow(text: &str, on: bool) -> String {
    paint("33", text, on)
}

pub(super) fn cyan(text: &str, on: bool) -> String {
    paint("36", text, on)
}

/// A table from `table::render` with its header bold and its rule dim.
pub(super) fn table(lines: Vec<String>, on: bool) -> Vec<String> {
    lines
        .into_iter()
        .enumerate()
        .map(|(at, line)| match at {
            0 => bold(&line, on),
            1 => dim(&line, on),
            _ => line,
        })
        .collect()
}

/// An error on stderr: `fm:` in red, then the message.
macro_rules! fail {
    ($($arg:tt)*) => {
        eprintln!(
            "{} {}",
            $crate::style::alarm("fm:", $crate::style::err()),
            format_args!($($arg)*)
        )
    };
}

/// A warning on stderr: `fm:` in yellow, then the message.
macro_rules! warn {
    ($($arg:tt)*) => {
        eprintln!(
            "{} {}",
            $crate::style::yellow("fm:", $crate::style::err()),
            format_args!($($arg)*)
        )
    };
}

/// A note on stderr, such as a count or a choice made for the user: dimmed.
macro_rules! note {
    ($($arg:tt)*) => {
        eprintln!(
            "{}",
            $crate::style::dim(&format!("fm: {}", format_args!($($arg)*)), $crate::style::err())
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_color_wins_then_force_color_then_the_terminal() {
        assert!(!decide(Some("1"), Some("1"), None, true));
        assert!(decide(Some(""), None, Some("xterm"), true));
        assert!(decide(None, Some("1"), None, false));
        assert!(!decide(None, Some("0"), None, false));
        assert!(!decide(None, None, Some("dumb"), true));
        assert!(decide(None, None, Some("xterm-256color"), true));
        assert!(!decide(None, None, Some("xterm-256color"), false));
    }

    #[test]
    fn plain_text_is_left_alone_when_colour_is_off() {
        assert_eq!(bold("Name", false), "Name");
        assert_eq!(red("x", true), "\x1b[31mx\x1b[0m");
        assert_eq!(dim("", true), "");
        let table = table(vec!["A".into(), "-".into(), "1".into()], true);
        assert_eq!(table[2], "1");
        assert!(table[0].starts_with("\x1b[1m"));
    }
}
