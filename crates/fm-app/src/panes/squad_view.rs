//! The Squad tab: the managed club, its players, overview stats, and open player profile.

use crate::i18n::{self, Language};
use crate::panes::Sort;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const TEAM: usize = 6;
pub const VALUE: usize = 5;
pub const HEADERS: &[&str] = &["Name", "Age", "Position", "CA", "PA", "Value", "Team"];
pub const CAP: usize = 200;
pub const NO_CLUB: &str = "This save does not name the club its human manager runs, so there is no squad to show. \
     The managed-clubs table in the Tables tab is where that row would be.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadRow {
    pub uid: u64,
    pub name: String,
    pub cells: Vec<String>,
    pub json: String,
}
#[derive(Default)]
pub struct SquadView {
    save: Option<PathBuf>,
    reading: bool,
    club: Option<String>,
    rows: Vec<SquadRow>,
    overview: Option<(Option<String>, SquadOverview)>,
    summary: String,
    error: Option<String>,
    profile: Option<usize>,
    sort: Sort,
    pub list_scroll: gpui::ScrollHandle,
    chosen: Option<Chosen>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub save: PathBuf,
    pub club_uid: u32,
    pub name: String,
}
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

pub fn club(row: &str) -> Option<(u32, String)> {
    let v: Value = serde_json::from_str(row).ok()?;
    Some((
        v.get("club_uid")?.as_u64()? as u32,
        v.get("club_name")?.as_str().unwrap_or("").to_owned(),
    ))
}
#[allow(dead_code)]
pub fn team_label(slot: &str) -> String {
    team_label_in(slot, Language::English)
}
pub fn team_label_in(slot: &str, lang: Language) -> String {
    match slot.parse::<u32>() {
        Ok(0) => i18n::tr(lang, "First team").into(),
        Ok(s) => match lang {
            Language::English => format!("Team slot {s}"),
            Language::Portuguese => format!("Equipa {s}"),
        },
        Err(_) => "—".into(),
    }
}
pub fn summary(players: usize, club: &str, club_uid: u32, ms: f64) -> String {
    let c = if club.trim().is_empty() {
        format!("club {club_uid}")
    } else {
        club.into()
    };
    format!(
        "{players} {} of {c}, every team included · read from the save in {ms:.0} ms",
        if players == 1 { "player" } else { "players" }
    )
}
pub fn localize_summary(raw: &str, lang: Language) -> String {
    if lang == Language::English || raw.is_empty() {
        return raw.to_owned();
    }
    let Some((left, ms)) = raw.split_once(", every team included · read from the save in ") else {
        return raw.to_owned();
    };
    if let Some((count, club)) = left.split_once(" players of ") {
        format!(
            "{count} jogadores de {club}, todos os escalões incluídos · lido da gravação em {ms}"
        )
    } else if let Some((count, club)) = left.split_once(" player of ") {
        format!("{count} jogador de {club}, todos os escalões incluídos · lido da gravação em {ms}")
    } else {
        raw.to_owned()
    }
}
#[allow(dead_code)]
pub fn scope_line(first_team_only: bool, players: usize, squad: usize) -> String {
    scope_line_in(first_team_only, players, squad, Language::English)
}
pub fn scope_line_in(
    first_team_only: bool,
    players: usize,
    squad: usize,
    lang: Language,
) -> String {
    let w = players_text_in(players, first_team_only, lang);
    match (lang, first_team_only) {
        (Language::English, true) => format!("Applies to {w} of the {squad} in the squad"),
        (Language::English, false) => format!("Applies to {w}, every team included"),
        (Language::Portuguese, true) => format!("Aplica-se a {w} dos {squad} no plantel"),
        (Language::Portuguese, false) => format!("Aplica-se a {w}, todas as equipas incluídas"),
    }
}
#[allow(dead_code)]
pub fn players_text(players: usize, first_team_only: bool) -> String {
    players_text_in(players, first_team_only, Language::English)
}
pub fn players_text_in(players: usize, first_team_only: bool, lang: Language) -> String {
    match (lang, first_team_only, players) {
        (Language::English, true, 1) => "1 first-team player".into(),
        (Language::English, true, n) => format!("{n} first-team players"),
        (Language::English, false, 1) => "1 player".into(),
        (Language::English, false, n) => format!("all {n} players"),
        (Language::Portuguese, true, 1) => "1 jogador da equipa principal".into(),
        (Language::Portuguese, true, n) => format!("{n} jogadores da equipa principal"),
        (Language::Portuguese, false, 1) => "1 jogador".into(),
        (Language::Portuguese, false, n) => format!("todos os {n} jogadores"),
    }
}
pub fn first_team(row: &SquadRow) -> bool {
    row.cells.get(TEAM).is_some_and(|s| s == "0")
}

pub fn rows(json_rows: &[String]) -> Vec<SquadRow> {
    let mut rows: Vec<SquadRow> = json_rows
        .iter()
        .filter_map(|json| {
            let v: Value = serde_json::from_str(json).ok()?;
            let obj = v.as_object()?;
            let uid = obj.get("uid")?.as_u64()?;
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .map_or_else(|| format!("unnamed (uid {uid})"), str::to_owned);
            let num = |k: &str| {
                obj.get(k)
                    .and_then(Value::as_u64)
                    .map(|n| n.to_string())
                    .unwrap_or_default()
            };
            let ab = |k: &str| v["ability"][k].as_u64().map(|n| n.to_string());
            let pos = v["natural_positions"]
                .as_array()
                .and_then(|p| p.first()?.as_str())
                .unwrap_or("-")
                .to_owned();
            let val = match obj.get("transfer_value") {
                Some(Value::Number(n)) => n.to_string(),
                Some(Value::Null) | None => "not for sale".into(),
                Some(_) => "?".into(),
            };
            let cells = vec![
                name.clone(),
                num("age"),
                pos,
                ab("current").unwrap_or_default(),
                ab("potential").unwrap_or_else(|| "-".into()),
                val,
                num("team_slot"),
            ];
            Some(SquadRow {
                uid,
                name,
                cells,
                json: json.clone(),
            })
        })
        .collect();
    let slot = |r: &SquadRow| {
        r.cells
            .get(6)
            .and_then(|c| c.parse::<u32>().ok())
            .unwrap_or(u32::MAX)
    };
    rows.sort_by(|l, r| (slot(l), l.name.to_lowercase()).cmp(&(slot(r), r.name.to_lowercase())));
    rows
}

pub fn analyze(rows: &[SquadRow], save_date: Option<&str>) -> SquadOverview {
    use chrono::{Months, NaiveDate};
    let mut out = SquadOverview {
        total: rows.len(),
        ..Default::default()
    };
    let today = save_date.and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let deadline = today.and_then(|d| d.checked_add_months(Months::new(6)));
    let has_ft = rows.iter().any(first_team);
    let (mut age, mut ca, mut pa) = ((0u64, 0u64), (0u64, 0u64), (0u64, 0u64));
    let add = |acc: &mut (u64, u64), v: Option<u64>| {
        if let Some(n) = v {
            acc.0 += n;
            acc.1 += 1;
        }
    };
    for row in rows {
        let ft = first_team(row);
        if ft {
            out.first_team += 1;
        } else {
            out.youth_and_reserves += 1;
        }
        if has_ft && !ft {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&row.json) else {
            continue;
        };
        match v["natural_positions"]
            .as_array()
            .and_then(|p| p.first()?.as_str())
        {
            Some("GK") => out.gk += 1,
            Some("SW" | "DL" | "DC" | "DR" | "WBL" | "WBR") => out.def += 1,
            Some("DM" | "ML" | "MC" | "MR" | "AML" | "AMC" | "AMR") => out.mid += 1,
            Some("ST" | "STC" | "STL" | "STR") => out.fwd += 1,
            _ => out.unknown_position += 1,
        }
        add(&mut age, v["age"].as_u64());
        add(&mut ca, v["ability"]["current"].as_u64());
        add(&mut pa, v["ability"]["potential"].as_u64());
        out.loaned_in += usize::from(v["on_loan"].as_bool() == Some(true));
        out.suspended += usize::from(v["suspensions"].as_array().is_some_and(|s| !s.is_empty()));
        if let (Some(t), Some(dl), Some(end)) = (today, deadline, v["contract"]["end"].as_str())
            && NaiveDate::parse_from_str(end, "%Y-%m-%d").is_ok_and(|e| (t..=dl).contains(&e))
        {
            out.expiring_soon += 1;
        }
    }
    let avg = |(s, n): (u64, u64)| (n > 0).then(|| s as f32 / n as f32);
    (out.avg_age, out.avg_ca, out.avg_pa) = (avg(age), avg(ca), avg(pa));
    out
}

pub fn phase_line(phase: Option<fm_core::patch::Phase>) -> String {
    phase_line_in(phase, Language::English)
}
pub fn phase_line_in(phase: Option<fm_core::patch::Phase>, lang: Language) -> String {
    use fm_core::patch::Phase::*;
    let Some(p) = phase else {
        return i18n::tr(lang, "Starting the edit…").into();
    };
    let step = match p {
        ReadingPlayers => 1,
        Writing => 2,
        Verifying => 3,
        ReadingBack => 4,
    };
    match lang {
        Language::English => format!("Step {step} of 4 · {}…", p.label()),
        Language::Portuguese => {
            let lbl = match p {
                ReadingPlayers => "A ler jogadores",
                Writing => "A gravar cópia",
                Verifying => "A verificar",
                ReadingBack => "A reler a cópia",
            };
            format!("Passo {step} de 4 · {lbl}…")
        }
    }
}

impl SquadView {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn chosen_for(&self, save: &Path) -> Option<&Chosen> {
        self.chosen.as_ref().filter(|c| c.save == save)
    }
    pub fn chosen_uid(&self) -> Option<u32> {
        self.chosen.as_ref().map(|c| c.club_uid)
    }
    pub fn wants(&self, chosen: Option<u32>) -> bool {
        self.chosen_uid() == chosen
    }
    pub fn failed(&mut self, save: &Path, error: String) {
        if self.save.as_deref() == Some(save) {
            (self.reading, self.error) = (false, Some(error));
        }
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
    pub fn overview(&mut self, save_date: Option<&str>) -> &SquadOverview {
        if self
            .overview
            .as_ref()
            .is_none_or(|(date, _)| date.as_deref() != save_date)
        {
            self.overview = Some((save_date.map(str::to_owned), analyze(&self.rows, save_date)));
        }
        &self.overview.as_ref().unwrap().1
    }
    pub fn summary(&self) -> &str {
        &self.summary
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn opened(&self) -> Option<&SquadRow> {
        self.profile.and_then(|i| self.rows.get(i))
    }
    pub fn sort(&self) -> Sort {
        self.sort
    }
    pub fn sort_by(&mut self, column: usize) {
        self.sort = self.sort.cycle(column);
    }
    pub fn open(&mut self, index: usize) {
        self.profile = (self.profile != Some(index)).then_some(index);
    }

    fn clear_data(&mut self) {
        (self.club, self.error, self.profile) = (None, None, None);
        self.rows.clear();
        self.overview = None;
        self.summary.clear();
    }

    pub fn begin(&mut self, save: &Path) -> bool {
        let held = self.save.as_deref() == Some(save);
        if held && (self.reading || self.club.is_some() || self.error.is_some()) {
            return false;
        }
        if !held {
            self.sort = Sort::default();
        }
        (self.save, self.reading) = (Some(save.to_path_buf()), true);
        self.clear_data();
        true
    }

    pub fn finish(
        &mut self,
        save: &Path,
        club: Option<String>,
        rows: Vec<SquadRow>,
        summary: String,
    ) {
        if self.save.as_deref() == Some(save) {
            (self.reading, self.error, self.club) = (false, None, club);
            (self.rows, self.summary, self.profile) = (rows, summary, None);
            self.overview = None;
        }
    }

    pub fn choose(&mut self, chosen: Option<Chosen>) {
        if self.chosen != chosen {
            (self.chosen, self.save, self.reading, self.sort) =
                (chosen, None, false, Sort::default());
            self.clear_data();
        }
    }

    pub fn order(&self) -> Vec<usize> {
        let idx: Vec<usize> = (0..self.rows.len()).collect();
        let Some(col) = self.sort.column() else {
            return idx;
        };
        let keys: Vec<Option<String>> = self
            .rows
            .iter()
            .map(|r| {
                let c = r.cells.get(col)?;
                (!matches!(c.as_str(), "" | "-" | "not for sale" | "?")).then(|| c.clone())
            })
            .collect();
        self.sort.order(&idx, &keys)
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

    #[test]
    fn portuguese_squad_helpers_localize_team_scope_and_phases() {
        use fm_core::patch::Phase;
        assert_eq!(team_label_in("0", Language::Portuguese), "Equipa principal");
        assert_eq!(team_label_in("2", Language::Portuguese), "Equipa 2");
        assert_eq!(
            scope_line_in(true, 26, 105, Language::Portuguese),
            "Aplica-se a 26 jogadores da equipa principal dos 105 no plantel"
        );
        assert_eq!(
            phase_line_in(Some(Phase::Writing), Language::Portuguese),
            "Passo 2 de 4 · A gravar cópia…"
        );
    }
}
