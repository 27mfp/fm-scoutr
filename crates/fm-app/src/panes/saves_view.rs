//! The Saves tab: this save's backup copies, putting one back, and pruning the catalog.
//!
//! Nothing here copies, restores, prunes or reads a save: the window starts each of those on a
//! worker thread and hands the outcome back through this module. What lives here is the pane's
//! state and every word it shows — the folder line, one copy's row, the sentences that say what
//! a button is about to do, and the rule that decides when a restore has to ask first — so all
//! of it is tested without a window.

use crate::preferences::Preferences;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use fm_core::Date;
use fm_core::backup::Backup;
use fm_store::Snapshot;

/// How many snapshots of one save a prune keeps: the count `fm catalog-prune` keeps unless it is
/// told another, and the one this pane lists against.
pub const PRUNE_KEEP: u32 = 3;

/// What a Restore button does, said before it is pressed: the save file is what changes, and the
/// copy stays where it is.
pub const RESTORE_EFFECT: &str =
    "Restore replaces this save file with the copy you pick; the copy is not touched.";

/// What a Back up click copies, and what it leaves alone.
pub fn backup_effect(keep: usize) -> String {
    format!(
        "Copy this save into its backup folder, keeping the newest {keep} copies. The save file \
         itself is not touched."
    )
}

/// What a Prune click deletes, and what it leaves alone. A snapshot records the size of the
/// save it was imported from, not of its rows, so no byte count is promised here: the outcome
/// names the catalog's size before and after.
pub fn prune_effect(keep: u32, count: usize) -> String {
    if count == 0 {
        return format!("Nothing to prune: every save keeps its newest {keep} snapshots.");
    }
    format!(
        "Prune deletes these {} and vacuums the catalog so the disk sees the space. Backups and \
         save files are not touched.",
        count_of(count, "snapshot"),
    )
}

/// The line beside "Prune catalog": what the catalog holds now, across every save, and how much
/// of it a prune would take. `catalog_bytes` is the catalog file's size, where it could be read.
pub fn catalog_heading(snapshots: usize, catalog_bytes: Option<u64>, prunable: usize) -> String {
    if snapshots == 0 {
        return String::from("The catalog holds no snapshots yet");
    }
    let mut parts = vec![format!(
        "{} in the catalog",
        count_of(snapshots, "snapshot")
    )];
    if let Some(bytes) = catalog_bytes {
        parts.push(format!("{} on disk", bytes_label(bytes)));
    }
    parts.push(match prunable {
        0 => String::from("nothing to prune"),
        count => format!("{count} to prune"),
    });
    parts.join("  ·  ")
}

/// The outcome of one action, as its section shows it: the line that names what happened, and
/// what it touched below that line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub summary: String,
    /// One line each: an evicted path, a snapshot a prune deleted.
    pub details: Vec<String>,
}

/// Where one of the pane's three actions stands, so a section can say that it is working,
/// disable its buttons, and keep the last outcome until the next run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Action {
    /// Nothing has been run yet.
    #[default]
    Idle,
    /// A worker thread is running this action.
    Running,
    /// The action stopped, and the message is what it stopped with.
    Failed(String),
    /// The action finished, and the report is what it did.
    Done(Report),
}

/// What a section shows for its action: a line, the lines below it, and whether it reads as a
/// failure. `None` for an action that is idle or running, whose section words those itself.
pub struct Outcome<'a> {
    pub summary: &'a str,
    pub details: &'a [String],
    pub failed: bool,
}

impl Action {
    /// Whether this action is running, which is what disables its section's buttons.
    pub fn running(&self) -> bool {
        matches!(self, Action::Running)
    }

    /// The last run's message, once there is one.
    pub fn outcome(&self) -> Option<Outcome<'_>> {
        match self {
            Action::Idle | Action::Running => None,
            Action::Failed(error) => Some(Outcome {
                summary: error,
                details: &[],
                failed: true,
            }),
            Action::Done(report) => Some(Outcome {
                summary: &report.summary,
                details: &report.details,
                failed: false,
            }),
        }
    }
}

/// A restore the pane is asking about: the copy the reader clicked, and the two dates that show
/// what restoring it would throw away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub backup: PathBuf,
    /// The save's in-game date as the pane knows it, and the copy's.
    pub save_date: Date,
    pub backup_date: Date,
}

impl Confirm {
    /// The question, naming both dates: neither is left for the reader to work out.
    pub fn question(&self, display: &Preferences) -> String {
        format!(
            "This copy is from {}; the save has been played to {}. Restoring it throws away \
             every game since then.",
            display.game_date(self.backup_date),
            display.game_date(self.save_date)
        )
    }
}

/// What a click on one copy's Restore asks the window to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The copy is not older than the save, so the click is the whole decision.
    Apply,
    /// The copy predates the save, so the pane asks first.
    Confirm(Confirm),
}

/// What a click on one copy's Restore would do, decided from the dates alone.
///
/// A copy whose date its name does not carry cannot be shown to be older, so the click stands:
/// the store's own guard still refuses a target it can read as newer than the copy.
pub fn restore_step(save_date: Option<Date>, backup: &Backup) -> Step {
    match (save_date, backup.game_date) {
        (Some(save), Some(copy)) if copy < save => Step::Confirm(Confirm {
            backup: backup.path.clone(),
            save_date: save,
            backup_date: copy,
        }),
        _ => Step::Apply,
    }
}

/// The Saves pane's state. It outlives a visit to the tab, so leaving and coming back shows what
/// was read; the actions themselves always run on a worker thread.
pub struct SavesView {
    /// The save the pane was prepared for, and its in-game date as the window read it. A restore
    /// moves the date, because the save on disk then is the copy that was put back.
    save: Option<PathBuf>,
    save_date: Option<Date>,
    /// The root the folders sit below, named when the save has no folder yet.
    root: PathBuf,
    /// The folder's copies, newest first, and why the folder could not be read.
    backups: Vec<Backup>,
    folder_error: Option<String>,
    backup: Action,
    restore: Action,
    prune: Action,
    /// The restore waiting on the reader's answer.
    confirm: Option<Confirm>,
    /// The snapshots a prune would delete, oldest first, and why the catalog could not be read.
    prunable: Vec<Snapshot>,
    prunable_error: Option<String>,
    /// Whether the backup folder's path is shown; it is a technical detail the copies do not
    /// need to be used.
    show_paths: bool,
}

impl Default for SavesView {
    fn default() -> Self {
        Self::new()
    }
}

impl SavesView {
    pub fn new() -> Self {
        Self {
            save: None,
            save_date: None,
            root: PathBuf::new(),
            backups: Vec::new(),
            folder_error: None,
            backup: Action::Idle,
            restore: Action::Idle,
            prune: Action::Idle,
            confirm: None,
            prunable: Vec::new(),
            prunable_error: None,
            show_paths: false,
        }
    }

    pub fn shows_paths(&self) -> bool {
        self.show_paths
    }

    pub fn toggle_paths(&mut self) {
        self.show_paths = !self.show_paths;
    }

    /// Point the pane at a save. Returns whether it moved, which is when the caller has to read
    /// the folder again: a pane that moved also forgets the question it was asking about another
    /// save and the last backup or restore it reported. The prune is catalog-wide rather than
    /// per save, so its outcome stays.
    pub fn begin(&mut self, save: &Path, save_date: Option<Date>, root: &Path) -> bool {
        self.root = root.to_path_buf();
        if self.save_date != save_date {
            self.confirm = None;
        }
        self.save_date = save_date;
        if self.save.as_deref() == Some(save) {
            return false;
        }
        self.save = Some(save.to_path_buf());
        self.backups.clear();
        self.folder_error = None;
        self.backup = Action::Idle;
        self.restore = Action::Idle;
        self.confirm = None;
        self.prunable.clear();
        self.prunable_error = None;
        true
    }

    /// The save's in-game date the pane compares copies against.
    pub fn save_date(&self) -> Option<Date> {
        self.save_date
    }

    /// Take the backup folder's listing. A folder that could not be read keeps the copies the
    /// pane already had: the reader's next click is about one of them, not about the error.
    pub fn folder(&mut self, listing: Result<Vec<Backup>, String>, root: &Path) {
        self.root = root.to_path_buf();
        match listing {
            Ok(backups) => {
                self.backups = backups;
                self.folder_error = None;
            }
            Err(error) => self.folder_error = Some(error),
        }
    }

    /// Take an asynchronous backup folder listing for `save`, ignoring stale listings from a
    /// save the reader has already moved on from.
    pub fn folder_for(&mut self, save: &Path, listing: Result<Vec<Backup>, String>, root: &Path) {
        if self.save.as_deref() != Some(save) {
            return;
        }
        self.folder(listing, root);
    }

    /// Take what a prune would delete, oldest first.
    pub fn take_prunable(&mut self, listing: Result<Vec<Snapshot>, String>) {
        match listing {
            Ok(mut snapshots) => {
                // The store returns the newest first; a list of what is about to go reads the
                // way it goes, oldest first.
                snapshots.reverse();
                self.prunable = snapshots;
                self.prunable_error = None;
            }
            Err(error) => self.prunable_error = Some(error),
        }
    }

    pub fn backups(&self) -> &[Backup] {
        &self.backups
    }

    pub fn backup_at(&self, path: &Path) -> Option<&Backup> {
        self.backups.iter().find(|backup| backup.path == path)
    }

    pub fn folder_error(&self) -> Option<&str> {
        self.folder_error.as_deref()
    }

    pub fn prunable(&self) -> &[Snapshot] {
        &self.prunable
    }

    pub fn prunable_error(&self) -> Option<&str> {
        self.prunable_error.as_deref()
    }

    pub fn backup_action(&self) -> &Action {
        &self.backup
    }

    pub fn restore_action(&self) -> &Action {
        &self.restore
    }

    pub fn prune_action(&self) -> &Action {
        &self.prune
    }

    pub fn confirm(&self) -> Option<&Confirm> {
        self.confirm.as_ref()
    }

    /// How many backups this save has, in words.
    pub fn copies_label(&self) -> String {
        match self.backups.len() {
            0 => String::from("no backups yet"),
            count => count_of(count, "backup"),
        }
    }

    /// Where this save's copies are and how many, in one line, for the technical details.
    pub fn folder_label(&self) -> String {
        folder_line(backup_folder(&self.backups), &self.root, self.backups.len())
    }

    /// Record that a copy is being taken.
    pub fn backing_up(&mut self) {
        self.backup = Action::Running;
    }

    /// Take a finished backup run, and return the line the log gets.
    pub fn backed_up(
        &mut self,
        save: &Path,
        made: Backup,
        evicted: Vec<PathBuf>,
        ms: f64,
    ) -> String {
        let mut line = format!(
            "backed up {} in {ms:.0} ms: {}",
            save.display(),
            made.path.display()
        );
        if !evicted.is_empty() {
            line.push_str(&format!("; evicted {}", count_of(evicted.len(), "file")));
        }
        if self.save.as_deref() != Some(save) {
            return line;
        }
        // The copy this run took is the newest whatever the clock says, which is the rule the
        // backup module keeps its own list by.
        self.backups.retain(|known| known.path != made.path);
        self.folder_error = None;
        let details = evicted
            .iter()
            .map(|path| format!("evicted {}", file_label(path)))
            .collect();
        self.backups.insert(0, made.clone());
        self.backup = Action::Done(Report {
            summary: format!("Backed up as {}", file_label(&made.path)),
            details,
        });
        line
    }

    pub fn backup_failed(&mut self, save: &Path, error: String) -> String {
        let line = format!("backing up {} failed: {error}", save.display());
        if self.save.as_deref() == Some(save) {
            self.backup = Action::Failed(error);
        }
        line
    }

    /// Record that the reader answered the question, or asked another one.
    pub fn ask(&mut self, confirm: Confirm) {
        self.confirm = Some(confirm);
        self.restore = Action::Idle;
    }

    /// Record that a copy is being put back. The question the click answered is gone with it.
    pub fn restoring(&mut self) {
        self.confirm = None;
        self.restore = Action::Running;
    }

    /// Take a finished restore, and return the line the log gets.
    pub fn restored(
        &mut self,
        save: &Path,
        backup: &Path,
        ms: f64,
        display: &Preferences,
    ) -> String {
        let line = format!(
            "restored {} over {} in {ms:.0} ms",
            backup.display(),
            save.display()
        );
        if self.save.as_deref() != Some(save) {
            return line;
        }
        let date = self.backup_at(backup).and_then(|copy| copy.game_date);
        let details = match date {
            Some(date) => {
                // The save on disk is this copy now, so a later click on an older copy is
                // measured against the copy's date rather than against the one discovery read.
                self.save_date = Some(date);
                vec![format!("The save is back at {}.", display.game_date(date))]
            }
            None => Vec::new(),
        };
        self.restore = Action::Done(Report {
            summary: format!("Restored {} over this save.", file_label(backup)),
            details,
        });
        line
    }

    /// Take a refused or failed restore. The list the click came from stays, so the reader can
    /// pick another copy without leaving the pane.
    pub fn restore_failed(&mut self, save: &Path, backup: &Path, error: String) -> String {
        let line = format!(
            "restoring {} over {} failed: {error}",
            backup.display(),
            save.display()
        );
        if self.save.as_deref() == Some(save) {
            self.restore = Action::Failed(error);
        }
        line
    }

    pub fn pruning(&mut self) {
        self.prune = Action::Running;
    }

    /// Take a finished prune, and return the line the log gets. `before` and `after` are the
    /// catalog file's own sizes, which is the space the disk actually got back.
    pub fn pruned(
        &mut self,
        mut snapshots: Vec<Snapshot>,
        before: u64,
        after: u64,
        ms: f64,
    ) -> String {
        let line = format!(
            "pruned {} in {ms:.0} ms; the catalog went from {} to {}",
            count_of(snapshots.len(), "snapshot"),
            bytes_label(before),
            bytes_label(after)
        );
        // The store returns what it deleted newest first; the list the reader was shown read
        // oldest first, so the report does too.
        snapshots.reverse();
        self.prune = Action::Done(Report {
            summary: format!(
                "Pruned {}; the catalog went from {} to {}.",
                count_of(snapshots.len(), "snapshot"),
                bytes_label(before),
                bytes_label(after),
            ),
            details: snapshot_lines(&snapshots),
        });
        // The list a prune acted on is exactly what it deleted, so it is empty now.
        self.prunable.clear();
        self.prunable_error = None;
        line
    }

    pub fn prune_failed(&mut self, error: String) -> String {
        let line = format!("pruning the catalog failed: {error}");
        self.prune = Action::Failed(error);
        line
    }

    /// A dry run: the same listing a prune acts on, reported and not acted on.
    pub fn dry_run(&mut self, listing: Result<Vec<Snapshot>, String>) -> String {
        self.take_prunable(listing);
        if let Some(error) = self.prunable_error.clone() {
            self.prune = Action::Failed(error.clone());
            return format!("counting what a prune would delete failed: {error}");
        }
        let count = self.prunable.len();
        let line = format!("a dry run found {} to prune", count_of(count, "snapshot"));
        self.prune = Action::Done(Report {
            summary: format!(
                "Would prune {}; the catalog is untouched.",
                count_of(count, "snapshot"),
            ),
            details: snapshot_lines(&self.prunable),
        });
        line
    }
}

/// The line above the copies: their folder and how many it holds, or that nothing has been
/// backed up yet. The folder's name is the save file's reduced stem, which only the backup
/// module knows how to make, so it is read from a copy rather than rebuilt here.
pub fn folder_line(folder: Option<&Path>, root: &Path, count: usize) -> String {
    match folder {
        Some(folder) => format!("{}  ·  {}", folder.display(), count_of(count, "backup")),
        None => format!("nothing backed up under {} yet", root.display()),
    }
}

/// The folder one save's copies live in: the one its newest copy is in, or `None` before the
/// first copy exists.
pub fn backup_folder(backups: &[Backup]) -> Option<&Path> {
    backups.first().and_then(|backup| backup.path.parent())
}

/// One copy as one row: when it was taken, the in-game date it was taken at, and its size.
pub fn backup_row(backup: &Backup, display: &Preferences) -> String {
    format!(
        "{}  ·  {}  ·  {}",
        taken_label(backup.created, display),
        date_label(backup.game_date, display),
        bytes_label(backup.bytes)
    )
}

/// When a copy was taken, read the way a reader reads a time rather than the compact stamp the
/// file name carries. The milliseconds a name holds are for ordering, not for the reader.
pub fn taken_label(created: SystemTime, display: &Preferences) -> String {
    display.timestamp(created)
}

/// A copy's in-game date, or that its name carries none.
pub fn date_label(date: Option<Date>, display: &Preferences) -> String {
    match date {
        Some(date) => display.game_date(date),
        None => String::from("no date"),
    }
}

/// How many of something, in the reader's plural rules: `1 copy`, `4 copies`.
pub fn count_of(count: usize, noun: &str) -> String {
    match count {
        1 => format!("1 {noun}"),
        _ => format!("{count} {noun}s"),
    }
}

/// A size as a reader reads it: `72 KB`, `148 MB`, `1.4 GB`.
pub fn bytes_label(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", scaled(bytes as f64 / 1_000.0)),
        1_000_000..1_000_000_000 => format!("{} MB", scaled(bytes as f64 / 1_000_000.0)),
        _ => format!("{} GB", scaled(bytes as f64 / 1_000_000_000.0)),
    }
}

/// One decimal place, except that a whole number keeps none: `148 MB`, not `148.0 MB`.
fn scaled(value: f64) -> String {
    let rounded = format!("{value:.1}");
    match rounded.strip_suffix(".0") {
        Some(whole) => whole.to_owned(),
        None => rounded,
    }
}

/// Every snapshot of a list as one line each, in the order the list holds them: which snapshot,
/// which save, its in-game date, its size and the file it was imported from.
pub fn snapshot_lines(snapshots: &[Snapshot]) -> Vec<String> {
    snapshots.iter().map(snapshot_line).collect()
}

/// Reformat only displayed game dates; snapshot IDs and catalog metadata remain untouched.
pub fn snapshot_lines_formatted(snapshots: &[Snapshot], display: &Preferences) -> Vec<String> {
    snapshots
        .iter()
        .map(|snapshot| {
            format!(
                "snapshot {}  ·  {}  ·  {}  ·  {}  ·  {}",
                snapshot.id,
                snapshot
                    .game_date
                    .as_deref()
                    .map(|date| display.game_date_text(date))
                    .unwrap_or_else(|| "no date".into()),
                snapshot.save_name,
                save_size(snapshot),
                snapshot.source,
            )
        })
        .collect()
}

pub fn snapshot_line(snapshot: &Snapshot) -> String {
    format!(
        "snapshot {}  ·  {}  ·  {}  ·  {}  ·  {}",
        snapshot.id,
        snapshot.game_date.as_deref().unwrap_or("no date"),
        snapshot.save_name,
        save_size(snapshot),
        snapshot.source,
    )
}

/// The size a snapshot records, which is its save file's, not its rows'.
fn save_size(snapshot: &Snapshot) -> String {
    format!("{} save", bytes_label(snapshot.size_bytes.max(0) as u64))
}

/// A file's own name, for a message that does not need the whole path: the row it names is
/// already on screen.
fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{DateStyle, Zone};
    use std::time::{Duration, UNIX_EPOCH};

    fn iso_utc_seconds() -> Preferences {
        Preferences {
            date_style: DateStyle::Iso,
            zone: Zone::Utc,
            seconds: true,
            ..Preferences::default()
        }
    }

    fn date(year: u16, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }

    fn save() -> &'static Path {
        Path::new("/saves/Benfica.fm")
    }

    fn copy(name: &str, game_date: Option<Date>, bytes: u64) -> Backup {
        Backup {
            path: PathBuf::from(format!("/backups/Benfica/{name}.fm")),
            save_name: String::from("Benfica"),
            game_date,
            bytes,
            created: UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        }
    }

    fn snapshot(id: i64, source: &str, bytes: i64) -> Snapshot {
        Snapshot {
            id,
            source: String::from(source),
            save_name: String::from("Benfica"),
            game: String::from("FM27"),
            build: String::from("2700"),
            game_date: Some(format!("203{id}-06-30")),
            size_bytes: bytes,
            imported_at: String::from("2033-06-30 12:00:00"),
        }
    }

    fn pane() -> SavesView {
        let mut pane = SavesView::new();
        pane.begin(save(), Some(date(2034, 6, 30)), Path::new("/backups"));
        pane
    }

    #[test]
    fn the_same_save_uses_its_latest_date_for_restore() {
        let mut pane = pane();
        let candidate = copy("candidate", Some(date(2035, 6, 30)), 1);
        assert_eq!(restore_step(pane.save_date(), &candidate), Step::Apply);

        assert!(!pane.begin(save(), Some(date(2036, 6, 30)), Path::new("/backups")));

        assert!(
            matches!(restore_step(pane.save_date(), &candidate), Step::Confirm(_)),
            "a newer date at the same path did not change the restore decision"
        );
    }

    #[test]
    fn a_copy_row_names_when_it_was_taken_the_game_date_and_the_size() {
        let made = copy(
            "Benfica-2033-06-30-20231114T221320000Z",
            Some(date(2033, 6, 30)),
            148_000_000,
        );
        assert_eq!(
            backup_row(&made, &iso_utc_seconds()),
            "2023-11-14 22:13:20  ·  2033-06-30  ·  148 MB"
        );
        let undated = copy("Benfica-no-date-20231114T221320000Z", None, 72_500);
        assert_eq!(
            backup_row(&undated, &iso_utc_seconds()),
            "2023-11-14 22:13:20  ·  no date  ·  72.5 KB"
        );
    }

    #[test]
    fn a_taken_label_reads_the_stamp_the_name_carries() {
        assert_eq!(
            taken_label(
                UNIX_EPOCH + Duration::from_secs(1_700_000_000),
                &iso_utc_seconds()
            ),
            "2023-11-14 22:13:20"
        );
        assert_eq!(
            taken_label(UNIX_EPOCH, &iso_utc_seconds()),
            "1970-01-01 00:00:00"
        );
    }

    #[test]
    fn a_size_reads_in_the_unit_a_reader_expects() {
        assert_eq!(bytes_label(72_500), "72.5 KB");
        assert_eq!(bytes_label(148_000_000), "148 MB");
        assert_eq!(bytes_label(1_400_000_000), "1.4 GB");
        assert_eq!(bytes_label(0), "0 KB");
    }

    #[test]
    fn the_folder_line_names_the_folder_and_how_many_copies_it_holds() {
        let copies = [
            copy("a", Some(date(2033, 6, 30)), 1),
            copy("b", Some(date(2033, 6, 30)), 1),
        ];
        assert_eq!(
            folder_line(backup_folder(&copies), Path::new("/backups"), copies.len()),
            "/backups/Benfica  ·  2 backups"
        );
        assert_eq!(
            folder_line(backup_folder(&copies[..1]), Path::new("/backups"), 1),
            "/backups/Benfica  ·  1 backup"
        );
        assert_eq!(
            folder_line(None, Path::new("/backups"), 0),
            "nothing backed up under /backups yet"
        );
    }

    #[test]
    fn a_click_on_an_older_copy_asks_first_and_names_both_dates() {
        let older = copy("older", Some(date(2033, 1, 1)), 148_000_000);
        let Step::Confirm(confirm) = restore_step(Some(date(2034, 6, 30)), &older) else {
            panic!("a copy a year older restored without asking");
        };
        assert_eq!(confirm.backup_date, date(2033, 1, 1));
        assert_eq!(confirm.save_date, date(2034, 6, 30));
        let question = confirm.question(&iso_utc_seconds());
        assert!(
            question.contains("2033-01-01"),
            "the copy's date: {question}"
        );
        assert!(
            question.contains("2034-06-30"),
            "the save's date: {question}"
        );
    }

    #[test]
    fn a_click_on_a_copy_that_is_not_older_restores_it() {
        let today = Some(date(2034, 6, 30));
        let same = copy("same", Some(date(2034, 6, 30)), 1);
        let later = copy("later", Some(date(2034, 7, 1)), 1);
        let undated = copy("undated", None, 1);
        assert_eq!(restore_step(today, &same), Step::Apply);
        assert_eq!(restore_step(today, &later), Step::Apply);
        // A copy the name does not date cannot be shown to be older, so the store's own guard
        // is left to refuse it if it is.
        assert_eq!(restore_step(today, &undated), Step::Apply);
        assert_eq!(
            restore_step(None, &copy("old", Some(date(2000, 1, 1)), 1)),
            Step::Apply
        );
    }

    #[test]
    fn a_backup_report_names_the_copy_and_every_path_it_evicted() {
        let mut pane = pane();
        let made = copy("new", Some(date(2034, 6, 30)), 148_000_000);
        let evicted = vec![
            PathBuf::from("/backups/Benfica/oldest.fm"),
            PathBuf::from("/backups/Benfica/older.fm"),
        ];
        let line = pane.backed_up(save(), made.clone(), evicted.clone(), 4210.0);
        assert_eq!(
            line,
            "backed up /saves/Benfica.fm in 4210 ms: \
             /backups/Benfica/new.fm; evicted 2 files"
        );
        assert_eq!(pane.backups().len(), 1);
        assert_eq!(pane.backups()[0].path, made.path);
        let outcome = pane
            .backup_action()
            .outcome()
            .expect("a finished backup has an outcome");
        assert_eq!(outcome.summary, "Backed up as new.fm");
        assert_eq!(
            outcome.details,
            [
                String::from("evicted oldest.fm"),
                String::from("evicted older.fm"),
            ]
        );
        assert!(!outcome.failed);
    }

    #[test]
    fn a_failed_backup_says_which_save_it_stopped_on() {
        let mut pane = pane();
        pane.backing_up();
        assert!(pane.backup_action().running());
        assert!(pane.backup_action().outcome().is_none());
        let line = pane.backup_failed(save(), String::from("no room left"));
        assert_eq!(line, "backing up /saves/Benfica.fm failed: no room left");
        let outcome = pane
            .backup_action()
            .outcome()
            .expect("a failure is reported");
        assert!(outcome.failed);
        assert_eq!(outcome.summary, "no room left");
    }

    #[test]
    fn a_restore_moves_the_save_date_to_the_copy_it_put_back() {
        let mut pane = pane();
        let older = copy("older", Some(date(2033, 1, 1)), 1);
        pane.folder(Ok(vec![older.clone()]), Path::new("/backups"));
        pane.ask(Confirm {
            backup: older.path.clone(),
            save_date: date(2034, 6, 30),
            backup_date: date(2033, 1, 1),
        });
        pane.restoring();
        assert!(pane.confirm().is_none(), "the answered question stayed");
        assert!(pane.restore_action().running());

        let line = pane.restored(save(), &older.path, 88.0, &iso_utc_seconds());
        assert_eq!(
            line,
            "restored /backups/Benfica/older.fm over /saves/Benfica.fm in 88 ms"
        );
        assert_eq!(pane.save_date(), Some(date(2033, 1, 1)));
        let outcome = pane.restore_action().outcome().expect("a restore reports");
        assert_eq!(outcome.summary, "Restored older.fm over this save.");
        assert_eq!(
            outcome.details,
            [String::from("The save is back at 2033-01-01.")]
        );
        // The same copy is now as old as the save, so a second click needs no question.
        assert_eq!(restore_step(pane.save_date(), &older), Step::Apply);
    }

    #[test]
    fn a_refused_restore_keeps_the_list_the_click_came_from() {
        let mut pane = pane();
        let older = copy("older", Some(date(2033, 1, 1)), 1);
        pane.folder(Ok(vec![older.clone()]), Path::new("/backups"));
        pane.restoring();
        let line = pane.restore_failed(
            save(),
            &older.path,
            String::from("the copy at /backups/x.fm holds \"Other\", not \"Benfica\""),
        );
        assert!(line.starts_with("restoring /backups/Benfica/older.fm over /saves/Benfica.fm"));
        assert_eq!(pane.backups().len(), 1);
        assert_eq!(pane.backups()[0].path, older.path);
        let outcome = pane.restore_action().outcome().expect("a refusal reports");
        assert!(outcome.failed, "a refusal does not read as a success");
        assert!(outcome.summary.contains("not \"Benfica\""));
    }

    #[test]
    fn the_prune_list_names_what_it_would_delete_oldest_first() {
        let snapshots = [
            snapshot(3, "/saves/Benfica.fm", 400_000_000),
            snapshot(2, "/saves/Porto.fm", 100_000_000),
        ];
        let mut pane = pane();
        // The store returns the newest first.
        pane.take_prunable(Ok(snapshots.to_vec()));
        let listed = pane.prunable();
        assert_eq!(
            listed
                .iter()
                .map(|snapshot| snapshot.id)
                .collect::<Vec<_>>(),
            [2, 3]
        );
        let lines = snapshot_lines(listed);
        assert!(lines[0].starts_with(
            "snapshot 2  ·  2032-06-30  ·  Benfica  ·  100 MB save  ·  /saves/Porto.fm"
        ));
        assert!(lines[1].starts_with("snapshot 3"));
    }

    #[test]
    fn a_prune_reports_the_catalog_growth_and_empties_the_list_it_acted_on() {
        let mut pane = pane();
        let doomed = vec![snapshot(2, "/saves/Benfica.fm", 400_000_000)];
        pane.take_prunable(Ok(doomed.clone()));
        pane.pruning();
        assert!(pane.prune_action().running());

        let line = pane.pruned(doomed, 1_400_000_000, 380_000_000, 3_100.0);
        assert_eq!(
            line,
            "pruned 1 snapshot in 3100 ms; the catalog went from 1.4 GB to 380 MB"
        );
        assert!(
            pane.prunable().is_empty(),
            "the deleted snapshots stayed listed"
        );
        let outcome = pane.prune_action().outcome().expect("a prune reports");
        assert_eq!(
            outcome.summary,
            "Pruned 1 snapshot; the catalog went from 1.4 GB to 380 MB."
        );
        assert!(outcome.details[0].starts_with("snapshot 2"));
    }

    #[test]
    fn a_dry_run_lists_what_a_prune_would_delete_and_deletes_nothing() {
        let mut pane = pane();
        let line = pane.dry_run(Ok(vec![snapshot(2, "/saves/Benfica.fm", 400_000_000)]));
        assert!(
            line.contains("a dry run found 1 snapshot to prune"),
            "{line}"
        );
        assert_eq!(pane.prunable().len(), 1);
        let outcome = pane.prune_action().outcome().expect("a dry run reports");
        assert!(outcome.summary.contains("the catalog is untouched"));
        assert_eq!(outcome.details.len(), 1);
    }

    #[test]
    fn nothing_to_prune_says_so_rather_than_naming_a_deletion() {
        assert_eq!(
            prune_effect(PRUNE_KEEP, 0),
            "Nothing to prune: every save keeps its newest 3 snapshots."
        );
        let effect = prune_effect(PRUNE_KEEP, 4);
        assert!(effect.starts_with("Prune deletes these 4 snapshots and vacuums"));
        assert!(
            !effect.contains("GB"),
            "a save's size is not the rows': {effect}"
        );
        assert!(effect.contains("Backups and save files are not touched."));
    }

    #[test]
    fn the_prune_heading_counts_the_catalog_not_only_what_a_prune_takes() {
        // A catalog with snapshots and nothing to prune does not read as an empty catalog.
        assert_eq!(
            catalog_heading(5, Some(1_400_000_000), 0),
            "5 snapshots in the catalog  ·  1.4 GB on disk  ·  nothing to prune"
        );
        assert_eq!(
            catalog_heading(7, Some(2_000_000_000), 2),
            "7 snapshots in the catalog  ·  2 GB on disk  ·  2 to prune"
        );
        assert_eq!(
            catalog_heading(1, None, 0),
            "1 snapshot in the catalog  ·  nothing to prune"
        );
        assert_eq!(
            catalog_heading(0, Some(40_000), 0),
            "The catalog holds no snapshots yet"
        );
    }

    #[test]
    fn the_copies_label_names_no_path() {
        let mut pane = pane();
        assert_eq!(pane.copies_label(), "no backups yet");
        pane.folder(
            Ok(vec![copy("a", Some(date(2033, 6, 30)), 1)]),
            Path::new("/backups"),
        );
        assert_eq!(pane.copies_label(), "1 backup");
        pane.folder(
            Ok(vec![
                copy("a", Some(date(2033, 6, 30)), 1),
                copy("b", Some(date(2033, 6, 30)), 1),
            ]),
            Path::new("/backups"),
        );
        assert_eq!(pane.copies_label(), "2 backups");
        assert!(!pane.shows_paths());
        pane.toggle_paths();
        assert!(pane.shows_paths());
    }

    #[test]
    fn an_effect_line_says_which_of_the_three_acts_a_click_is() {
        assert!(
            backup_effect(fm_core::backup::DEFAULT_KEEP)
                .contains("The save file itself is not touched.")
        );
        assert!(RESTORE_EFFECT.contains("replaces this save file"));
        assert!(RESTORE_EFFECT.contains("the copy is not touched"));
    }

    #[test]
    fn an_outcome_for_another_save_is_logged_and_leaves_the_pane_alone() {
        let mut pane = pane();
        let made = copy("new", Some(date(2034, 6, 30)), 1);
        let line = pane.backed_up(Path::new("/saves/Other.fm"), made, Vec::new(), 12.0);
        assert!(line.starts_with("backed up /saves/Other.fm in 12 ms"));
        assert!(pane.backups().is_empty());
        assert_eq!(pane.backup_action(), &Action::Idle);
    }

    #[test]
    fn moving_to_another_save_forgets_the_question_and_the_last_run() {
        let mut pane = pane();
        let older = copy("older", Some(date(2033, 1, 1)), 1);
        pane.folder(Ok(vec![older.clone()]), Path::new("/backups"));
        pane.ask(Confirm {
            backup: older.path.clone(),
            save_date: date(2034, 6, 30),
            backup_date: date(2033, 1, 1),
        });
        assert!(pane.confirm().is_some());

        let moved = pane.begin(
            Path::new("/saves/Other.fm"),
            Some(date(2030, 1, 1)),
            Path::new("/backups"),
        );
        assert!(moved);
        assert!(pane.confirm().is_none());
        assert_eq!(pane.restore_action(), &Action::Idle);
        assert!(pane.backups().is_empty());
        assert_eq!(pane.save_date(), Some(date(2030, 1, 1)));
    }

    #[test]
    fn opening_the_same_save_again_keeps_what_was_read() {
        let mut pane = pane();
        let older = copy("older", Some(date(2033, 1, 1)), 1);
        pane.folder(Ok(vec![older]), Path::new("/backups"));
        let moved = pane.begin(save(), Some(date(2034, 6, 30)), Path::new("/backups"));
        assert!(!moved);
        assert_eq!(pane.backups().len(), 1);
    }

    #[test]
    fn a_folder_that_cannot_be_read_keeps_the_copies_it_had() {
        let mut pane = pane();
        let older = copy("older", Some(date(2033, 1, 1)), 1);
        pane.folder(Ok(vec![older]), Path::new("/backups"));
        pane.folder(
            Err(String::from("permission denied")),
            Path::new("/backups"),
        );
        assert_eq!(pane.backups().len(), 1);
        assert_eq!(pane.folder_error(), Some("permission denied"));
        // A readable folder clears the error it comes after.
        pane.folder(Ok(Vec::new()), Path::new("/backups"));
        assert!(pane.folder_error().is_none());
        assert!(pane.backups().is_empty());
    }

    #[test]
    fn a_catalog_that_cannot_be_read_says_so_and_lists_nothing() {
        let mut pane = pane();
        pane.take_prunable(Err(String::from("no catalog at /tmp/catalog.sqlite3")));
        assert_eq!(
            pane.prunable_error(),
            Some("no catalog at /tmp/catalog.sqlite3")
        );
        let line = pane.dry_run(Err(String::from("no catalog at /tmp/catalog.sqlite3")));
        assert!(line.starts_with("counting what a prune would delete failed"));
        assert!(
            pane.prune_action()
                .outcome()
                .is_some_and(|outcome| outcome.failed)
        );
    }

    #[test]
    fn stale_async_folder_listings_for_another_save_are_ignored() {
        let mut pane = pane();
        let stale = copy("stale", Some(date(2033, 1, 1)), 1);
        pane.folder_for(
            Path::new("/saves/Other.fm"),
            Ok(vec![stale]),
            Path::new("/backups"),
        );
        assert!(pane.backups().is_empty());

        let current = copy("current", Some(date(2034, 6, 30)), 2);
        pane.folder_for(save(), Ok(vec![current.clone()]), Path::new("/backups"));
        assert_eq!(pane.backups(), &[current]);
    }
}
