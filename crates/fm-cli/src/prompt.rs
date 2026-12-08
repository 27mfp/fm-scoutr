//! Interactive prompts: pickers for the arguments a catalog command was not given, and the
//! question before a command writes.
//!
//! A prompt appears only when both stdin and stderr are terminals, so a script, a pipe or a CI
//! run behaves exactly as it did before: a missing argument is a usage error and a write needs no
//! answer. The prompts draw on stderr, which keeps stdout clean for the command's own output.
//!
//! Pickers fill arguments in the same way `defaults::fill` does, so no command's parser knows a
//! prompt exists. Escape and Ctrl-C leave with status 130, the shell's convention for an
//! interrupted command.

use std::fmt;
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

use fm_store::filters::{PlayerView, fold};
use fm_store::{Catalog, Snapshot, View};
use inquire::ui::RenderConfig;
use inquire::{Confirm, InquireError, Select};

use crate::defaults::SNAPSHOT_COMMANDS;

/// How many choices a list shows at once.
const PAGE: usize = 12;

/// Why a prompt did not produce an argument.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Stop {
    /// Escape or Ctrl-C: leave quietly with status 130.
    Cancelled,
    Failed(String),
}

impl Stop {
    /// The exit status this ends the run with, after saying what went wrong.
    pub(super) fn exit(self) -> ExitCode {
        match self {
            Self::Cancelled => ExitCode::from(130),
            Self::Failed(message) => {
                fail!("{message}");
                ExitCode::FAILURE
            }
        }
    }
}

impl From<InquireError> for Stop {
    fn from(error: InquireError) -> Self {
        match error {
            InquireError::OperationCanceled | InquireError::OperationInterrupted => Self::Cancelled,
            other => Self::Failed(format!("the prompt failed: {other}")),
        }
    }
}

/// Whether to prompt: a person is at the keyboard and sees stderr, where prompts draw.
pub(super) fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// Colour in a prompt follows the same rule as the rest of fm: `NO_COLOR` and a dumb terminal
/// get plain text.
fn set_look() {
    if !crate::style::err() {
        inquire::set_global_render_config(RenderConfig::empty());
    }
}

/// What a command line leaves out, counted from the first positional.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Gaps {
    /// Where the filled-in arguments go: after the positionals already given.
    pub(super) at: usize,
    pub(super) catalog: bool,
    /// Snapshot ids to ask for, oldest first for `compare`.
    pub(super) snapshots: usize,
    /// Player, club or staff uids to ask for.
    pub(super) uids: usize,
}

/// What kind of record a command's uid names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Subject {
    Player,
    Club,
    Staff,
}

/// How many snapshot ids and uids a command takes, and what the uids name.
fn shape(command: &str) -> Option<(usize, usize, Option<Subject>)> {
    Some(match command {
        "compare" => (2, 0, None),
        "catalog-player" | "catalog-player-history" | "catalog-progression" => {
            (1, 1, Some(Subject::Player))
        }
        "catalog-player-compare" => (1, 2, Some(Subject::Player)),
        "catalog-club" => (1, 1, Some(Subject::Club)),
        "catalog-staff-member" => (1, 1, Some(Subject::Staff)),
        command if SNAPSHOT_COMMANDS.contains(&command) => (1, 0, None),
        _ => return None,
    })
}

/// A flag, long or short (`--limit`, `-y`), as opposed to a positional; a negative number is
/// not one.
fn is_flag(argument: &str) -> bool {
    argument.starts_with("--")
        || (argument.starts_with('-') && argument.len() > 1 && argument.parse::<i64>().is_err())
}

/// What `rest` leaves out, or `None` for a command that never prompts or a line that is
/// complete. Only the positionals before the first flag count: that is where a catalog, a
/// snapshot and a uid sit.
pub(super) fn gaps(command: &str, rest: &[String]) -> Option<Gaps> {
    let (snapshots, uids, _) = shape(command)?;
    let given = rest
        .iter()
        .take_while(|argument| !is_flag(argument))
        .count();
    let catalog = given == 0;
    let filled = given.saturating_sub(1);
    let missing = (snapshots + uids).saturating_sub(filled);
    let asked_snapshots = snapshots.saturating_sub(filled);
    let gaps = Gaps {
        at: given,
        catalog,
        snapshots: asked_snapshots,
        uids: missing - asked_snapshots,
    };
    (gaps.catalog || missing > 0).then_some(gaps)
}

/// A snapshot as the picker shows it: `6 · scoutr-dogfood-small · 2026-07-06`.
fn snapshot_label(snapshot: &Snapshot) -> String {
    format!(
        "{} · {} · {}",
        snapshot.id,
        snapshot.save_name,
        snapshot.game_date.as_deref().unwrap_or("no in-game date")
    )
}

/// One entry in a record picker: what is shown, what filtering searches, and the uid it yields.
#[derive(Clone)]
struct Choice {
    label: String,
    key: String,
    uid: i64,
}

impl fmt::Display for Choice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.label)
    }
}

impl Choice {
    fn new(label: String, uid: i64) -> Self {
        Self {
            key: fold(&label),
            label,
            uid,
        }
    }
}

/// The players of a snapshot as choices, strongest first, so the list opens on the players a
/// scout most likely means: `Name · Club · 24 · CA 143`.
fn player_choices(views: Vec<PlayerView>) -> Vec<Choice> {
    let mut rows: Vec<_> = views.into_iter().map(|view| view.row).collect();
    rows.sort_by(|a, b| {
        b.current_ability
            .cmp(&a.current_ability)
            .then_with(|| a.name.cmp(&b.name))
    });
    rows.into_iter()
        .map(|row| {
            let age = row
                .age
                .map_or_else(|| "age ?".into(), |age| age.to_string());
            let label = format!(
                "{} · {} · {age} · CA {}",
                row.name,
                row.club.as_deref().unwrap_or("no club"),
                row.current_ability
            );
            Choice::new(label, row.uid)
        })
        .collect()
}

/// How well `query` matches `key`, both already folded. Every word of the query must appear:
/// whole scores highest, and earlier higher still, so `benf` puts Benfica's players first. A word
/// whose letters are only nearly together (`bnfica`) still matches, scored below any whole word;
/// letters scattered across the whole line do not, or every long line would match every query.
pub(super) fn score(query: &str, key: &str) -> Option<i64> {
    let mut total = 0;
    for word in query.split_whitespace() {
        total += match key.find(word) {
            Some(at) => 1000 - i64::try_from(at).unwrap_or(1000).min(999),
            None => subsequence_score(word, key)?,
        };
    }
    Some(total)
}

/// A score below 0 for `word`'s letters found in order within a span of at most two letters
/// more than the word, or `None`.
fn subsequence_score(word: &str, key: &str) -> Option<i64> {
    let length = word.chars().count();
    let letters: Vec<char> = key.chars().collect();
    let wanted: Vec<char> = word.chars().collect();
    (0..letters.len())
        .filter(|&start| letters[start] == wanted[0])
        .find_map(|start| {
            let mut next = 1;
            let mut end = start;
            for (at, letter) in letters.iter().enumerate().skip(start + 1) {
                if next == length || at - start > length + 2 {
                    break;
                }
                if *letter == wanted[next] {
                    next += 1;
                    end = at;
                }
            }
            (next == length).then(|| -i64::try_from(end - start).unwrap_or(0))
        })
}

/// One choice from `choices`, narrowed by typing.
fn pick(message: &str, choices: Vec<Choice>) -> Result<Choice, Stop> {
    let scorer = |input: &str, choice: &Choice, _: &str, _: usize| -> Option<i64> {
        score(&fold(input), &choice.key)
    };
    Ok(Select::new(message, choices)
        .with_page_size(PAGE)
        .with_scorer(&scorer)
        .with_help_message("type to filter, ↑↓ to move, enter to choose, esc to cancel")
        .prompt()?)
}

fn open(database: &str) -> Result<Catalog, Stop> {
    if !Path::new(database).exists() {
        return Err(Stop::Failed(format!(
            "no catalog at {database}; fm import makes one"
        )));
    }
    Catalog::open_read_only(database).map_err(|error| Stop::Failed(error.to_string()))
}

fn failed(error: impl ToString) -> Stop {
    Stop::Failed(error.to_string())
}

/// The snapshots to choose from, newest first.
fn snapshot_choices(catalog: &Catalog) -> Result<Vec<Choice>, Stop> {
    let snapshots = catalog.snapshots().map_err(failed)?;
    if snapshots.is_empty() {
        return Err(Stop::Failed(
            "the catalog holds no snapshot yet; fm import adds one".into(),
        ));
    }
    Ok(snapshots
        .iter()
        .map(|snapshot| Choice::new(snapshot_label(snapshot), snapshot.id))
        .collect())
}

/// The records a uid argument can name, as choices.
fn record_choices(catalog: &Catalog, id: i64, subject: Subject) -> Result<Vec<Choice>, Stop> {
    match subject {
        Subject::Player => {
            let players = catalog.players(id).map_err(failed)?;
            Ok(player_choices(
                players.into_iter().map(PlayerView::new).collect(),
            ))
        }
        Subject::Club | Subject::Staff => {
            let view = if subject == Subject::Club {
                View::Clubs
            } else {
                View::Staff
            };
            let table = view.read(catalog, id).map_err(failed)?;
            Ok(table
                .rows
                .iter()
                .map(|row| {
                    let cells: Vec<&str> = row.cells.iter().flatten().map(String::as_str).collect();
                    Choice::new(cells.join(" · "), row.uid)
                })
                .collect())
        }
    }
}

/// `rest` with whatever it leaves out chosen at the keyboard. Unchanged unless `interactive`.
pub(super) fn fill(
    command: &str,
    rest: Vec<String>,
    interactive: bool,
) -> Result<Vec<String>, Stop> {
    if !interactive {
        return Ok(rest);
    }
    let Some(gaps) = gaps(command, &rest) else {
        return Ok(rest);
    };
    set_look();
    let mut rest = rest;
    let mut at = gaps.at;
    let mut put = |rest: &mut Vec<String>, value: String| {
        rest.insert(at, value);
        at += 1;
    };
    if gaps.catalog {
        let path = fm_core::paths::catalog_path();
        put(&mut rest, path.to_string_lossy().into_owned());
    }
    let catalog = open(&rest[0])?;
    let mut snapshot = rest.get(1).and_then(|id| id.parse::<i64>().ok());
    let compare = command == "compare";
    for turn in 0..gaps.snapshots {
        let message = match (compare, gaps.snapshots - turn) {
            (true, 2) => "Older snapshot",
            (true, _) => "Newer snapshot",
            _ => "Snapshot",
        };
        let chosen = pick(message, snapshot_choices(&catalog)?)?;
        snapshot = Some(chosen.uid);
        put(&mut rest, chosen.uid.to_string());
    }
    if gaps.uids == 0 {
        return Ok(rest);
    }
    let (Some(id), Some((_, _, Some(subject)))) = (snapshot, shape(command)) else {
        return Ok(rest);
    };
    let mut choices = record_choices(&catalog, id, subject)?;
    for turn in 0..gaps.uids {
        let message = match (gaps.uids, turn) {
            (2, 0) => "First player",
            (2, _) => "Second player",
            _ => match subject {
                Subject::Player => "Player",
                Subject::Club => "Club",
                Subject::Staff => "Staff member",
            },
        };
        let chosen = pick(message, choices.clone())?;
        // A second pick is a different record: comparing a player with himself says nothing.
        choices.retain(|choice| choice.uid != chosen.uid);
        put(&mut rest, chosen.uid.to_string());
    }
    Ok(rest)
}

/// Whether a write has to be asked about: only when someone is there to answer, and has not
/// said yes in advance.
pub(super) fn should_ask(interactive: bool, yes: bool) -> bool {
    interactive && !yes
}

/// Ask whether to write `what` before it is written. `Ok` goes ahead; saying no is an error,
/// so nothing is written and the exit status says so. Escape and Ctrl-C leave with status 130.
/// Returns without asking when `yes` is set or nobody is at the terminal.
pub(super) fn confirm_write(what: &Path, yes: bool) -> Result<(), String> {
    let replaces = if what.exists() { " (it exists)" } else { "" };
    confirm(&format!("Write {}?{replaces}", what.display()), yes)
}

/// The refusals fm-core makes before writing a new save, made here first so a question is never
/// asked for a write that would then be refused: `out` may not be `source` itself, and may not
/// exist unless `force` says to replace it. fm-core still makes both checks when it writes.
pub(super) fn refuse_before_asking(
    out: &Path,
    source: Option<&Path>,
    force: bool,
) -> Result<(), String> {
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if source.is_some_and(|source| same(source, out)) {
        return Err(format!(
            "{} is the save being rewritten, and writing a save over its own source \
             would destroy it",
            out.display()
        ));
    }
    if out.exists() && !force {
        return Err(format!(
            "{} already exists, and a patch writes a new save rather than replacing one; \
             delete it, choose another --out, or pass --force to replace it",
            out.display()
        ));
    }
    Ok(())
}

/// [`confirm_write`] with the whole question spelled out.
pub(super) fn confirm(question: &str, yes: bool) -> Result<(), String> {
    if !should_ask(interactive(), yes) {
        return Ok(());
    }
    set_look();
    match Confirm::new(question).with_default(false).prompt() {
        Ok(true) => Ok(()),
        Ok(false) => Err("not confirmed; nothing was written".into()),
        Err(error) => match Stop::from(error) {
            Stop::Cancelled => std::process::exit(130),
            Stop::Failed(message) => Err(message),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn a_short_flag_ends_the_positionals_but_a_negative_number_does_not() {
        assert!(is_flag("-y") && is_flag("--limit"));
        assert!(!is_flag("-3") && !is_flag("-") && !is_flag("latest"));
        let gaps = gaps("catalog-player", &args(&["c.sqlite3", "2", "-y"])).unwrap();
        assert_eq!(gaps.at, 2);
        assert_eq!(gaps.uids, 1);
    }

    #[test]
    fn an_output_that_exists_is_refused_before_anything_is_asked() {
        let folder = std::env::temp_dir().join(format!("fm-refuse-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let save = folder.join("a.fm");
        std::fs::write(&save, b"x").unwrap();
        let fresh = folder.join("b.fm");
        assert!(refuse_before_asking(&fresh, Some(&save), false).is_ok());
        assert!(
            refuse_before_asking(&save, None, false)
                .unwrap_err()
                .contains("already exists")
        );
        assert!(refuse_before_asking(&save, None, true).is_ok());
        assert!(
            refuse_before_asking(&save, Some(&save), true)
                .unwrap_err()
                .contains("its own source")
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_bare_command_is_missing_the_catalog_the_snapshot_and_the_uid() {
        let gaps = gaps("catalog-player", &[]).unwrap();
        assert_eq!(
            gaps,
            Gaps {
                at: 0,
                catalog: true,
                snapshots: 1,
                uids: 1
            }
        );
    }

    #[test]
    fn what_is_given_is_not_asked_again() {
        // The catalog and snapshot are in place; only the uid is left.
        let gaps = gaps("catalog-player", &args(&["c.sqlite3", "2"])).unwrap();
        assert_eq!(
            (gaps.at, gaps.catalog, gaps.snapshots, gaps.uids),
            (2, false, 0, 1)
        );
        // A complete line asks nothing, flags or not.
        assert_eq!(super::gaps("catalog-player", &args(&["c", "2", "7"])), None);
        assert_eq!(
            super::gaps("catalog-players", &args(&["c", "2", "--club", "x"])),
            None
        );
    }

    #[test]
    fn flags_do_not_count_as_positionals() {
        let gaps = gaps("catalog-players", &args(&["--club", "Benfica"])).unwrap();
        assert_eq!((gaps.at, gaps.catalog, gaps.snapshots), (0, true, 1));
    }

    #[test]
    fn compare_needs_two_snapshots_and_a_player_compare_two_uids() {
        let gaps = gaps("compare", &args(&["c"])).unwrap();
        assert_eq!((gaps.snapshots, gaps.uids), (2, 0));
        let gaps = super::gaps("compare", &args(&["c", "3"])).unwrap();
        assert_eq!((gaps.snapshots, gaps.uids), (1, 0));
        let gaps = super::gaps("catalog-player-compare", &args(&["c", "2", "7"])).unwrap();
        assert_eq!((gaps.snapshots, gaps.uids), (0, 1));
        let gaps = super::gaps("catalog-player-compare", &args(&["c", "2"])).unwrap();
        assert_eq!((gaps.snapshots, gaps.uids), (0, 2));
    }

    #[test]
    fn a_listing_asks_only_for_a_snapshot_and_other_commands_never() {
        let gaps = gaps("catalog-clubs", &args(&["c"])).unwrap();
        assert_eq!((gaps.snapshots, gaps.uids), (1, 0));
        assert_eq!(super::gaps("catalog-prune", &[]), None);
        assert_eq!(super::gaps("patch", &[]), None);
        assert_eq!(super::gaps("catalog", &[]), None);
    }

    #[test]
    fn a_run_that_is_not_interactive_is_left_alone() {
        let rest = args(&["--club", "Benfica"]);
        assert_eq!(fill("catalog-players", rest.clone(), false), Ok(rest));
    }

    #[test]
    fn a_write_is_asked_about_only_for_a_person_who_has_not_said_yes() {
        assert!(should_ask(true, false));
        assert!(!should_ask(true, true));
        assert!(!should_ask(false, false));
        assert!(!should_ask(false, true));
    }

    #[test]
    fn a_snapshot_is_labelled_with_its_id_career_and_date() {
        let mut snapshot = Snapshot {
            id: 6,
            source: String::new(),
            save_name: "scoutr-dogfood-small".into(),
            game: String::new(),
            build: String::new(),
            game_date: Some("2026-07-06".into()),
            size_bytes: 0,
            imported_at: String::new(),
        };
        assert_eq!(
            snapshot_label(&snapshot),
            "6 · scoutr-dogfood-small · 2026-07-06"
        );
        snapshot.game_date = None;
        assert!(snapshot_label(&snapshot).ends_with("no in-game date"));
    }

    #[test]
    fn filtering_ignores_accents_and_case_and_prefers_whole_words() {
        let key = fold("João Mário · Benfica · 29 · CA 150");
        assert!(score("", &key).is_some());
        assert!(score(&fold("JOAO"), &key).is_some());
        assert!(score(&fold("mario benf"), &key).is_some());
        assert!(score("zzz", &key).is_none());
        // Letters nearly together still match, only worse than a whole word.
        let whole = score("benfica", &key).unwrap();
        let near = score("bnfica", &key).unwrap();
        assert!(whole > near);
        // Letters scattered over the whole line do not.
        assert!(score("jmbc", &key).is_none());
        // An earlier whole word beats a later one.
        assert!(score("joao", &key).unwrap() > score("benfica", &key).unwrap());
    }
}
