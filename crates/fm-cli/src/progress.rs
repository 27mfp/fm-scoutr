//! Progress feedback on stderr, drawn only when stderr is a terminal. A script that reads the
//! stderr of `fm import` keeps the plain per-table lines it always had, so the decision is a
//! parameter: the callers pass [`stderr_is_terminal`], and the tests pass what they like.

use std::io::IsTerminal;
use std::time::Duration;

use fm_store::Progress;
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};

pub(super) fn stderr_is_terminal() -> bool {
    std::io::stderr().is_terminal()
}

/// The line a table's import has always printed; scripts may read it.
fn table_line(progress: &Progress) -> String {
    format!(
        "{}/{} {} ({} rows in {:.2} s, read {:.2} s, write {:.2} s)",
        progress.completed,
        progress.total,
        progress.table,
        progress.rows,
        progress.seconds,
        progress.read_seconds,
        progress.write_seconds,
    )
}

/// A template with or without colour; `NO_COLOR` reaches here as `colour == false`.
fn style(template: &str, colour: bool) -> ProgressStyle {
    let template = if colour {
        template.replace("{bar:30}", "{bar:30.cyan/blue}")
    } else {
        template.to_owned()
    };
    ProgressStyle::with_template(&template)
        .expect("progress templates are literals")
        .progress_chars("=> ")
}

/// Reports an import: a bar on a terminal, one line per table otherwise.
pub(super) struct Import {
    bar: Option<ProgressBar>,
    colour: bool,
}

impl Import {
    pub(super) fn new(interactive: bool, colour: bool) -> Self {
        let bar = interactive.then(|| {
            let bar = ProgressBar::with_draw_target(Some(0), ProgressDrawTarget::stderr());
            bar.set_style(style(
                "{bar:30} {pos}/{len} {msg:.dim} [{elapsed_precise}, eta {eta}]",
                colour,
            ));
            bar.enable_steady_tick(Duration::from_millis(200));
            bar
        });
        Self { bar, colour }
    }

    /// One table finished; the bar's message names it.
    pub(super) fn report(&self, progress: &Progress) {
        match &self.bar {
            Some(bar) => {
                bar.set_length(progress.total as u64);
                bar.set_position(progress.completed as u64);
                bar.set_message(progress.table);
            }
            None => eprintln!("{}", table_line(progress)),
        }
    }

    /// Clear the bar and leave one summary line. Plain output has nothing to add.
    pub(super) fn finish(self) {
        if let Some(bar) = &self.bar {
            let tables = bar.position();
            let seconds = bar.elapsed().as_secs_f64();
            bar.finish_and_clear();
            eprintln!(
                "{}",
                super::style::dim(
                    &format!("fm: imported {tables} table(s) in {seconds:.1} s"),
                    self.colour
                )
            );
        }
    }
}

impl Drop for Import {
    /// A failed import must not leave a half-drawn bar above its error.
    fn drop(&mut self) {
        if let Some(bar) = &self.bar {
            bar.finish_and_clear();
        }
    }
}

/// A spinner for a scan whose length is unknown, or nothing when stderr is not a terminal.
pub(super) struct Spinner(Option<ProgressBar>);

impl Spinner {
    pub(super) fn start(interactive: bool, colour: bool, message: &str) -> Self {
        Self(interactive.then(|| {
            let bar = ProgressBar::with_draw_target(None, ProgressDrawTarget::stderr());
            let template = if colour {
                "{spinner:.cyan} {msg}"
            } else {
                "{spinner} {msg}"
            };
            bar.set_style(
                ProgressStyle::with_template(template)
                    .expect("progress templates are literals")
                    .tick_chars("|/-\\ "),
            );
            bar.set_message(message.to_owned());
            bar.enable_steady_tick(Duration::from_millis(100));
            bar
        }))
    }

    pub(super) fn message(&self, message: String) {
        if let Some(bar) = &self.0 {
            bar.set_message(message);
        }
    }

    /// Remove the spinner so what follows prints on a clean line.
    pub(super) fn clear(self) {
        if let Some(bar) = &self.0 {
            bar.finish_and_clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress() -> Progress {
        Progress {
            table: "players",
            completed: 3,
            total: 40,
            rows: 1200,
            seconds: 1.5,
            read_seconds: 0.5,
            write_seconds: 1.0,
        }
    }

    #[test]
    fn the_plain_line_is_the_one_scripts_read() {
        assert_eq!(
            table_line(&progress()),
            "3/40 players (1200 rows in 1.50 s, read 0.50 s, write 1.00 s)"
        );
    }

    #[test]
    fn a_pipe_gets_no_bar_and_a_terminal_does() {
        assert!(Import::new(false, false).bar.is_none());
        assert!(Import::new(true, false).bar.is_some());
        assert!(Spinner::start(false, false, "x").0.is_none());
        assert!(Spinner::start(true, false, "x").0.is_some());
    }

    #[test]
    fn templates_parse_with_and_without_colour() {
        for colour in [false, true] {
            let _ = style(
                "{bar:30} {pos}/{len} {msg:.dim} [{elapsed_precise}, eta {eta}]",
                colour,
            );
        }
    }

    #[test]
    fn the_bar_follows_the_tables() {
        let import = Import::new(true, false);
        import.report(&progress());
        let bar = import.bar.as_ref().unwrap();
        assert_eq!((bar.position(), bar.length()), (3, Some(40)));
    }
}
