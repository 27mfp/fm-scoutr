//! What `fm tui` remembers and how a key changes it, with no terminal and no catalog in sight.
//!
//! A key never reads the catalog or writes the shortlist: it changes the state and, when the
//! catalog or a file has to be asked, returns an [`Effect`] for the event loop to carry out and
//! report back through [`App::set_matched`], [`App::show_profile`] and their siblings. That keeps
//! every transition a plain function of the state and the key, which the tests below drive.

use std::cell::Cell;
use std::collections::HashSet;

use fm_store::Snapshot;
use fm_store::filters::PlayerView;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::catalog_players::{Request, SortKey, sort};
use crate::player_compare::Line;

/// The screen on show. The overlays below sit on top of the players table only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Snapshots,
    Players,
    Profile,
    Compare,
}

/// A box over the players table that takes the keys while it is open.
#[derive(Debug, PartialEq, Eq)]
pub enum Overlay {
    None,
    Help,
    /// The name search; `before` is what Esc puts back.
    Search {
        before: String,
    },
    Form(Form),
}

/// The filter form: one text box per bound, edited in place and applied together.
#[derive(Debug, PartialEq, Eq)]
pub struct Form {
    pub values: Vec<String>,
    pub focus: usize,
    /// Why the last Enter was refused.
    pub error: Option<String>,
}

/// The form's labels, in the order of [`form_fields`].
pub const FORM_LABELS: [&str; 10] = [
    "Club",
    "Position",
    "Min CA",
    "Max CA",
    "Min PA",
    "Max PA",
    "Min age",
    "Max age",
    "Max wage",
    "Max value",
];

fn form_fields(request: &mut Request) -> [&mut String; 10] {
    [
        &mut request.club,
        &mut request.position,
        &mut request.min_ca,
        &mut request.max_ca,
        &mut request.min_pa,
        &mut request.max_pa,
        &mut request.min_age,
        &mut request.max_age,
        &mut request.max_wage,
        &mut request.max_value,
    ]
}

/// Something only the event loop can do: read the catalog or write the shortlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The filter changed: select the players again.
    Refilter,
    OpenSnapshot(i64),
    Profile(i64),
    /// The first uid is the player marked earlier, the second the one chosen now.
    Compare(i64, i64),
    ToggleStar(i64),
}

/// A message for the footer.
#[derive(Debug, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub error: bool,
}

/// A scroll position that the renderer, which alone knows the size of the screen, keeps in
/// range; a key moves it by what the last frame measured.
#[derive(Debug, Default)]
pub struct Scroll {
    offset: Cell<usize>,
    content: Cell<usize>,
    page: Cell<usize>,
}

impl Scroll {
    pub fn offset(&self) -> usize {
        self.offset.get()
    }

    /// Tell the scroll how many lines there are and how many fit.
    pub fn fit(&self, content: usize, viewport: usize) {
        self.content.set(content);
        self.page.set(viewport.max(1));
        self.offset.set(self.offset.get().min(self.max()));
    }

    /// Scroll just far enough that `selected` is in view, for a list whose cursor moves.
    pub fn follow(&self, selected: usize, content: usize, viewport: usize) {
        self.content.set(content);
        self.page.set(viewport.max(1));
        let mut offset = self.offset.get();
        if selected < offset {
            offset = selected;
        } else if selected >= offset + viewport.max(1) {
            offset = selected + 1 - viewport.max(1);
        }
        self.offset.set(offset.min(self.max()));
    }

    fn max(&self) -> usize {
        self.content.get().saturating_sub(self.page.get())
    }

    fn page(&self) -> usize {
        self.page.get().max(2) - 1
    }

    fn by(&self, delta: isize) {
        let moved = self.offset.get().saturating_add_signed(delta);
        self.offset.set(moved.min(self.max()));
    }

    fn end(&self) {
        self.offset.set(self.max());
    }

    fn start(&self) {
        self.offset.set(0);
    }

    /// The keys every scrolling view shares; whether one moved it.
    fn key(&self, code: KeyCode) -> bool {
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.by(-1),
            KeyCode::Down | KeyCode::Char('j') => self.by(1),
            KeyCode::PageUp => self.by(-(self.page() as isize)),
            KeyCode::PageDown | KeyCode::Char(' ') => self.by(self.page() as isize),
            KeyCode::Home | KeyCode::Char('g') => self.start(),
            KeyCode::End | KeyCode::Char('G') => self.end(),
            _ => return false,
        }
        true
    }
}

/// One player's archived profile, as the comparison's lines read it.
#[derive(Debug)]
pub struct Profile {
    pub uid: i64,
    pub name: String,
    pub lines: Vec<Line>,
    pub scroll: Scroll,
}

/// Two profiles side by side.
#[derive(Debug)]
pub struct Comparison {
    pub lines: Vec<Line>,
    pub scroll: Scroll,
}

pub struct App {
    pub view: View,
    pub overlay: Overlay,
    pub status: Option<Status>,
    quit: bool,

    pub snapshots: Vec<Snapshot>,
    pub picker: usize,
    /// Whether Esc on the players table goes back to the picker rather than leaving.
    from_picker: bool,

    pub snapshot: Option<Snapshot>,
    pub players: Vec<PlayerView>,
    pub request: Request,
    /// What the filter kept, in sort order.
    matched: Vec<u32>,
    /// `matched` less the unstarred when only the shortlist shows: the rows on screen.
    pub rows: Vec<u32>,
    pub selected: usize,
    pub table: Scroll,
    pub starred: HashSet<i64>,
    pub only_starred: bool,
    /// The player `c` marked, waiting for a second.
    pub marked: Option<i64>,

    pub profile: Option<Profile>,
    pub comparison: Option<Comparison>,
}

/// The default sort: a scout reads the strongest players first.
fn default_request() -> Request {
    Request {
        sort: Some(SortKey::CurrentAbility),
        ..Request::default()
    }
}

/// The Ctrl and Alt keys are commands for the terminal or the shell, never for the browser.
fn plain(key: KeyEvent) -> bool {
    !key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

/// Edit one text box with the key; whether its text changed.
pub fn edit(text: &mut String, key: KeyEvent) -> bool {
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char('u') if control => !std::mem::take(text).is_empty(),
        KeyCode::Char('w') if control => {
            let kept = text.trim_end().rfind(' ').map_or(0, |at| at + 1);
            let changed = kept < text.len();
            text.truncate(kept);
            changed
        }
        KeyCode::Char(character) if plain(key) => {
            text.push(character);
            true
        }
        KeyCode::Backspace => text.pop().is_some(),
        _ => false,
    }
}

impl App {
    /// A browser on a catalog's snapshots, newest first.
    pub fn new(snapshots: Vec<Snapshot>) -> Self {
        Self {
            view: View::Snapshots,
            overlay: Overlay::None,
            status: None,
            quit: false,
            snapshots,
            picker: 0,
            from_picker: false,
            snapshot: None,
            players: Vec::new(),
            request: default_request(),
            matched: Vec::new(),
            rows: Vec::new(),
            selected: 0,
            table: Scroll::default(),
            starred: HashSet::new(),
            only_starred: false,
            marked: None,
            profile: None,
            comparison: None,
        }
    }

    pub fn quitting(&self) -> bool {
        self.quit
    }

    /// Show a snapshot's players, every one of them until the first filter. A new snapshot
    /// forgets the filters, marks and screens of the last; the picker and its cursor stay.
    pub fn open(&mut self, snapshot: Snapshot, players: Vec<PlayerView>, starred: HashSet<i64>) {
        let (from_picker, picker) = (self.from_picker, self.picker);
        *self = Self::new(std::mem::take(&mut self.snapshots));
        self.from_picker = from_picker;
        self.picker = picker;
        self.view = View::Players;
        self.snapshot = Some(snapshot);
        self.starred = starred;
        self.matched = (0..players.len() as u32).collect();
        self.players = players;
        self.resort();
    }

    pub fn inform(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            error: false,
        });
    }

    pub fn fail(&mut self, text: impl Into<String>) {
        self.status = Some(Status {
            text: text.into(),
            error: true,
        });
    }

    pub fn selected_uid(&self) -> Option<i64> {
        let index = *self.rows.get(self.selected)?;
        Some(self.players[index as usize].row.uid)
    }

    /// The uid a command acts on: the profile's player, else the one under the cursor.
    fn target(&self) -> Option<i64> {
        match self.view {
            View::Profile => self.profile.as_ref().map(|profile| profile.uid),
            View::Players => self.selected_uid(),
            _ => None,
        }
    }

    fn name_of(&self, uid: i64) -> String {
        self.players
            .iter()
            .find(|view| view.row.uid == uid)
            .map_or_else(|| uid.to_string(), |view| view.row.name.clone())
    }

    // ---- what the event loop reports back -------------------------------------------------

    /// The filter's answer: the kept indices, already sorted. The cursor stays on its player
    /// when the player is still shown.
    pub fn set_matched(&mut self, matched: Vec<u32>) {
        self.matched = matched;
        self.rebuild_rows();
    }

    pub fn set_starred(&mut self, starred: HashSet<i64>) {
        self.starred = starred;
        self.rebuild_rows();
    }

    pub fn show_profile(&mut self, uid: i64, name: String, lines: Vec<Line>) {
        self.profile = Some(Profile {
            uid,
            name,
            lines,
            scroll: Scroll::default(),
        });
        self.view = View::Profile;
    }

    pub fn show_comparison(&mut self, lines: Vec<Line>) {
        self.comparison = Some(Comparison {
            lines,
            scroll: Scroll::default(),
        });
        self.marked = None;
        self.view = View::Compare;
    }

    fn rebuild_rows(&mut self) {
        let current = self.selected_uid();
        self.rows = if self.only_starred {
            self.matched
                .iter()
                .copied()
                .filter(|&index| self.starred.contains(&self.players[index as usize].row.uid))
                .collect()
        } else {
            self.matched.clone()
        };
        self.selected = current
            .and_then(|uid| {
                self.rows
                    .iter()
                    .position(|&index| self.players[index as usize].row.uid == uid)
            })
            .unwrap_or(0)
            .min(self.rows.len().saturating_sub(1));
    }

    fn resort(&mut self) {
        if let Some(key) = self.request.sort {
            sort(&mut self.matched, &self.players, key, self.request.reverse);
        }
        self.rebuild_rows();
    }

    // ---- keys -----------------------------------------------------------------------------

    /// Apply one key. Releases and repeats of a key the terminal reports twice are ignored.
    pub fn key(&mut self, key: KeyEvent) -> Option<Effect> {
        if key.kind != KeyEventKind::Press {
            return None;
        }
        // Raw mode turns Ctrl-C into a key, so leaving by it has to be handled here.
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return None;
        }
        self.status = None;
        match std::mem::replace(&mut self.overlay, Overlay::None) {
            Overlay::Help => None,
            Overlay::Search { before } => self.search_key(key, before),
            Overlay::Form(form) => self.form_key(key, form),
            Overlay::None => match self.view {
                View::Snapshots => self.picker_key(key),
                View::Players => self.players_key(key),
                View::Profile => self.profile_key(key),
                View::Compare => self.compare_key(key),
            },
        }
    }

    fn picker_key(&mut self, key: KeyEvent) -> Option<Effect> {
        if !plain(key) {
            return None;
        }
        let last = self.snapshots.len().saturating_sub(1);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.picker = self.picker.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.picker = (self.picker + 1).min(last),
            KeyCode::Home | KeyCode::Char('g') => self.picker = 0,
            KeyCode::End | KeyCode::Char('G') => self.picker = last,
            KeyCode::PageUp => self.picker = self.picker.saturating_sub(10),
            KeyCode::PageDown => self.picker = (self.picker + 10).min(last),
            KeyCode::Enter => {
                let id = self.snapshots.get(self.picker)?.id;
                self.from_picker = true;
                return Some(Effect::OpenSnapshot(id));
            }
            KeyCode::Char('?') => self.overlay = Overlay::Help,
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            _ => {}
        }
        None
    }

    fn move_to(&mut self, selected: usize) {
        self.selected = selected.min(self.rows.len().saturating_sub(1));
    }

    fn move_by(&mut self, delta: isize) {
        self.move_to(self.selected.saturating_add_signed(delta));
    }

    /// The cursor keys the table and the search box share; whether the key was one.
    fn cursor_key(&mut self, code: KeyCode) -> bool {
        let page = self.table.page() as isize;
        match code {
            KeyCode::Up => self.move_by(-1),
            KeyCode::Down => self.move_by(1),
            KeyCode::PageUp => self.move_by(-page),
            KeyCode::PageDown => self.move_by(page),
            KeyCode::Home => self.move_to(0),
            KeyCode::End => self.move_to(usize::MAX),
            _ => return false,
        }
        true
    }

    fn players_key(&mut self, key: KeyEvent) -> Option<Effect> {
        if !plain(key) {
            return None;
        }
        if self.cursor_key(key.code) {
            return None;
        }
        match key.code {
            KeyCode::Char('k') => self.move_by(-1),
            KeyCode::Char('j') => self.move_by(1),
            KeyCode::Char('g') => self.move_to(0),
            KeyCode::Char('G') => self.move_to(usize::MAX),
            KeyCode::Char('/') => {
                self.overlay = Overlay::Search {
                    before: self.request.name.clone(),
                };
            }
            KeyCode::Char('f') => self.overlay = Overlay::Form(self.form()),
            KeyCode::Char('s') => {
                let next = self.request.sort.map_or(SortKey::ALL[0], SortKey::next);
                self.request.sort = Some(next);
                self.resort();
                self.inform(format!("sorted by {}", next.label()));
            }
            KeyCode::Char('r') => {
                self.request.reverse = !self.request.reverse;
                self.resort();
            }
            KeyCode::Char('S') => {
                self.only_starred = !self.only_starred;
                self.rebuild_rows();
            }
            KeyCode::Char('x') => return self.clear_filters(),
            KeyCode::Char('c') => return self.mark(),
            KeyCode::Char('*') => return self.selected_uid().map(Effect::ToggleStar),
            KeyCode::Enter => return self.selected_uid().map(Effect::Profile),
            KeyCode::Char('?') => self.overlay = Overlay::Help,
            KeyCode::Char('q') | KeyCode::Esc => {
                if self.from_picker {
                    self.view = View::Snapshots;
                } else {
                    self.quit = true;
                }
            }
            _ => {}
        }
        None
    }

    /// `c`: the first press marks, a second on another player compares, a second on the same
    /// player takes the mark back.
    fn mark(&mut self) -> Option<Effect> {
        let uid = self.target()?;
        match self.marked {
            Some(first) if first == uid => {
                self.marked = None;
                self.inform("mark removed");
                None
            }
            Some(first) => Some(Effect::Compare(first, uid)),
            None => {
                self.marked = Some(uid);
                self.inform(format!(
                    "marked {}: press c on another player to compare",
                    self.name_of(uid)
                ));
                None
            }
        }
    }

    fn clear_filters(&mut self) -> Option<Effect> {
        let cleared = Request {
            sort: self.request.sort,
            reverse: self.request.reverse,
            ..Request::default()
        };
        if cleared == self.request {
            return None;
        }
        self.request = cleared;
        Some(Effect::Refilter)
    }

    fn search_key(&mut self, key: KeyEvent, before: String) -> Option<Effect> {
        match key.code {
            KeyCode::Enter => return None,
            KeyCode::Esc => {
                let changed = self.request.name != before;
                self.request.name = before;
                return changed.then_some(Effect::Refilter);
            }
            _ => {}
        }
        self.overlay = Overlay::Search { before };
        if plain(key) && self.cursor_key(key.code) {
            return None;
        }
        edit(&mut self.request.name, key).then_some(Effect::Refilter)
    }

    /// A form holding the request's bounds as they stand.
    fn form(&self) -> Form {
        let mut request = self.request.clone();
        Form {
            values: form_fields(&mut request)
                .into_iter()
                .map(|field| field.clone())
                .collect(),
            focus: 0,
            error: None,
        }
    }

    fn form_key(&mut self, key: KeyEvent, mut form: Form) -> Option<Effect> {
        let last = form.values.len() - 1;
        match key.code {
            KeyCode::Esc => return None,
            KeyCode::Enter => {
                let mut candidate = self.request.clone();
                for (field, value) in form_fields(&mut candidate).into_iter().zip(&form.values) {
                    *field = value.clone();
                }
                return match candidate.filter() {
                    Ok(_) => {
                        let changed = candidate != self.request;
                        self.request = candidate;
                        changed.then_some(Effect::Refilter)
                    }
                    Err(wrong) => {
                        form.error = Some(wrong);
                        self.overlay = Overlay::Form(form);
                        None
                    }
                };
            }
            KeyCode::Tab | KeyCode::Down => form.focus = (form.focus + 1).min(last),
            KeyCode::BackTab | KeyCode::Up => form.focus = form.focus.saturating_sub(1),
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                form.values.iter_mut().for_each(String::clear);
            }
            _ => {
                if edit(&mut form.values[form.focus], key) {
                    form.error = None;
                }
            }
        }
        self.overlay = Overlay::Form(form);
        None
    }

    fn profile_key(&mut self, key: KeyEvent) -> Option<Effect> {
        if !plain(key) {
            return None;
        }
        if let Some(profile) = &self.profile
            && profile.scroll.key(key.code)
        {
            return None;
        }
        match key.code {
            KeyCode::Char('*') => return self.target().map(Effect::ToggleStar),
            KeyCode::Char('c') => return self.mark(),
            KeyCode::Char('?') => self.overlay = Overlay::Help,
            KeyCode::Char('q') | KeyCode::Esc | KeyCode::Backspace => self.view = View::Players,
            _ => {}
        }
        None
    }

    fn compare_key(&mut self, key: KeyEvent) -> Option<Effect> {
        if !plain(key) {
            return None;
        }
        if let Some(comparison) = &self.comparison
            && comparison.scroll.key(key.code)
        {
            return None;
        }
        match key.code {
            KeyCode::Char('?') => self.overlay = Overlay::Help,
            KeyCode::Char('q') | KeyCode::Esc | KeyCode::Backspace => self.view = View::Players,
            _ => {}
        }
        None
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use fm_store::PlayerRow;

    pub fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    pub fn ch(character: char) -> KeyEvent {
        // A terminal reports a capital with Shift held.
        let modifiers = if character.is_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        KeyEvent::new(KeyCode::Char(character), modifiers)
    }

    pub fn ctrl(character: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL)
    }

    pub fn snapshot(id: i64) -> Snapshot {
        Snapshot {
            id,
            source: format!("/saves/career-{id}.fm"),
            save_name: format!("Career {id}"),
            game: "FM27".into(),
            build: "27.0".into(),
            game_date: Some("2026-08-01".into()),
            size_bytes: 400_000_000,
            imported_at: "2026-12-01 10:00".into(),
        }
    }

    pub fn row(uid: i64, name: &str, club: &str, ability: i64) -> PlayerRow {
        PlayerRow {
            uid,
            unique_id: None,
            name: name.into(),
            club_uid: Some(1),
            club: Some(club.into()),
            club_gender: Some(0),
            nation_id: None,
            age: Some(20 + uid),
            current_ability: ability,
            potential_ability: Some(ability + 10),
            wage: Some(uid * 10_000),
            contract_end: Some("2030-06-30".into()),
            transfer_value: Some(uid * 1_000_000),
            positions: vec!["DC".into()],
            position_ratings: vec![("DC".into(), 20)],
        }
    }

    /// Four players, uid 1 to 4, whose abilities are 100, 130, 120 and 110.
    pub fn players() -> Vec<PlayerView> {
        [
            row(1, "Ana Alves", "Benfica", 100),
            row(2, "Bruno Brito", "Porto", 130),
            row(3, "Carla Costa", "Benfica", 120),
            row(4, "Duarte Dias", "Sporting", 110),
        ]
        .into_iter()
        .map(PlayerView::new)
        .collect()
    }

    /// A browser on snapshot 7 with the four players, sorted by ability: 2, 3, 4, 1.
    pub fn browser() -> App {
        let mut app = App::new(vec![snapshot(7)]);
        app.open(snapshot(7), players(), HashSet::new());
        app
    }

    pub fn uids(app: &App) -> Vec<i64> {
        app.rows
            .iter()
            .map(|&index| app.players[index as usize].row.uid)
            .collect()
    }

    #[test]
    fn a_new_browser_lists_every_player_strongest_first() {
        let app = browser();
        assert_eq!(app.view, View::Players);
        assert_eq!(uids(&app), vec![2, 3, 4, 1]);
        assert_eq!(app.selected_uid(), Some(2));
    }

    #[test]
    fn the_cursor_moves_and_stops_at_both_ends() {
        let mut app = browser();
        app.key(ch('j'));
        app.key(press(KeyCode::Down));
        assert_eq!(app.selected, 2);
        app.key(press(KeyCode::End));
        assert_eq!(app.selected, 3);
        app.key(press(KeyCode::Down));
        assert_eq!(app.selected, 3);
        app.key(press(KeyCode::Home));
        app.key(ch('k'));
        assert_eq!(app.selected, 0);
        app.key(ch('G'));
        assert_eq!(app.selected, 3);
        app.key(ch('g'));
        app.table.fit(4, 3);
        app.key(press(KeyCode::PageDown));
        assert_eq!(app.selected, 2);
        app.key(press(KeyCode::PageDown));
        assert_eq!(app.selected, 3, "a page never goes past the last row");
    }

    #[test]
    fn s_cycles_the_sort_and_r_reverses_it_without_asking_the_catalog() {
        let mut app = browser();
        assert_eq!(app.key(ch('s')), None);
        assert_eq!(app.request.sort, Some(SortKey::PotentialAbility));
        assert_eq!(uids(&app), vec![2, 3, 4, 1]);
        app.key(ch('s'));
        assert_eq!(app.request.sort, Some(SortKey::Value));
        assert_eq!(uids(&app), vec![4, 3, 2, 1]);
        app.key(ch('r'));
        assert_eq!(uids(&app), vec![1, 2, 3, 4]);
        for _ in 0..SortKey::ALL.len() {
            app.key(ch('s'));
        }
        assert_eq!(app.request.sort, Some(SortKey::Value));
    }

    #[test]
    fn the_cursor_stays_on_its_player_when_the_sort_changes() {
        let mut app = browser();
        app.key(ch('G'));
        assert_eq!(app.selected_uid(), Some(1));
        app.key(ch('r'));
        assert_eq!(app.selected_uid(), Some(1));
        assert_eq!(app.selected, 0);
    }

    #[test]
    fn a_search_filters_as_it_is_typed_and_esc_puts_the_old_text_back() {
        let mut app = browser();
        app.key(ch('/'));
        assert!(matches!(app.overlay, Overlay::Search { .. }));
        assert_eq!(app.key(ch('c')), Some(Effect::Refilter));
        assert_eq!(app.key(ch('a')), Some(Effect::Refilter));
        assert_eq!(app.request.name, "ca");
        assert_eq!(app.key(press(KeyCode::Backspace)), Some(Effect::Refilter));
        assert_eq!(app.request.name, "c");
        assert_eq!(app.key(press(KeyCode::Esc)), Some(Effect::Refilter));
        assert_eq!(app.request.name, "");
        assert_eq!(app.overlay, Overlay::None);

        app.key(ch('/'));
        app.key(ch('b'));
        assert_eq!(app.key(press(KeyCode::Enter)), None);
        assert_eq!(app.request.name, "b");
        assert_eq!(app.overlay, Overlay::None);
        app.key(ch('/'));
        app.key(ch('x'));
        app.key(press(KeyCode::Esc));
        assert_eq!(app.request.name, "b", "Esc restores what Enter had kept");
    }

    #[test]
    fn typing_in_the_search_box_never_runs_a_command() {
        let mut app = browser();
        app.key(ch('/'));
        for character in "qsjk?*Sc/rfx".chars() {
            app.key(ch(character));
        }
        assert_eq!(app.request.name, "qsjk?*Sc/rfx");
        assert!(matches!(app.overlay, Overlay::Search { .. }));
        assert!(!app.quitting());
        assert!(!app.only_starred && app.marked.is_none());
        assert_eq!(app.request.sort, Some(SortKey::CurrentAbility));
        assert!(!app.request.reverse);
    }

    #[test]
    fn the_cursor_keys_still_move_while_searching() {
        let mut app = browser();
        app.key(ch('/'));
        app.key(press(KeyCode::Down));
        assert_eq!(app.selected, 1);
        assert!(matches!(app.overlay, Overlay::Search { .. }));
        app.key(ctrl('u'));
        assert_eq!(app.request.name, "");
    }

    #[test]
    fn the_filter_form_applies_bounds_together_and_refuses_bad_ones() {
        let mut app = browser();
        app.key(ch('f'));
        for character in "Ben".chars() {
            app.key(ch(character));
        }
        app.key(press(KeyCode::Tab));
        app.key(press(KeyCode::Tab));
        app.key(ch('1'));
        app.key(ch('1'));
        app.key(ch('5'));
        assert_eq!(app.key(press(KeyCode::Enter)), Some(Effect::Refilter));
        assert_eq!(app.request.club, "Ben");
        assert_eq!(app.request.min_ca, "115");
        assert_eq!(app.overlay, Overlay::None);
        assert!(app.request.filter().is_ok());

        app.key(ch('f'));
        match &app.overlay {
            Overlay::Form(form) => assert_eq!(form.values[0], "Ben"),
            other => panic!("expected the form, got {other:?}"),
        }
        app.key(press(KeyCode::Tab));
        app.key(press(KeyCode::Tab));
        app.key(press(KeyCode::Tab));
        app.key(ch('9'));
        assert_eq!(app.key(press(KeyCode::Enter)), None);
        match &app.overlay {
            Overlay::Form(form) => assert!(form.error.is_some()),
            other => panic!("a refused form stays open, got {other:?}"),
        }
        assert_eq!(app.request.min_ca, "115", "a refused form changes nothing");
        assert_eq!(app.key(press(KeyCode::Esc)), None);
        assert_eq!(app.overlay, Overlay::None);
    }

    #[test]
    fn typing_in_the_form_never_runs_a_command() {
        let mut app = browser();
        app.key(ch('f'));
        for character in "qsjk?*Sc/rx".chars() {
            app.key(ch(character));
        }
        match &app.overlay {
            Overlay::Form(form) => assert_eq!(form.values[0], "qsjk?*Sc/rx"),
            other => panic!("expected the form, got {other:?}"),
        }
        assert!(!app.quitting() && !app.only_starred && app.marked.is_none());
    }

    #[test]
    fn x_clears_the_filters_but_keeps_the_sort() {
        let mut app = browser();
        assert_eq!(app.key(ch('x')), None, "nothing to clear");
        app.request.club = "Ben".into();
        app.key(ch('r'));
        assert_eq!(app.key(ch('x')), Some(Effect::Refilter));
        assert_eq!(app.request.club, "");
        assert!(app.request.reverse);
        assert_eq!(app.request.sort, Some(SortKey::CurrentAbility));
    }

    #[test]
    fn a_refilter_keeps_the_cursor_on_its_player_or_falls_back_to_the_first_row() {
        let mut app = browser();
        app.key(ch('j'));
        assert_eq!(app.selected_uid(), Some(3));
        app.set_matched(vec![0, 2]);
        assert_eq!(uids(&app), vec![1, 3]);
        assert_eq!(app.selected_uid(), Some(3));
        app.set_matched(vec![3]);
        assert_eq!(app.selected_uid(), Some(4));
        app.set_matched(vec![]);
        assert_eq!(app.selected_uid(), None);
        assert_eq!(app.key(press(KeyCode::Enter)), None);
    }

    #[test]
    fn a_star_asks_for_the_toggle_and_the_shortlist_filter_follows_the_stars() {
        let mut app = browser();
        assert_eq!(app.key(ch('*')), Some(Effect::ToggleStar(2)));
        app.set_starred(HashSet::from([3, 1]));
        app.key(ch('S'));
        assert!(app.only_starred);
        assert_eq!(uids(&app), vec![3, 1]);
        assert_eq!(app.selected_uid(), Some(3));
        app.set_starred(HashSet::from([1]));
        assert_eq!(uids(&app), vec![1]);
        app.key(ch('S'));
        assert_eq!(uids(&app), vec![2, 3, 4, 1]);
    }

    #[test]
    fn c_marks_a_player_and_a_second_asks_for_the_comparison() {
        let mut app = browser();
        assert_eq!(app.key(ch('c')), None);
        assert_eq!(app.marked, Some(2));
        assert!(app.status.as_ref().unwrap().text.contains("Bruno Brito"));
        // The same player again takes the mark back.
        app.key(ch('c'));
        assert_eq!(app.marked, None);
        app.key(ch('c'));
        app.key(ch('j'));
        assert_eq!(app.key(ch('c')), Some(Effect::Compare(2, 3)));
        app.show_comparison(Vec::new());
        assert_eq!(app.view, View::Compare);
        assert_eq!(app.marked, None);
        app.key(press(KeyCode::Esc));
        assert_eq!(app.view, View::Players);
    }

    #[test]
    fn enter_opens_a_profile_whose_keys_star_and_mark_its_player() {
        let mut app = browser();
        app.key(ch('j'));
        assert_eq!(app.key(press(KeyCode::Enter)), Some(Effect::Profile(3)));
        app.show_profile(3, "Carla Costa".into(), Vec::new());
        assert_eq!(app.view, View::Profile);
        assert_eq!(app.key(ch('*')), Some(Effect::ToggleStar(3)));
        app.key(ch('c'));
        assert_eq!(app.marked, Some(3));
        app.key(press(KeyCode::Esc));
        assert_eq!(app.view, View::Players);
        assert_eq!(app.selected_uid(), Some(3));
    }

    #[test]
    fn scrolling_stops_at_the_ends_the_last_frame_measured() {
        let mut app = browser();
        app.show_profile(2, "Bruno".into(), Vec::new());
        let scroll = |app: &App| app.profile.as_ref().unwrap().scroll.offset();
        app.profile.as_ref().unwrap().scroll.fit(30, 10);
        app.key(ch('j'));
        assert_eq!(scroll(&app), 1);
        app.key(press(KeyCode::PageDown));
        assert_eq!(scroll(&app), 10);
        app.key(press(KeyCode::End));
        assert_eq!(scroll(&app), 20);
        app.key(press(KeyCode::Down));
        assert_eq!(scroll(&app), 20);
        app.key(press(KeyCode::Home));
        app.key(ch('k'));
        assert_eq!(scroll(&app), 0);
    }

    #[test]
    fn help_takes_one_key_to_close_and_ctrl_c_always_leaves() {
        let mut app = browser();
        app.key(ch('?'));
        assert_eq!(app.overlay, Overlay::Help);
        app.key(ch('q'));
        assert_eq!(app.overlay, Overlay::None);
        assert!(!app.quitting());
        app.key(ch('f'));
        app.key(ctrl('c'));
        assert!(app.quitting());
    }

    #[test]
    fn a_key_release_is_not_a_key() {
        let mut app = browser();
        let mut release = ch('q');
        release.kind = KeyEventKind::Release;
        app.key(release);
        assert!(!app.quitting());
    }

    #[test]
    fn q_leaves_a_browser_opened_on_a_snapshot_and_goes_back_to_the_picker_otherwise() {
        let mut app = browser();
        app.key(ch('q'));
        assert!(app.quitting());

        let mut app = App::new(vec![snapshot(9), snapshot(7)]);
        assert_eq!(app.view, View::Snapshots);
        app.key(ch('j'));
        assert_eq!(
            app.key(press(KeyCode::Enter)),
            Some(Effect::OpenSnapshot(7))
        );
        app.open(snapshot(7), players(), HashSet::new());
        assert_eq!(app.view, View::Players);
        assert_eq!(
            app.snapshots.len(),
            2,
            "the picker survives a snapshot opening"
        );
        app.key(press(KeyCode::Esc));
        assert_eq!(app.view, View::Snapshots);
        assert!(!app.quitting());
        assert_eq!(app.picker, 1, "the picker keeps its cursor");
        app.key(ch('q'));
        assert!(app.quitting());
    }

    #[test]
    fn opening_another_snapshot_forgets_the_last_ones_filters_and_marks() {
        let mut app = App::new(vec![snapshot(9), snapshot(7)]);
        app.key(press(KeyCode::Enter));
        app.open(snapshot(9), players(), HashSet::new());
        app.request.club = "Ben".into();
        app.marked = Some(1);
        app.key(ch('q'));
        app.key(press(KeyCode::Enter));
        app.open(snapshot(9), players(), HashSet::from([2]));
        assert_eq!(app.request.club, "");
        assert_eq!(app.marked, None);
        assert!(app.starred.contains(&2));
    }

    #[test]
    fn the_picker_stays_inside_its_list() {
        let mut app = App::new(vec![snapshot(9), snapshot(7)]);
        app.key(press(KeyCode::Up));
        assert_eq!(app.picker, 0);
        app.key(press(KeyCode::End));
        app.key(press(KeyCode::Down));
        assert_eq!(app.picker, 1);
        assert_eq!(
            app.key(press(KeyCode::Enter)),
            Some(Effect::OpenSnapshot(7))
        );
    }
}
