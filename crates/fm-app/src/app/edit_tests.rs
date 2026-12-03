//! Headless tests of the window's two write paths: the player edit and the squad preset.
//!
//! Both workers run the same checks before they write — the identity must have been read, the
//! save must not have been written since its snapshot, and a **borrowed layout** must have been
//! acknowledged — then name an output beside the source and a **journal** beside the catalog,
//! and offer an **undo** of what they wrote. These tests pin each of those steps through the
//! window's own methods, so a change to how they are arranged has to keep what they do.
//!
//! The refusals and the hand-off to the worker need no real save: a refused edit never opens the
//! file, and a file that is not a container fails inside the writer, after the window has done
//! everything it is responsible for. The round trip — output and journal names, then undo —
//! needs a save the writer accepts, so it runs on request (`--ignored`) against the smallest
//! real save in the roots `docs/developing.md` names, and is skipped where there is none. That
//! save is never written: the test reads it through a link in a scratch folder, and every copy
//! the writer produces lands in that folder.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use fm_core::SaveInfo;
use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{EditOutcome, FmScoutr, Worker};
use crate::player_edit::{EditStatus, PlayerEdit};
use crate::saves::SaveEntry;
use crate::squad_view::SquadRow;

/// The snapshot id every fixture here imports its save as.
const SNAPSHOT: i64 = 41;

/// A folder of its own for one test, removed when the test ends however it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("fm-scoutr-edit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("saves")).expect("create the scratch save folder");
        std::fs::create_dir_all(folder.join("catalog")).expect("create the scratch catalog folder");
        Self(folder)
    }

    fn saves(&self) -> PathBuf {
        self.0.join("saves")
    }

    /// The catalog path the window is given. Nothing imports into it; only its folder matters,
    /// because that is where the journals go.
    fn catalog(&self) -> PathBuf {
        self.0.join("catalog").join("catalog.sqlite3")
    }

    fn journals(&self) -> PathBuf {
        self.0.join("catalog").join("edits")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The window, mounted headlessly with no save roots, once its start-up reads have reported.
///
/// The start-up snapshot read would otherwise land after the fixture's snapshot and replace it.
/// Once it has, `scanning` is held on: an edit's outcome asks for a save rescan, and a rescan
/// reads this machine's real save folders, which would replace the fixture's save list.
fn open(app: &mut TestAppContext, catalog: PathBuf) -> (Entity<FmScoutr>, &mut VisualTestContext) {
    app.update(gpui_component::init);
    let (view, cx) = app.add_window_view(move |window, cx| {
        FmScoutr::with_save_roots(catalog, Instant::now(), window, cx, Vec::new)
    });
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut snapshots = false;
            while (!snapshots || this.scanning) && Instant::now() < deadline {
                if let Ok(event) = this.events.recv_timeout(Duration::from_millis(50)) {
                    snapshots |= matches!(event, Worker::Snapshots(_));
                    this.apply(vec![event], cx);
                }
            }
            this.scanning = true;
        });
    });
    (view, cx)
}

/// Apply worker events until `done` holds, or fail after `limit`.
fn wait_until(
    view: &Entity<FmScoutr>,
    cx: &mut VisualTestContext,
    limit: Duration,
    what: &str,
    done: impl Fn(&FmScoutr) -> bool,
) {
    cx.update(|_, app| {
        view.update(app, |this, cx| {
            let deadline = Instant::now() + limit;
            while !done(this) {
                assert!(Instant::now() < deadline, "timed out waiting for {what}");
                if let Ok(event) = this.events.recv_timeout(Duration::from_millis(50)) {
                    this.apply(vec![event], cx);
                }
            }
        });
    });
}

fn with<R>(
    view: &Entity<FmScoutr>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut FmScoutr, &mut gpui::Context<FmScoutr>) -> R,
) -> R {
    cx.update(|_, app| view.update(app, f))
}

fn identity(known_build: bool) -> SaveInfo {
    SaveInfo {
        game: String::from("FM27"),
        build: String::from("27.0.0+2493426"),
        build_number: 2_493_426,
        known_build,
        db_version: String::from("27.0.0+0"),
        game_date: None,
        time_slot: 2,
        section_schemas: Vec::new(),
    }
}

/// A save that is not a container, so a write that gets past the window's checks fails inside
/// the writer rather than producing a copy.
fn not_a_save(folder: &Path, modified: Option<SystemTime>) -> SaveEntry {
    let path = folder.join("synthetic.fm");
    std::fs::write(&path, b"not a container").expect("write the save fixture");
    SaveEntry {
        path,
        name: String::from("Synthetic"),
        file_name: String::from("synthetic.fm"),
        size_bytes: 15,
        modified,
        info: Some(identity(false)),
        error: None,
        read_ms: 0.0,
    }
}

/// Select `entry` and record it as imported at `imported_at` (SQLite's UTC stamp).
fn select(this: &mut FmScoutr, entry: SaveEntry, imported_at: &str) {
    this.snapshots = vec![fm_store::Snapshot {
        id: SNAPSHOT,
        source: entry.path.display().to_string(),
        save_name: entry.name.clone(),
        game: String::from("FM27"),
        build: String::from("test"),
        game_date: None,
        size_bytes: entry.size_bytes as i64,
        imported_at: String::from(imported_at),
    }];
    this.saves = vec![entry];
    this.selected = Some(0);
}

const LONG_AGO: &str = "2000-01-01 00:00:00";
const FAR_AHEAD: &str = "2999-01-01 00:00:00";

fn staged_edit(save: &Path) -> PlayerEdit {
    let mut edit = PlayerEdit::from_profile(
        501,
        save,
        "Synthetic Player",
        r#"{"uid":501,"ability":{"current":130,"potential":152},"attributes":{"passing":16}}"#,
    )
    .expect("the fixture profile stages");
    edit.nudge(2, 1);
    edit
}

fn squad_row(uid: u64, slot: &str) -> SquadRow {
    SquadRow {
        uid,
        name: format!("Player {uid}"),
        cells: vec![
            format!("Player {uid}"),
            String::from("23"),
            String::from("ST"),
            String::from("130"),
            String::from("152"),
            String::from("1000"),
            String::from(slot),
        ],
        json: format!(r#"{{"uid":{uid}}}"#),
    }
}

fn load_squad(this: &mut FmScoutr, save: &Path, rows: Vec<SquadRow>) {
    this.squad.begin(save);
    this.squad.finish(
        save,
        Some(String::from("Synthetic FC")),
        rows,
        String::from("fixture"),
    );
}

fn edit_error(view: &Entity<FmScoutr>, cx: &mut VisualTestContext) -> Option<String> {
    with(view, cx, |this, _| this.edit_error.clone())
}

fn edit_status(view: &Entity<FmScoutr>, cx: &mut VisualTestContext) -> EditStatus {
    with(view, cx, |this, _| {
        this.player_edit
            .as_ref()
            .expect("a staged edit")
            .status
            .clone()
    })
}

fn bulk_error(view: &Entity<FmScoutr>, cx: &mut VisualTestContext) -> Option<String> {
    with(view, cx, |this, _| match &this.bulk_outcome {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    })
}

#[gpui::test]
fn a_player_edit_is_refused_before_the_worker_until_every_check_passes(cx: &mut TestAppContext) {
    let scratch = Scratch::new("player-gates");
    let (view, cx) = open(cx, scratch.catalog());
    let entry = not_a_save(&scratch.saves(), Some(SystemTime::now()));
    let save = entry.path.clone();

    // Nothing staged: the worker has nothing to write.
    with(&view, cx, |this, cx| {
        select(this, entry.clone(), LONG_AGO);
        let mut edit = staged_edit(&save);
        edit.reset_all();
        this.player_edit = Some(edit);
        this.start_player_edit_apply(cx);
    });
    assert_eq!(
        edit_error(&view, cx).as_deref(),
        Some("No field has been changed yet.")
    );

    // An identity that could not be read is refused before anything else about the save.
    with(&view, cx, |this, cx| {
        this.saves[0].info = None;
        this.player_edit = Some(staged_edit(&save));
        this.start_player_edit_apply(cx);
    });
    assert_eq!(
        edit_error(&view, cx).as_deref(),
        Some("This save's identity could not be read, so it cannot be edited.")
    );

    // Written after its snapshot: refused, even with the borrowed layout acknowledged.
    with(&view, cx, |this, cx| {
        this.saves[0].info = Some(identity(true));
        this.player_edit.as_mut().unwrap().confirm_borrowed = true;
        this.start_player_edit_apply(cx);
    });
    assert_eq!(
        edit_error(&view, cx).as_deref(),
        Some(
            "The save was written after this snapshot. Update the catalog before applying an edit."
        )
    );
    assert_eq!(edit_status(&view, cx), EditStatus::Editing);

    // Opening the editor on a save that moved is refused the same way, with its own wording.
    with(&view, cx, |this, cx| {
        this.player_edit = None;
        this.player_profile = Some(super::OpenPlayerProfile {
            save_id: SNAPSHOT,
            ordinal: 0,
            row: fm_store::PlayerRow {
                uid: 501,
                unique_id: None,
                name: "Synthetic Player".into(),
                club_uid: None,
                club: None,
                club_gender: None,
                age: Some(23),
                current_ability: 130,
                potential_ability: Some(152),
                positions: vec!["ST".into()],
                nation_id: None,
                wage: None,
                contract_end: None,
                transfer_value: None,
                position_ratings: Vec::new(),
            },
            detail: super::PlayerProfileLoad::Ready(String::from(
                r#"{"uid":501,"ability":{"current":130,"potential":152}}"#,
            )),
        });
        this.start_player_edit(cx);
        assert!(this.player_edit.is_none());
    });
    assert_eq!(
        edit_error(&view, cx).as_deref(),
        Some(
            "The save was written after this snapshot. Update the catalog before editing, so \
             the staged values come from the file on disk."
        )
    );

    // Imported after its last write, on a borrowed layout with no acknowledgement: refused.
    with(&view, cx, |this, cx| {
        this.snapshots[0].imported_at = String::from(FAR_AHEAD);
        this.saves[0].info = Some(identity(false));
        this.player_edit = Some(staged_edit(&save));
        this.start_player_edit_apply(cx);
    });
    assert_eq!(
        edit_error(&view, cx).as_deref(),
        Some("This build has no registered layout. Confirm the borrowed-layout warning first.")
    );
    assert_eq!(edit_status(&view, cx), EditStatus::Editing);
    assert!(
        !scratch.journals().exists(),
        "a refused edit created the journal folder"
    );

    // A journal folder that cannot be made stops the edit before the worker.
    std::fs::write(scratch.journals(), b"a file where the folder goes").unwrap();
    with(&view, cx, |this, cx| {
        this.player_edit.as_mut().unwrap().confirm_borrowed = true;
        this.start_player_edit_apply(cx);
    });
    let error = edit_error(&view, cx).expect("a journal folder error");
    assert!(
        error.starts_with("Couldn't create the journal folder: "),
        "{error}"
    );
    assert_eq!(edit_status(&view, cx), EditStatus::Editing);
    std::fs::remove_file(scratch.journals()).unwrap();

    // Acknowledged: the window makes the journal folder and hands the write to the worker, whose
    // failure on a file that is not a save comes back as the edit's status.
    with(&view, cx, |this, cx| {
        this.start_player_edit_apply(cx);
        assert_eq!(this.edit_error, None);
    });
    assert_eq!(edit_status(&view, cx), EditStatus::Applying);
    assert!(scratch.journals().is_dir());
    wait_until(
        &view,
        cx,
        Duration::from_secs(30),
        "the edit worker",
        |this| {
            !matches!(
                this.player_edit.as_ref().unwrap().status,
                EditStatus::Applying
            )
        },
    );
    assert!(matches!(edit_status(&view, cx), EditStatus::Failed(_)));
    let written: Vec<_> = std::fs::read_dir(scratch.saves())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(written, vec![std::ffi::OsString::from("synthetic.fm")]);

    // A known build needs no acknowledgement.
    with(&view, cx, |this, cx| {
        this.saves[0].info = Some(identity(true));
        let edit = this.player_edit.as_mut().unwrap();
        edit.confirm_borrowed = false;
        edit.status = EditStatus::Editing;
        this.start_player_edit_apply(cx);
        assert_eq!(this.edit_error, None);
    });
    assert_eq!(edit_status(&view, cx), EditStatus::Applying);
    // A second apply while one is running is ignored.
    with(&view, cx, |this, cx| {
        this.start_player_edit_apply(cx);
        assert_eq!(this.edit_error, None);
    });
    wait_until(
        &view,
        cx,
        Duration::from_secs(30),
        "the edit worker",
        |this| {
            !matches!(
                this.player_edit.as_ref().unwrap().status,
                EditStatus::Applying
            )
        },
    );
}

#[gpui::test]
fn a_player_undo_needs_a_journal_and_reports_into_the_edit(cx: &mut TestAppContext) {
    let scratch = Scratch::new("player-undo");
    let (view, cx) = open(cx, scratch.catalog());
    let entry = not_a_save(&scratch.saves(), None);
    let save = entry.path.clone();
    with(&view, cx, |this, cx| {
        select(this, entry, LONG_AGO);
        let mut edit = staged_edit(&save);
        edit.status = EditStatus::Applied {
            output: save.clone(),
            journal: None,
            edits: 1,
        };
        this.player_edit = Some(edit);
        this.start_player_edit_undo(cx);
    });
    assert_eq!(
        edit_error(&view, cx).as_deref(),
        Some("This edit has no journal to undo.")
    );
    assert!(matches!(edit_status(&view, cx), EditStatus::Applied { .. }));

    // Undo only follows an applied edit.
    with(&view, cx, |this, cx| {
        this.edit_error = None;
        this.player_edit.as_mut().unwrap().status = EditStatus::Editing;
        this.start_player_edit_undo(cx);
    });
    assert_eq!(edit_status(&view, cx), EditStatus::Editing);

    // A journal that does not exist reaches the worker, and its failure lands in the edit.
    with(&view, cx, |this, cx| {
        this.player_edit.as_mut().unwrap().status = EditStatus::Applied {
            output: save.clone(),
            journal: Some(scratch.journals().join("missing.jsonl")),
            edits: 1,
        };
        this.start_player_edit_undo(cx);
    });
    assert_eq!(edit_status(&view, cx), EditStatus::Undoing);
    wait_until(
        &view,
        cx,
        Duration::from_secs(30),
        "the undo worker",
        |this| {
            !matches!(
                this.player_edit.as_ref().unwrap().status,
                EditStatus::Undoing
            )
        },
    );
    assert!(matches!(edit_status(&view, cx), EditStatus::Failed(_)));
}

#[gpui::test]
fn a_squad_preset_is_refused_before_the_worker_until_every_check_passes(cx: &mut TestAppContext) {
    let scratch = Scratch::new("bulk-gates");
    let (view, cx) = open(cx, scratch.catalog());
    let entry = not_a_save(&scratch.saves(), Some(SystemTime::now()));
    let save = entry.path.clone();

    // Nothing pending: nothing happens.
    with(&view, cx, |this, cx| {
        select(this, entry.clone(), LONG_AGO);
        load_squad(this, &save, vec![squad_row(7, "0"), squad_row(3, "1")]);
        this.start_bulk_apply(cx);
        assert!(this.bulk_outcome.is_none());
        assert!(!this.bulk_running);
    });

    with(&view, cx, |this, cx| {
        this.ask_bulk_preset(String::from("Match fit"), cx);
        this.saves[0].info = None;
        this.start_bulk_apply(cx);
    });
    assert_eq!(
        bulk_error(&view, cx).as_deref(),
        Some("This save's identity could not be read, so it cannot be edited.")
    );

    // Written after its snapshot: refused, and the acknowledgement given for it is kept.
    with(&view, cx, |this, cx| {
        this.saves[0].info = Some(identity(false));
        this.bulk_confirm_borrowed = true;
        this.start_bulk_apply(cx);
        assert!(this.bulk_confirm_borrowed);
        assert_eq!(this.bulk_pending.as_deref(), Some("Match fit"));
    });
    assert_eq!(
        bulk_error(&view, cx).as_deref(),
        Some("The save was written after this snapshot. Update the catalog before a bulk edit.")
    );

    // An empty scope is refused before the preset is looked up. First team only is the default,
    // and this squad's first team is empty once its one senior player is gone.
    with(&view, cx, |this, cx| {
        this.snapshots[0].imported_at = String::from(FAR_AHEAD);
        load_squad(this, &save, vec![squad_row(3, "1")]);
        assert!(this.bulk_first_team_only);
        this.start_bulk_apply(cx);
        assert!(this.bulk_confirm_borrowed);
    });
    assert_eq!(
        bulk_error(&view, cx).as_deref(),
        Some("No players are in the chosen squad scope.")
    );

    with(&view, cx, |this, cx| {
        load_squad(this, &save, vec![squad_row(7, "0"), squad_row(3, "1")]);
        this.bulk_pending = Some(String::from("No such preset"));
        this.start_bulk_apply(cx);
        assert!(this.bulk_confirm_borrowed);
    });
    assert_eq!(
        bulk_error(&view, cx).as_deref(),
        Some("Unknown preset \"No such preset\".")
    );

    // A borrowed layout with no acknowledgement is refused.
    with(&view, cx, |this, cx| {
        this.bulk_pending = Some(String::from("Match fit"));
        this.bulk_confirm_borrowed = false;
        this.start_bulk_apply(cx);
    });
    assert_eq!(
        bulk_error(&view, cx).as_deref(),
        Some("This build has no registered layout. Confirm the borrowed-layout warning first.")
    );
    assert!(!scratch.journals().exists());

    // The acknowledgement covers one attempt: spent on a journal folder that cannot be made,
    // the next attempt asks again.
    std::fs::write(scratch.journals(), b"a file where the folder goes").unwrap();
    with(&view, cx, |this, cx| {
        this.bulk_confirm_borrowed = true;
        this.start_bulk_apply(cx);
        assert!(!this.bulk_confirm_borrowed);
        assert!(!this.bulk_running);
        assert_eq!(this.bulk_pending.as_deref(), Some("Match fit"));
    });
    let error = bulk_error(&view, cx).expect("a journal folder error");
    assert!(
        error.starts_with("Couldn't create the journal folder: "),
        "{error}"
    );
    std::fs::remove_file(scratch.journals()).unwrap();
    with(&view, cx, |this, cx| {
        this.start_bulk_apply(cx);
    });
    assert_eq!(
        bulk_error(&view, cx).as_deref(),
        Some("This build has no registered layout. Confirm the borrowed-layout warning first.")
    );

    // Acknowledged: the pending preset is consumed, the save is remembered for the outcome and
    // the worker's failure on a file that is not a save comes back as the outcome.
    with(&view, cx, |this, cx| {
        this.bulk_confirm_borrowed = true;
        this.start_bulk_apply(cx);
        assert!(!this.bulk_confirm_borrowed);
        assert!(this.bulk_pending.is_none());
        assert!(this.bulk_running);
        assert!(this.bulk_outcome.is_none());
        assert_eq!(this.bulk_save.as_deref(), Some(save.as_path()));
    });
    assert!(scratch.journals().is_dir());
    wait_until(
        &view,
        cx,
        Duration::from_secs(30),
        "the bulk worker",
        |this| !this.bulk_running,
    );
    assert!(bulk_error(&view, cx).is_some());

    // A known build needs no acknowledgement.
    with(&view, cx, |this, cx| {
        this.saves[0].info = Some(identity(true));
        this.ask_bulk_preset(String::from("Match fit"), cx);
        assert!(this.bulk_outcome.is_none());
        this.start_bulk_apply(cx);
        assert!(this.bulk_running);
    });
    wait_until(
        &view,
        cx,
        Duration::from_secs(30),
        "the bulk worker",
        |this| !this.bulk_running,
    );
}

#[gpui::test]
fn a_squad_undo_follows_the_last_outcome_s_journal(cx: &mut TestAppContext) {
    let scratch = Scratch::new("bulk-undo");
    let (view, cx) = open(cx, scratch.catalog());
    let entry = not_a_save(&scratch.saves(), None);
    let save = entry.path.clone();
    let outcome = |journal: Option<PathBuf>| EditOutcome {
        output: save.clone(),
        journal,
        edits: 2,
        players: 1,
        ms: 0.0,
    };

    // No outcome, a failed one, or one without a journal: nothing to undo.
    with(&view, cx, |this, cx| {
        select(this, entry, LONG_AGO);
        this.start_bulk_undo(cx);
        assert!(!this.bulk_running);
        this.bulk_outcome = Some(Err(String::from("failed")));
        this.start_bulk_undo(cx);
        assert!(!this.bulk_running);
        this.bulk_outcome = Some(Ok(outcome(None)));
        this.start_bulk_undo(cx);
        assert!(!this.bulk_running);
    });

    // The undo reports against the save the window remembered when it started; a window that
    // has moved to another save by then only logs it.
    with(&view, cx, |this, cx| {
        this.bulk_save = Some(PathBuf::from("/nonexistent/other.fm"));
        this.bulk_outcome = Some(Ok(outcome(Some(scratch.journals().join("missing.jsonl")))));
        this.start_bulk_undo(cx);
        assert!(this.bulk_running);
        this.bulk_save = Some(save.clone());
    });
    wait_until(
        &view,
        cx,
        Duration::from_secs(30),
        "the undo worker",
        |this| !this.bulk_running,
    );
    assert!(with(&view, cx, |this, _| matches!(
        this.bulk_outcome,
        Some(Ok(_))
    )));

    // With no remembered save the undo reports against the output it reverses, which is not the
    // save the window holds, so the outcome it replaces stays.
    with(&view, cx, |this, cx| {
        this.bulk_save = None;
        this.start_bulk_undo(cx);
        assert!(this.bulk_running);
    });
    wait_until(
        &view,
        cx,
        Duration::from_secs(30),
        "the undo worker",
        |this| !this.bulk_running,
    );
    assert!(with(&view, cx, |this, _| matches!(
        this.bulk_outcome,
        Some(Ok(_))
    )));

    // Remembered: the failure becomes the outcome.
    with(&view, cx, |this, cx| {
        this.bulk_save = Some(save.clone());
        this.start_bulk_undo(cx);
        assert!(this.bulk_running);
    });
    wait_until(
        &view,
        cx,
        Duration::from_secs(30),
        "the undo worker",
        |this| !this.bulk_running,
    );
    assert!(bulk_error(&view, cx).is_some());
}

/// The real saves `docs/developing.md` names — the live save (`$FM27_SCOUT/state/current.fm`)
/// and the saves beside the scout folder — smallest first: the round trip decodes and rewrites
/// the whole database section twice per edit, which in a debug build costs about 0.7 GB and half
/// a minute on a small save and twice both on a full one.
fn real_saves() -> Vec<PathBuf> {
    let Some(scout) = std::env::var_os("FM27_SCOUT")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Games/FM27-test/scout"))
        })
    else {
        return Vec::new();
    };
    let mut saves: Vec<(u64, PathBuf)> = std::fs::read_dir(scout.join("../saves"))
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .chain([scout.join("state/current.fm")])
        .filter(|path| path.extension().is_some_and(|extension| extension == "fm"))
        .filter_map(|path| Some((std::fs::metadata(&path).ok()?.len(), path)))
        .filter(|(size, _)| *size > 0)
        .collect();
    saves.sort();
    saves.into_iter().map(|(_, path)| path).collect()
}

/// The first real save that opens and names a managed club with a first team, and that squad.
fn real_squad() -> Option<(PathBuf, Vec<SquadRow>)> {
    real_saves().into_iter().find_map(|path| {
        let opened = fm_core::SaveFile::open(&path).ok()?;
        let club = opened
            .table_limited("managed-clubs", 1)
            .ok()??
            .rows
            .first()
            .and_then(|row| crate::squad_view::club(row))?;
        let json = fm_core::players::read_club(opened.container(), opened.info(), club.0).ok()?;
        let rows = crate::squad_view::rows(&json);
        rows.iter()
            .any(|row| row.cells.get(6).is_some_and(|slot| slot == "0"))
            .then_some((path, rows))
    })
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// `<stem> (<suffix> YYYY-MM-DD HH-MM).fm`, beside `source`.
fn assert_copy_of(output: &Path, source: &Path, suffix: &str) {
    assert_eq!(output.parent(), source.parent(), "{}", output.display());
    let stem = source.file_stem().unwrap().to_string_lossy();
    let name = file_name(output);
    assert!(
        name.starts_with(&format!("{stem} ({suffix} ")) && name.ends_with(").fm"),
        "{name} is not a {suffix} copy of {stem}"
    );
    assert!(output.is_file(), "{} was not written", output.display());
}

/// `<catalog folder>/edits/<stem>-YYYY-MM-DD-HHMMSS.jsonl`.
fn assert_journal_of(journal: &Path, source: &Path, scratch: &Scratch) {
    assert_eq!(journal.parent(), Some(scratch.journals().as_path()));
    let stem = source.file_stem().unwrap().to_string_lossy();
    let name = file_name(journal);
    assert!(
        name.starts_with(&format!("{stem}-")) && name.ends_with(".jsonl"),
        "{name} is not a journal of {stem}"
    );
    assert!(journal.is_file(), "{} was not written", journal.display());
}

/// Not part of the default run: four whole-save rewrites hold about 0.7 GB for most of a minute
/// even on a small save, and beside the rest of the suite that is enough for a desktop's OOM
/// daemon to kill the test binary. Run it on its own with
/// `cargo test -p fm-app real_save -- --ignored`.
#[gpui::test]
#[ignore = "rewrites a real save four times; run with --ignored"]
fn both_edits_write_a_copy_and_a_journal_and_undo_them_on_a_real_save(cx: &mut TestAppContext) {
    let Some((real, rows)) = real_squad() else {
        return;
    };
    let scratch = Scratch::new("round-trip");
    // A link, so the save is read where it is and every copy lands in the scratch folder.
    let source = scratch.saves().join("real.fm");
    std::os::unix::fs::symlink(&real, &source).expect("link the real save");
    let mut entries = Vec::new();
    crate::saves::discover(&[scratch.saves()], |entry| entries.push(entry));
    let entry = entries.pop().expect("the linked save is discovered");
    assert!(entry.info.is_some(), "{:?}", entry.error);
    let first = rows
        .iter()
        .find(|row| row.cells.get(6).is_some_and(|slot| slot == "0"))
        .expect("a first-team player")
        .clone();

    let (view, cx) = open(cx, scratch.catalog());
    with(&view, cx, |this, _| {
        select(this, entry, FAR_AHEAD);
        load_squad(this, &source, rows);
    });

    // The player edit: one attribute moved by one.
    let mut edit = PlayerEdit::from_profile(first.uid as u32, &source, &first.name, &first.json)
        .expect("the live player stages");
    let index = edit
        .fields
        .iter()
        .position(|field| field.key.starts_with("attribute."))
        .expect("an attribute to edit");
    let field = &edit.fields[index];
    edit.nudge(index, if field.staged == field.max { -1 } else { 1 });
    edit.confirm_borrowed = true;
    with(&view, cx, |this, cx| {
        this.player_edit = Some(edit);
        this.start_player_edit_apply(cx);
        assert_eq!(this.edit_error, None);
    });
    wait_until(&view, cx, Duration::from_secs(600), "the edit", |this| {
        !matches!(
            this.player_edit.as_ref().unwrap().status,
            EditStatus::Applying
        )
    });
    let EditStatus::Applied {
        output,
        journal,
        edits,
    } = edit_status(&view, cx)
    else {
        panic!("the edit failed: {:?}", edit_status(&view, cx));
    };
    assert_eq!(edits, 1);
    assert_copy_of(&output, &source, "edited");
    assert_journal_of(journal.as_deref().expect("a journal"), &source, &scratch);

    with(&view, cx, |this, cx| this.start_player_edit_undo(cx));
    wait_until(&view, cx, Duration::from_secs(600), "the undo", |this| {
        !matches!(
            this.player_edit.as_ref().unwrap().status,
            EditStatus::Undoing
        )
    });
    let EditStatus::Undone { output: undone } = edit_status(&view, cx) else {
        panic!("the undo failed: {:?}", edit_status(&view, cx));
    };
    assert_copy_of(&undone, &output, "undone");
    let _ = std::fs::remove_file(&output);
    let _ = std::fs::remove_file(&undone);

    // The squad preset, over the first team.
    with(&view, cx, |this, cx| {
        this.ask_bulk_preset(String::from("Match fit"), cx);
        this.bulk_confirm_borrowed = true;
        this.start_bulk_apply(cx);
        assert!(this.bulk_running, "{:?}", bulk_error_of(this));
    });
    wait_until(&view, cx, Duration::from_secs(600), "the preset", |this| {
        !this.bulk_running
    });
    let (output, journal, players) = with(&view, cx, |this, _| match &this.bulk_outcome {
        Some(Ok(report)) => (
            report.output.clone(),
            report.journal.clone(),
            report.players,
        ),
        other => panic!(
            "the preset failed: {:?}",
            other.as_ref().map(|r| r.as_ref().err())
        ),
    });
    let first_team = with(&view, cx, |this, _| {
        let mut uids: Vec<u64> = this
            .squad
            .rows()
            .iter()
            .filter(|row| row.cells.get(6).is_some_and(|slot| slot == "0"))
            .map(|row| row.uid)
            .collect();
        uids.sort_unstable();
        uids.dedup();
        uids.len()
    });
    assert_eq!(players, first_team);
    assert_copy_of(&output, &source, "bulk edited");
    assert_journal_of(journal.as_deref().expect("a journal"), &source, &scratch);

    with(&view, cx, |this, cx| {
        this.start_bulk_undo(cx);
        assert!(this.bulk_running);
    });
    wait_until(
        &view,
        cx,
        Duration::from_secs(600),
        "the preset undo",
        |this| !this.bulk_running,
    );
    let (undone, journal, players) = with(&view, cx, |this, _| match &this.bulk_outcome {
        Some(Ok(report)) => (
            report.output.clone(),
            report.journal.clone(),
            report.players,
        ),
        other => panic!(
            "the undo failed: {:?}",
            other.as_ref().map(|r| r.as_ref().err())
        ),
    });
    assert_eq!((journal, players), (None, 0));
    assert_copy_of(&undone, &output, "undone");
}

fn bulk_error_of(this: &FmScoutr) -> Option<&str> {
    match &this.bulk_outcome {
        Some(Err(error)) => Some(error.as_str()),
        _ => None,
    }
}
