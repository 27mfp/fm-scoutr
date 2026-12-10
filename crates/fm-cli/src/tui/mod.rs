//! `fm tui [<catalog.sqlite>] [<save-id>]`: a full-screen terminal browser over one catalog.
//!
//! It is the window's Players tab for a terminal, built on the same pieces the other catalog
//! commands use: the tab's filter and sort (`catalog_players`), the archived profile and the
//! comparison (`player_compare`) and the shortlist file (`fm_store::shortlist`). It reads the
//! catalog read-only and writes only the shortlist, and it leaves nothing on the screen when it
//! ends, however it ends.
//!
//! [`app`] holds the state and what each key does to it, [`ui`] draws it, and this file is the
//! loop that reads keys, carries out the [`app::Effect`]s they ask for and redraws.

mod app;
mod live;
mod ui;

use std::collections::HashSet;
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use fm_store::{Catalog, Snapshot, shortlist};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};

use app::{App, Effect};
use ui::Theme;

use crate::catalog_players::{load_views, select};
use crate::player_compare::{lines, profile};

/// `fm tui [<catalog.sqlite>] [<save-id>]`, the catalog and any `latest` already filled in.
pub(super) fn run(args: &[String]) -> ExitCode {
    if args == ["--live"] {
        if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
            fail!("fm tui --live needs a terminal; use fm live or fm inbox --json for a pipe");
            return ExitCode::FAILURE;
        }
        return with_terminal(|terminal, _| live::Panel::default().show(terminal).map(|_| ()));
    }
    let (database, id) = match args {
        [database] => (database, None),
        [database, id] => match id.parse::<i64>() {
            Ok(id) => (database, Some(id)),
            Err(_) => return super::usage_error(),
        },
        _ => return super::usage_error(),
    };
    // Everything that can fail for an ordinary reason fails here, before the screen is taken
    // over, so its message stays on the terminal the user can read.
    if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
        fail!("fm tui needs a terminal; fm catalog-players prints the same players for a pipe");
        return ExitCode::FAILURE;
    }
    match start(database, id) {
        Ok((catalog, app)) => browse(&catalog, app),
        Err(message) => {
            fail!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// The catalog and the browser's first state: on the picker, or on a snapshot's players.
fn start(database: &str, id: Option<i64>) -> Result<(Catalog, App), String> {
    if !Path::new(database).exists() {
        return Err(format!("no catalog at {database}; fm import makes one"));
    }
    let catalog = Catalog::open_read_only(database).map_err(|error| error.to_string())?;
    let snapshots = catalog.snapshots().map_err(|error| error.to_string())?;
    if snapshots.is_empty() {
        return Err("the catalog holds no snapshot yet; fm import adds one".into());
    }
    let mut app = App::new(snapshots);
    if let Some(id) = id {
        let snapshot = catalog.snapshot(id).map_err(|error| error.to_string())?;
        let (players, starred) = load(&catalog, &snapshot)?;
        app.open(snapshot, players, starred);
    }
    Ok((catalog, app))
}

fn load(
    catalog: &Catalog,
    snapshot: &Snapshot,
) -> Result<(Vec<fm_store::filters::PlayerView>, HashSet<i64>), String> {
    let players = load_views(catalog, snapshot.id)?;
    Ok((players, starred_in(&snapshot.save_name)))
}

fn starred_in(career: &str) -> HashSet<i64> {
    shortlist::load_from(&shortlist::data_path()).players(career)
}

/// Take over the terminal, run the loop and give the terminal back. `try_init` also installs
/// a panic hook that restores it first, so a panic's message is readable too.
fn browse(catalog: &Catalog, mut app: App) -> ExitCode {
    with_terminal(|terminal, theme| event_loop(terminal, catalog, &mut app, theme))
}

fn with_terminal(f: impl FnOnce(&mut DefaultTerminal, Theme) -> std::io::Result<()>) -> ExitCode {
    let mut terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(error) => {
            // `try_init` may have turned raw mode on before the step that failed.
            ratatui::restore();
            fail!("could not start the terminal screen: {error}");
            return ExitCode::FAILURE;
        }
    };
    let theme = Theme {
        colour: super::style::out(),
    };
    let result = f(&mut terminal, theme);
    ratatui::restore();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            fail!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn event_loop(
    terminal: &mut DefaultTerminal,
    catalog: &Catalog,
    app: &mut App,
    theme: Theme,
) -> std::io::Result<()> {
    let mut live = live::Panel::default();
    loop {
        terminal.draw(|frame| ui::draw(frame, app, theme))?;
        if app.quitting() {
            return Ok(());
        }
        // A resize or a focus change needs only the redraw at the top of the loop.
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if app.overlay == app::Overlay::None && live::is_shortcut(key) {
            if live.show(terminal)? {
                return Ok(());
            }
            continue;
        }
        let mut effect = app.key(key);
        // Text typed faster than the catalog can search is searched once, for the last key. Any
        // other key waits for that search, so it moves or opens a row of the new list.
        let mut waiting = None;
        while effect == Some(Effect::Refilter) && event::poll(Duration::ZERO)? {
            let Event::Key(next) = event::read()? else {
                continue;
            };
            if !edits_text(next) {
                waiting = Some(next);
                break;
            }
            match app.key(next) {
                Some(Effect::Refilter) | None => {}
                other => {
                    carry_out(Effect::Refilter, catalog, app);
                    effect = other;
                }
            }
        }
        if let Some(effect) = effect {
            run_effect(terminal, catalog, app, theme, effect)?;
        }
        if let Some(next) = waiting
            && let Some(effect) = app.key(next)
        {
            run_effect(terminal, catalog, app, theme, effect)?;
        }
    }
}

/// A key that types into a text field rather than moving or acting.
fn edits_text(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char(_) | KeyCode::Backspace)
        && !key.modifiers.contains(KeyModifiers::CONTROL)
}

fn run_effect(
    terminal: &mut DefaultTerminal,
    catalog: &Catalog,
    app: &mut App,
    theme: Theme,
    effect: Effect,
) -> std::io::Result<()> {
    if matches!(effect, Effect::OpenSnapshot(_)) {
        app.inform("loading the snapshot's players…");
        terminal.draw(|frame| ui::draw(frame, app, theme))?;
    }
    carry_out(effect, catalog, app);
    Ok(())
}

/// Do what a key asked of the catalog or the shortlist, and tell the state how it went.
fn carry_out(effect: Effect, catalog: &Catalog, app: &mut App) {
    let outcome = match effect {
        Effect::Refilter => refilter(catalog, app),
        Effect::OpenSnapshot(id) => open(catalog, app, id),
        Effect::Profile(uid) => open_profile(catalog, app, uid),
        Effect::Compare(left, right) => compare(catalog, app, left, right),
        Effect::ToggleStar(uid) => toggle_star(app, uid),
    };
    if let Err(message) = outcome {
        app.fail(message);
    }
}

fn snapshot_id(app: &App) -> Result<i64, String> {
    app.snapshot
        .as_ref()
        .map(|snapshot| snapshot.id)
        .ok_or_else(|| "no snapshot is open".to_owned())
}

fn refilter(catalog: &Catalog, app: &mut App) -> Result<(), String> {
    let id = snapshot_id(app)?;
    let filter = app.request.filter()?;
    let matched = select(catalog, id, &app.request, filter, &app.players)?;
    app.set_matched(matched);
    Ok(())
}

fn open(catalog: &Catalog, app: &mut App, id: i64) -> Result<(), String> {
    let snapshot = catalog.snapshot(id).map_err(|error| error.to_string())?;
    let (players, starred) = load(catalog, &snapshot)?;
    app.open(snapshot, players, starred);
    Ok(())
}

fn open_profile(catalog: &Catalog, app: &mut App, uid: i64) -> Result<(), String> {
    let document = profile(catalog, snapshot_id(app)?, uid)?;
    let name = document
        .get("name")
        .and_then(|name| name.as_str())
        .unwrap_or("Player")
        .to_owned();
    // One profile against itself: the comparison's lines already group the identity, the
    // ability, the contract and every attribute, and the left side is the profile.
    app.show_profile(uid, name, lines(&document, &document));
    Ok(())
}

fn compare(catalog: &Catalog, app: &mut App, left: i64, right: i64) -> Result<(), String> {
    let id = snapshot_id(app)?;
    let both = lines(&profile(catalog, id, left)?, &profile(catalog, id, right)?);
    app.show_comparison(both);
    Ok(())
}

/// Star or unstar a player. The file is read again first, because the window or `fm shortlist`
/// may have changed it since this browser started; writing back a copy loaded then would undo
/// their edits.
fn toggle_star(app: &mut App, uid: i64) -> Result<(), String> {
    let career = app
        .snapshot
        .as_ref()
        .map(|snapshot| snapshot.save_name.clone())
        .ok_or("no snapshot is open")?;
    let path = shortlist::data_path();
    // A file that does not parse is refused, not replaced by this one star.
    let mut list = shortlist::try_load_from(&path)?;
    let starred = list.toggle(&career, uid);
    shortlist::save_to(&path, &list)
        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    app.set_starred(list.players(&career));
    // As `fm shortlist` warns: a window that is open writes its own copy back on its next edit.
    const WINDOW: &str = "restart an open fm-scoutr window before it edits the shortlist again";
    app.inform(if starred {
        format!("starred in {career}'s shortlist; {WINDOW}")
    } else {
        format!("removed from {career}'s shortlist; {WINDOW}")
    });
    Ok(())
}
