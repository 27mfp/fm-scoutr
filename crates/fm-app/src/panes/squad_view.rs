//! The Squad tab: the club the save's human manager runs, its players, and one player's whole
//! profile.
//!
//! Two reads answer it, both straight from the save file. `managed-clubs` names the club (one
//! row), and `players::read_club` writes the rows of that club and nobody else's — the decode is
//! what the players table pays either way, and writing 107 lines instead of 77,205 is the part
//! that is worth filtering.
//!
//! Everything here is the list's shape and the profile's text; the reading and the drawing live
//! in the window. The club field holds every team a club runs, youth and loans included, which
//! is why each row carries its team slot: the senior team is one, and a reader can see at a
//! glance which rows are not it.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::panes::Sort;

/// The column that holds the team slot, and the one that holds the transfer value.
pub const TEAM: usize = 6;
pub const VALUE: usize = 5;

/// The list's headers, in the order [`SquadRow::cells`] fills them.
pub const HEADERS: &[&str] = &["Name", "Age", "Position", "CA", "PA", "Value", "Team"];

/// How many rows the pane keeps of a club that somehow holds more.
pub const CAP: usize = 200;

/// What the pane says when the save names no club to show.
pub const NO_CLUB: &str = "This save does not name the club its human manager runs, so there is no squad to show. \
     The managed-clubs table in the Tables tab is where that row would be.";

/// One player as the list shows him, with the row he came from kept for his profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadRow {
    pub uid: u64,
    pub name: String,
    /// One value per [`HEADERS`] entry, empty where the save holds nothing.
    pub cells: Vec<String>,
    /// The row's JSON, exactly as the reader wrote it.
    pub json: String,
}

/// The club the manager runs, from the one `managed-clubs` row.
pub fn club(row: &str) -> Option<(u32, String)> {
    let value: Value = serde_json::from_str(row).ok()?;
    let club_uid = value.get("club_uid")?.as_u64()?;
    let name = value.get("club_name")?.as_str().unwrap_or("").to_owned();
    Some((club_uid as u32, name))
}

/// The club's players as list rows, senior team first and then by name inside each team.
///
/// A row that does not parse is dropped from the list — it could not be named, and a line of
/// raw JSON among players reads as a bug — while the profile pane says so for a row it is asked
/// about directly, which cannot happen if the row never reached the list.
pub fn rows(json_rows: &[String]) -> Vec<SquadRow> {
    let mut rows: Vec<SquadRow> = json_rows
        .iter()
        .filter_map(|json| {
            let value: Value = serde_json::from_str(json).ok()?;
            let object = value.as_object()?;
            let uid = object.get("uid")?.as_u64()?;
            let name = object
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("unnamed (uid {uid})"));
            let cells = vec![
                name.clone(),
                number(object, &["age"]).unwrap_or_default(),
                position(object),
                number(object, &["ability", "current"]).unwrap_or_default(),
                potential(object),
                value_of(object),
                number(object, &["team_slot"]).unwrap_or_default(),
            ];
            Some(SquadRow {
                uid,
                name,
                cells,
                json: json.clone(),
            })
        })
        .collect();
    // The senior team's slot is 0, so it reads first; inside a team, by name. The slot is a
    // number, so it is compared as one — as text, "10" would sort before "2".
    let slot = |row: &SquadRow| {
        row.cells
            .get(6)
            .and_then(|cell| cell.parse::<u32>().ok())
            .unwrap_or(u32::MAX)
    };
    rows.sort_by(|left, right| {
        (slot(left), left.name.to_lowercase()).cmp(&(slot(right), right.name.to_lowercase()))
    });
    rows
}

/// A number at a path, as a cell: `None` when the field is absent or null, which is different
/// from a zero the save actually holds.
fn number(object: &Map<String, Value>, path: &[&str]) -> Option<String> {
    let mut value = object.get(path[0])?;
    for step in &path[1..] {
        value = value.get(step)?;
    }
    value.as_u64().map(|number| number.to_string())
}

/// The first natural position, which is what a squad list shows; a player with none shows `-`.
fn position(object: &Map<String, Value>) -> String {
    object
        .get("natural_positions")
        .and_then(Value::as_array)
        .and_then(|positions| positions.first())
        .and_then(Value::as_str)
        .unwrap_or("-")
        .to_owned()
}

/// Potential is a number or, where the save keeps a range code, not a number at all.
fn potential(object: &Map<String, Value>) -> String {
    match number(object, &["ability", "potential"]) {
        Some(potential) => potential,
        None => String::from("-"),
    }
}

/// A transfer value the save puts no number on is not worth zero: it is not for sale, and the
/// window says so rather than printing a zero a reader would believe.
fn value_of(object: &Map<String, Value>) -> String {
    match object.get("transfer_value") {
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Null) | None => String::from("not for sale"),
        Some(_) => String::from("?"),
    }
}

/// The pane's state across renders: which save it holds, what it read, and which player is open.
///
/// Kept beside the list because a reader flips between tabs: coming back to the Squad tab shows
/// the squad it read rather than reading the save again, and only a different save resets it.
#[derive(Default)]
pub struct SquadView {
    save: Option<PathBuf>,
    reading: bool,
    club: Option<String>,
    rows: Vec<SquadRow>,
    summary: String,
    error: Option<String>,
    profile: Option<usize>,
    /// The order a header click put the list in. Reset when switching to a different save or club.
    sort: Sort,
    /// The list's scroll position, so opening a player does not scroll the list away.
    pub list_scroll: gpui::ScrollHandle,
    /// A club picked from the Clubs tab, for the save it was picked in; `None` is the club the
    /// save's human manager runs.
    chosen: Option<Chosen>,
}

/// A club the reader asked to see the squad of, rather than the manager's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub save: PathBuf,
    pub club_uid: u32,
    pub name: String,
}

/// A team slot as the list writes it: the senior team by name, any other team by its slot, so
/// a `0` is never read as a count.
pub fn team_label(slot: &str) -> String {
    match slot.parse::<u32>() {
        Ok(0) => String::from("First team"),
        Ok(slot) => format!("Team slot {slot}"),
        Err(_) => String::from("—"),
    }
}

/// High-level squad summary computed from the decoded `SquadRow` list (no extra I/O).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SquadOverview {
    pub total: usize,
    pub first_team: usize,
    pub youth_and_reserves: usize,
    pub avg_age: Option<f32>,
    pub avg_ca: Option<f32>,
    pub avg_pa: Option<f32>,
    pub gk: usize,
    pub def: usize,
    pub mid: usize,
    pub fwd: usize,
    pub expiring_soon: usize,
    pub loaned_in: usize,
    pub suspended: usize,
    pub unknown_position: usize,
}

/// Summarize the first team when present, otherwise all loaded players. Missing values
/// stay absent; the player reader does not expose injuries or players loaned out elsewhere.
pub fn analyze(rows: &[SquadRow], save_date: Option<&str>) -> SquadOverview {
    use chrono::{Months, NaiveDate};
    let mut out = SquadOverview {
        total: rows.len(),
        ..Default::default()
    };
    let today = save_date.and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let deadline = today.and_then(|d| d.checked_add_months(Months::new(6)));
    let has_first_team = rows.iter().any(first_team);
    let mut ages = Vec::new();
    let mut current = Vec::new();
    let mut potential = Vec::new();
    for row in rows {
        if first_team(row) {
            out.first_team += 1;
        } else {
            out.youth_and_reserves += 1;
        }
        if has_first_team && !first_team(row) {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(&row.json) else {
            continue;
        };
        let pos = value["natural_positions"]
            .as_array()
            .and_then(|p| p.first())
            .and_then(Value::as_str);
        match pos {
            Some("GK") => out.gk += 1,
            Some("SW" | "DL" | "DC" | "DR" | "WBL" | "WBR") => out.def += 1,
            Some("DM" | "ML" | "MC" | "MR" | "AML" | "AMC" | "AMR") => out.mid += 1,
            Some("STC" | "STL" | "STR") => out.fwd += 1,
            _ => out.unknown_position += 1,
        }
        if let Some(n) = value["age"].as_u64() {
            ages.push(n);
        }
        if let Some(n) = value["ability"]["current"].as_u64() {
            current.push(n);
        }
        if let Some(n) = value["ability"]["potential"].as_u64() {
            potential.push(n);
        }
        if value["on_loan"].as_bool() == Some(true) {
            out.loaned_in += 1;
        }
        if value["suspensions"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
        {
            out.suspended += 1;
        }
        if let (Some(today), Some(deadline), Some(end)) =
            (today, deadline, value["contract"]["end"].as_str())
            && let Ok(end) = NaiveDate::parse_from_str(end, "%Y-%m-%d")
            && (today..=deadline).contains(&end)
        {
            out.expiring_soon += 1;
        }
    }
    let average = |values: &[u64]| {
        (!values.is_empty()).then(|| values.iter().sum::<u64>() as f32 / values.len() as f32)
    };
    out.avg_age = average(&ages);
    out.avg_ca = average(&current);
    out.avg_pa = average(&potential);
    out
}

/// The line under the club's name: how many players, of which club, and how long the read took.
/// The club is named; its uid is only the fallback for a club the save leaves unnamed.
pub fn summary(players: usize, club: &str, club_uid: u32, ms: f64) -> String {
    let club = if club.trim().is_empty() {
        format!("club {club_uid}")
    } else {
        club.to_owned()
    };
    let noun = if players == 1 { "player" } else { "players" };
    format!("{players} {noun} of {club}, every team included · read from the save in {ms:.0} ms")
}

/// Who a squad action reaches, beside the list's own count: the scope's players and which
/// scope it is, so `26` next to `105` reads as the first team of a 105-player squad.
pub fn scope_line(first_team_only: bool, players: usize, squad: usize) -> String {
    if first_team_only {
        format!(
            "Applies to {} of the {squad} in the squad",
            players_text(players, true)
        )
    } else {
        format!(
            "Applies to {}, every team included",
            players_text(players, false)
        )
    }
}

/// A player count with the scope it counts: `26 first-team players`, `105 players`.
pub fn players_text(players: usize, first_team_only: bool) -> String {
    match (first_team_only, players) {
        (true, 1) => String::from("1 first-team player"),
        (true, count) => format!("{count} first-team players"),
        (false, 1) => String::from("1 player"),
        (false, count) => format!("all {count} players"),
    }
}

/// Where a running edit stands, as one line: which of the apply's four steps it is on. Before
/// the worker names its first step the edit is only starting.
pub fn phase_line(phase: Option<fm_core::patch::Phase>) -> String {
    use fm_core::patch::Phase;
    let Some(phase) = phase else {
        return String::from("Starting the edit…");
    };
    let step = match phase {
        Phase::ReadingPlayers => 1,
        Phase::Writing => 2,
        Phase::Verifying => 3,
        Phase::ReadingBack => 4,
    };
    format!("Step {step} of 4 · {}…", phase.label())
}

/// Whether a row is in the senior team, which is what "first team only" keeps.
pub fn first_team(row: &SquadRow) -> bool {
    row.cells.get(TEAM).is_some_and(|slot| slot == "0")
}

/// What one cell sorts by: the cell as written, except the placeholders a cell shows for a
/// value the save does not hold, which sort last in either direction like any missing value.
fn sort_key(row: &SquadRow, column: usize) -> Option<String> {
    let cell = row.cells.get(column)?;
    match cell.as_str() {
        "" | "-" | "not for sale" | "?" => None,
        _ => Some(cell.clone()),
    }
}

impl SquadView {
    pub fn new() -> Self {
        Self::default()
    }

    /// True when the pane holds nothing for this save, which is when a read should start.
    pub fn begin(&mut self, save: &Path) -> bool {
        let held = self.save.as_deref() == Some(save);
        if held && (self.reading || self.club.is_some() || self.error.is_some()) {
            return false;
        }
        if !held {
            self.sort = Sort::default();
        }
        self.save = Some(save.to_path_buf());
        self.reading = true;
        self.club = None;
        self.rows.clear();
        self.summary.clear();
        self.error = None;
        self.profile = None;
        true
    }

    pub fn finish(
        &mut self,
        save: &Path,
        club: Option<String>,
        rows: Vec<SquadRow>,
        summary: String,
    ) {
        if self.save.as_deref() != Some(save) {
            return;
        }
        self.reading = false;
        self.error = None;
        self.club = club;
        self.rows = rows;
        self.summary = summary;
        self.profile = None;
    }

    /// Show another club's squad in this save, or the manager's own again with `None`. The pane
    /// forgets what it read, so the next [`SquadView::begin`] reads the chosen club.
    pub fn choose(&mut self, chosen: Option<Chosen>) {
        if self.chosen == chosen {
            return;
        }
        self.chosen = chosen;
        self.save = None;
        self.reading = false;
        self.club = None;
        self.rows.clear();
        self.summary.clear();
        self.error = None;
        self.profile = None;
        self.sort = Sort::default();
    }

    /// The club picked from Clubs for `save`, if one is. A club picked in another save is not
    /// carried over, because a club uid belongs to the save it was read from.
    pub fn chosen_for(&self, save: &Path) -> Option<&Chosen> {
        self.chosen.as_ref().filter(|chosen| chosen.save == save)
    }

    /// The uid of the picked club whatever the save, which is what a read's outcome is checked
    /// against.
    pub fn chosen_uid(&self) -> Option<u32> {
        self.chosen.as_ref().map(|chosen| chosen.club_uid)
    }

    /// Whether an outcome read for `chosen` (a club uid, or the manager's club) is still the one
    /// the pane is waiting for.
    pub fn wants(&self, chosen: Option<u32>) -> bool {
        self.chosen_uid() == chosen
    }

    pub fn failed(&mut self, save: &Path, error: String) {
        if self.save.as_deref() != Some(save) {
            return;
        }
        self.reading = false;
        self.error = Some(error);
    }

    pub fn is_reading(&self) -> bool {
        self.reading
    }

    pub fn club(&self) -> Option<&str> {
        self.club.as_deref()
    }

    pub fn rows(&self) -> &[SquadRow] {
        &self.rows
    }

    pub fn summary(&self) -> &str {
        &self.summary
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The player whose profile is open, or none.
    pub fn opened(&self) -> Option<&SquadRow> {
        self.profile.and_then(|index| self.rows.get(index))
    }

    /// Where the list's order stands, for the header row to write.
    pub fn sort(&self) -> Sort {
        self.sort
    }

    /// Order the list by one column, as a header click asks: ascending, descending, then the
    /// read's own order (senior team first, by name) again.
    pub fn sort_by(&mut self, column: usize) {
        self.sort = self.sort.cycle(column);
    }

    /// The rows' indices in the order the list shows them. Numbers compare as numbers, so an
    /// age of 9 comes before 10 and a value of 900,000 before 12,000,000.
    pub fn order(&self) -> Vec<usize> {
        let indices: Vec<usize> = (0..self.rows.len()).collect();
        let Some(column) = self.sort.column() else {
            return indices;
        };
        let keys: Vec<Option<String>> = self.rows.iter().map(|row| sort_key(row, column)).collect();
        self.sort.order(&indices, &keys)
    }

    /// Open a player by his place in the list, or close the one already open.
    pub fn open(&mut self, index: usize) {
        self.profile = match self.profile {
            Some(open) if open == index => None,
            _ => Some(index),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(uid: u64, name: &str, slot: u64, potential: Value) -> String {
        format!(
            r#"{{"uid":{uid},"name":"{name}","age":22,"team_slot":{slot},
                "natural_positions":["AM (L)","ST (C)"],
                "ability":{{"current":162,"potential":{potential}}},
                "transfer_value":174000000,"contract":{{"wage":367000,"end":"2032-06-30"}}}}"#
        )
    }

    #[test]
    fn overview_uses_senior_players_real_loan_fields_and_exact_six_month_dates() {
        let values = [
            serde_json::json!({"uid":1,"team_slot":0,"age":20,"natural_positions":["DM"],"ability":{"current":100,"potential":150},"on_loan":true,"contract":{"end":"2027-07-15"},"suspensions":[{}]}),
            serde_json::json!({"uid":2,"team_slot":0,"age":30,"natural_positions":["DC"],"ability":{"current":120,"potential":-8},"contract":{"end":"2027-07-16"}}),
            serde_json::json!({"uid":3,"team_slot":1,"age":15,"natural_positions":["GK"],"on_loan":true,"contract":{"end":"2027-03-01"}}),
            serde_json::json!({"uid":4,"team_slot":0,"natural_positions":[],"contract":{"end":"2027-01-14"}}),
        ];
        let rows = rows(&values.map(|v| v.to_string()));
        let summary = analyze(&rows, Some("2027-01-15"));
        assert_eq!(
            (
                summary.total,
                summary.first_team,
                summary.youth_and_reserves
            ),
            (4, 3, 1)
        );
        assert_eq!(
            (
                summary.gk,
                summary.def,
                summary.mid,
                summary.fwd,
                summary.unknown_position
            ),
            (0, 1, 1, 0, 1)
        );
        assert_eq!(
            (summary.avg_age, summary.avg_ca, summary.avg_pa),
            (Some(25.), Some(110.), Some(150.))
        );
        assert_eq!(
            (summary.loaned_in, summary.suspended, summary.expiring_soon),
            (1, 1, 1)
        );
        assert_eq!(analyze(&rows, None).expiring_soon, 0);
        assert_eq!(analyze(&rows, Some("2027-99-99")).expiring_soon, 0);
        let youth = analyze(
            std::slice::from_ref(rows.iter().find(|r| r.uid == 3).unwrap()),
            None,
        );
        assert_eq!(
            (youth.first_team, youth.gk, youth.avg_age),
            (0, 1, Some(15.))
        );
        assert_eq!(analyze(&[], None).avg_ca, None);
    }

    #[test]
    fn a_row_shows_the_numbers_a_squad_list_needs() {
        let rows = rows(&[player(1, "Prestianni", 0, Value::from(180))]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].uid, 1);
        assert_eq!(
            rows[0].cells,
            ["Prestianni", "22", "AM (L)", "162", "180", "174000000", "0"]
        );
    }

    #[test]
    fn a_header_click_sorts_the_squad_by_that_column() {
        let mut view = SquadView::new();
        view.save = Some(PathBuf::from("/saves/a.fm"));
        view.finish(
            Path::new("/saves/a.fm"),
            Some(String::from("SL Benfica")),
            rows(&[
                player(1, "Bruno", 0, Value::from(150)),
                player(2, "Ana", 1, Value::from(9)),
                player(3, "Caio", 0, Value::from(10)),
                String::from(r#"{"uid":4,"name":"Duarte","team_slot":0,"transfer_value":null}"#),
            ]),
            String::new(),
        );
        let names = |view: &SquadView| {
            view.order()
                .into_iter()
                .map(|index| view.rows()[index].name.clone())
                .collect::<Vec<_>>()
        };
        // The read's own order: senior team first, by name.
        assert_eq!(names(&view), ["Bruno", "Caio", "Duarte", "Ana"]);
        // Potential, as numbers: 9 before 10 before 150, and Duarte's dash last.
        view.sort_by(4);
        assert_eq!(names(&view), ["Ana", "Caio", "Bruno", "Duarte"]);
        assert_eq!(view.sort().heading(4, HEADERS[4]), "PA ▲");
        view.sort_by(4);
        assert_eq!(names(&view), ["Bruno", "Caio", "Ana", "Duarte"]);
        view.sort_by(4);
        assert_eq!(names(&view), ["Bruno", "Caio", "Duarte", "Ana"]);
        // A player not for sale has no value to sort by, and comes last both ways.
        view.sort_by(VALUE);
        view.sort_by(VALUE);
        assert_eq!(names(&view).last().map(String::as_str), Some("Duarte"));
    }

    #[test]
    fn the_action_scope_says_which_players_it_counts() {
        assert_eq!(
            scope_line(true, 26, 105),
            "Applies to 26 first-team players of the 105 in the squad"
        );
        assert_eq!(
            scope_line(false, 105, 105),
            "Applies to all 105 players, every team included"
        );
    }

    #[test]
    fn a_team_slot_reads_as_a_team() {
        assert_eq!(team_label("0"), "First team");
        assert_eq!(team_label("2"), "Team slot 2");
        assert_eq!(team_label(""), "—");
    }

    #[test]
    fn a_potential_the_save_keeps_as_a_range_is_not_a_number() {
        let rows = rows(&[player(1, "Youth", 0, Value::Null)]);
        assert_eq!(rows[0].cells[4], "-");
    }

    #[test]
    fn a_player_the_save_puts_no_price_on_is_not_worth_zero() {
        let row = r#"{"uid":2,"name":"Free","transfer_value":null}"#;
        let rows = rows(&[String::from(row)]);
        assert_eq!(rows[0].cells[5], "not for sale");
        // Everything the row does not hold is empty, never a zero.
        assert_eq!(rows[0].cells[1], "");
        assert_eq!(rows[0].cells[2], "-");
    }

    #[test]
    fn the_senior_team_reads_first_and_names_break_ties() {
        let rows = rows(&[
            player(1, "Youth B", 2, Value::from(100)),
            player(2, "Senior", 0, Value::from(100)),
            player(3, "Youth A", 2, Value::from(100)),
        ]);
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            ["Senior", "Youth A", "Youth B"]
        );
    }

    #[test]
    fn a_row_that_is_not_a_player_is_not_a_row() {
        assert!(rows(&[String::from("not json"), String::from(r#"{"no_uid":1}"#)]).is_empty());
        // A player with no name is still a player, and says which one he is.
        let rows = rows(&[String::from(r#"{"uid":9,"team_slot":0}"#)]);
        assert_eq!(rows[0].name, "unnamed (uid 9)");
    }

    #[test]
    fn the_pane_reads_a_save_once_and_comes_back_to_what_it_read() {
        let mut view = SquadView::default();
        let save = Path::new("/saves/one.fm");
        assert!(view.begin(save), "an empty pane starts a read");
        assert!(view.is_reading());
        view.finish(
            save,
            Some(String::from("SL Benfica")),
            rows(&[player(1, "Prestianni", 0, Value::from(180))]),
            String::from("107 players"),
        );
        assert!(!view.begin(save), "a read pane does not read again");
        assert_eq!(view.club(), Some("SL Benfica"));
        assert_eq!(view.rows().len(), 1);

        // A different save is a different squad.
        assert!(view.begin(Path::new("/saves/two.fm")));
        assert_eq!(view.rows().len(), 0);
    }

    #[test]
    fn opening_a_player_opens_that_one_and_clicking_him_again_closes_him() {
        let mut view = SquadView::default();
        let save = Path::new("/saves/one.fm");
        view.begin(save);
        view.finish(
            save,
            Some(String::from("SL Benfica")),
            rows(&[
                player(1, "A", 0, Value::from(1)),
                player(2, "B", 0, Value::from(2)),
            ]),
            String::new(),
        );
        assert!(view.opened().is_none());
        view.open(1);
        assert_eq!(view.opened().map(|row| row.name.as_str()), Some("B"));
        view.open(1);
        assert!(view.opened().is_none());
    }

    #[test]
    fn an_outcome_for_a_save_the_pane_has_left_is_dropped() {
        let mut view = SquadView::default();
        view.begin(Path::new("/saves/one.fm"));
        view.finish(
            Path::new("/saves/two.fm"),
            Some(String::from("Wrong")),
            rows(&[player(1, "A", 0, Value::from(1))]),
            String::new(),
        );
        assert!(
            view.is_reading(),
            "another save's read must not settle this one"
        );
        assert_eq!(view.rows().len(), 0);
    }

    #[test]
    fn the_club_row_names_the_club_the_manager_runs() {
        let row = r#"{"club_uid":1487,"club_name":"SL Benfica","manager_staff_uid":99}"#;
        assert_eq!(club(row), Some((1487, String::from("SL Benfica"))));
        assert_eq!(club("{}"), None);
    }

    #[test]
    fn a_running_edit_names_its_step() {
        use fm_core::patch::Phase;
        assert_eq!(phase_line(None), "Starting the edit…");
        assert_eq!(
            phase_line(Some(Phase::ReadingPlayers)),
            "Step 1 of 4 · Reading players…"
        );
        assert_eq!(
            phase_line(Some(Phase::ReadingBack)),
            "Step 4 of 4 · Reading the copy back…"
        );
    }

    #[test]
    fn choosing_a_club_rereads_and_its_outcome_is_the_only_one_taken() {
        let save = Path::new("/saves/a.fm");
        let mut pane = SquadView::new();
        assert!(pane.begin(save));
        pane.finish(
            save,
            Some(String::from("Own FC")),
            Vec::new(),
            String::new(),
        );
        assert!(!pane.begin(save), "the manager's squad is held");

        let porto = Chosen {
            save: save.to_path_buf(),
            club_uid: 7,
            name: String::from("FC Porto"),
        };
        pane.choose(Some(porto.clone()));
        assert_eq!(pane.chosen_for(save), Some(&porto));
        assert_eq!(pane.chosen_for(Path::new("/saves/b.fm")), None);
        assert!(pane.wants(Some(7)));
        assert!(!pane.wants(None), "the manager's read is stale now");
        assert!(pane.begin(save), "a chosen club is read");

        pane.choose(None);
        assert!(pane.wants(None));
        assert!(
            pane.begin(save),
            "going back reads the manager's club again"
        );
    }

    #[test]
    fn switching_saves_resets_squad_sort_order() {
        let save_a = Path::new("/saves/a.fm");
        let save_b = Path::new("/saves/b.fm");
        let mut view = SquadView::new();
        assert!(view.begin(save_a));
        view.finish(
            save_a,
            Some(String::from("Club A")),
            rows(&[
                player(1, "Bruno", 0, Value::from(150)),
                player(2, "Ana", 0, Value::from(120)),
            ]),
            String::new(),
        );
        view.sort_by(4);
        assert_eq!(view.sort().column(), Some(4));

        assert!(view.begin(save_b));
        assert_eq!(view.sort(), Sort::default());
        view.finish(
            save_b,
            Some(String::from("Club B")),
            rows(&[player(3, "Caio", 0, Value::from(140))]),
            String::new(),
        );
        assert_eq!(view.sort(), Sort::default());
    }
}
