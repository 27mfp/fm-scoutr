//! The transfer search: players the managed club could sign, read from the save.
//!
//! The save holds every player with his positions, age, ability and transfer value, so the
//! whole search is a filtered scan — no game, reproducible (ADR 0001). The club's own players
//! are not transfer targets for themselves and are excluded.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::reply::{Backend, Code, ToolError};
use crate::save::saves::save_failed;
use fm_core::Date;
use serde_json::{Value, json};

/// The schema's position names and the save's position codes.
fn position_code(position: &str) -> Option<&'static str> {
    match position {
        "goalkeeper" => Some("GK"),
        "centre_back" => Some("DC"),
        "left_back" => Some("DL"),
        "right_back" => Some("DR"),
        "defensive_midfielder" => Some("DM"),
        "central_midfielder" => Some("MC"),
        "attacking_midfielder" => Some("AMC"),
        "left_winger" => Some("AML"),
        "right_winger" => Some("AMR"),
        "striker" => Some("STC"),
        _ => None,
    }
}

/// Whether one player row passes the search's filters. Pure, so tests can drive it with
/// synthetic rows; `transfer_value_unknown` counts rows a fee filter had to skip.
fn matches(
    name: Option<&str>,
    full_name: Option<&str>,
    natural_positions: &[&str],
    age: Option<u32>,
    ability: Option<u32>,
    transfer_value: Option<u32>,
    filters: &Filters,
    transfer_value_unknown: &mut usize,
) -> bool {
    if let Some(query) = filters.name
        && !full_name
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains(&query.to_ascii_lowercase())
    {
        return false;
    }
    if let Some(code) = filters.position_code
        && !natural_positions.contains(&code)
    {
        return false;
    }
    if let Some(max) = filters.max_age
        && age.is_none_or(|value| value > max)
    {
        return false;
    }
    if let Some(max) = filters.max_fee {
        match transfer_value {
            Some(value) if value <= max => {}
            Some(_) => return false,
            None => {
                // A player whose value the save does not state cannot be honestly filtered
                // by fee; he is skipped and counted, never silently included.
                *transfer_value_unknown += 1;
                return false;
            }
        }
    }
    if let Some(min) = filters.min_ability
        && ability.is_none_or(|value| value < min)
    {
        return false;
    }
    let _ = name;
    true
}

/// The search's filters, exactly what the schema advertises.
#[derive(Default)]
pub struct Filters<'a> {
    pub name: Option<&'a str>,
    /// The schema's position name, resolved to the save's code before this.
    pub position_code: Option<&'a str>,
    pub max_age: Option<u32>,
    pub max_fee: Option<u32>,
    pub min_ability: Option<u32>,
}

/// One search's arguments, as the tool takes them.
pub struct Search<'a> {
    pub position: Option<&'a str>,
    pub name: Option<&'a str>,
    pub max_age: Option<u32>,
    pub max_fee: Option<u32>,
    pub min_ability: Option<u32>,
    /// Only players holding the nationality of the club's country, who take no international
    /// roster slot.
    pub domestic_only: bool,
    /// Restrict to another club's active, verified contract ending in this window.
    pub contract_expiry_months: Option<u32>,
    pub league: Option<League>,
    pub limit: usize,
}

/// A league is a name in the configured editor-ID map, not a club name or
/// a save-local competition ID. No map is consulted on an unfiltered call.
pub struct League {
    name: String,
    database_id: u32,
}

impl League {
    pub fn resolve(raw: &Value) -> Result<Self, ToolError> {
        let query = raw
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ToolError::invalid(
                    "league must be a non-empty name",
                    "Pass a division name or omit league.",
                )
            })?;
        // Same sources as the desktop importer. Never accept a file path from
        // a tool call or fall back from an invalid explicit map to another one.
        let path = fm_core::paths::env_override("FM_SCOUTR_NAMES", "FM_SCOUT_NAMES")
            .map(PathBuf::from)
            .or_else(|| {
                let base = std::env::var_os("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .or_else(|| {
                        std::env::var_os("HOME")
                            .map(|home| PathBuf::from(home).join(".local/share"))
                    })?;
                Some(fm_core::paths::data_path(&base, "names.csv"))
            });
        let names = path
            .and_then(|path| fm_core::names::CompetitionNames::read(path).ok())
            .ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::SaveReader,
                    "league requires a readable competition name map",
                    "Set FM_SCOUTR_NAMES to a valid database_id,name CSV or install the app's names.csv.",
                )
            })?;
        let mut ids = names.matching_ids(query);
        let database_id = ids.next().ok_or_else(|| {
            ToolError::new(
                Code::NotFound,
                Backend::SaveReader,
                "league is not in the competition name map",
                "Use the full division name in the configured database_id,name CSV.",
            )
        })?;
        if ids.next().is_some() {
            return Err(ToolError::invalid(
                "league matches multiple competition database IDs",
                "Use a unique division name in the configured database_id,name CSV.",
            ));
        }
        Ok(Self {
            name: query.to_owned(),
            database_id,
        })
    }

    fn clubs(&self, save: &fm_core::SaveFile) -> Result<HashSet<u32>, ToolError> {
        fm_core::competition_rules::current_division_clubs(&save.session(), self.database_id)
            .map_err(save_failed)?
            .ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::SaveReader,
                    "current first-team division membership is not verified for this league",
                    "Choose an in-season division with fixtures and promotion/relegation rules, or omit league.",
                )
            })
    }
}

/// The inclusive expiry window starts on the in-game save date, not the host date.
#[derive(Clone, Copy)]
struct ExpiryWindow {
    from: Date,
    through: Date,
}

impl ExpiryWindow {
    fn new(from: Date, months: u32) -> Option<Self> {
        if !(1..=24).contains(&months) {
            return None;
        }
        let month = u32::from(from.month.checked_sub(1)?) + months;
        let y = u32::from(from.year) + month / 12;
        let m = month % 12 + 1;
        let through = (1..=u32::from(from.day))
            .rev()
            .find_map(|day| fm_core::info::unpack_yyyymmdd(y * 10_000 + m * 100 + day))?;
        Some(Self { from, through })
    }
}

/// Do not treat free agents, loanees, a future registration or a fallback date
/// without verified contract terms as proof that a player's active deal expires.
fn current_contract_end(
    club: Option<u32>,
    selected: Option<&fm_core::contracts::Registration>,
    on_loan: Option<bool>,
    as_of: Date,
) -> Option<Date> {
    let contract = selected?;
    if club.is_none()
        || contract.club_uid != club
        || !contract.has_terms
        || on_loan != Some(false)
        || contract.start.is_none_or(|start| start > as_of)
    {
        return None;
    }
    contract.end
}

/// Run one search against one save and return the reply object.
pub fn search_json(path: &Path, search: &Search) -> Result<Value, ToolError> {
    let save = fm_core::SaveFile::open(path).map_err(save_failed)?;
    let expiry_window = search
        .contract_expiry_months
        .map(|months| {
            let from = save.info().game_date.ok_or_else(|| {
                ToolError::new(
                    Code::PreconditionFailed,
                    Backend::SaveReader,
                    "no in-game date could be decoded from this save",
                    "Choose a dated save or omit contract_expiry_months.",
                )
            })?;
            ExpiryWindow::new(from, months).ok_or_else(|| {
                ToolError::invalid(
                    "contract_expiry_months must produce a valid 1–24 month date window",
                    "Pass contract_expiry_months between 1 and 24, or omit it.",
                )
            })
        })
        .transpose()?;
    let league_clubs = search
        .league
        .as_ref()
        .map(|league| league.clubs(&save))
        .transpose()?;
    let table = fm_core::players::read_table(save.container(), save.info()).map_err(save_failed)?;
    let managed = fm_core::managed_clubs::read(save.container(), save.info());
    let managed = if expiry_window.is_some() || league_clubs.is_some() {
        let managed = managed.map_err(save_failed)?;
        match managed.clubs.as_slice() {
            [club] => Some(club.club_uid),
            _ => {
                return Err(ToolError::new(
                    Code::PreconditionFailed,
                    Backend::SaveReader,
                    "no unique managed club for a search that excludes its own players",
                    "Choose a save with one managed club or omit league and contract_expiry_months.",
                ));
            }
        }
    } else {
        managed
            .ok()
            .and_then(|managed| managed.clubs.first().map(|club| club.club_uid))
    };
    // A women's club's players are not targets for a men's club, and the reverse; the clubs
    // table's gender says which side a player's club is on. Free agents have no club to say.
    let clubs = fm_core::clubs::read_table(save.container(), save.info()).ok();
    let gender_of = |uid: Option<u32>| {
        let clubs = clubs.as_ref()?;
        clubs.read.index.club(uid?)?.gender
    };
    let own_gender = gender_of(managed);
    let own_nation = table
        .players
        .iter()
        .find(|player| managed.is_some() && player.club_uid == managed)
        .and_then(|player| player.club_nation_id);

    let candidates = table.players.iter().map(|player| {
        let contract = player.contract.as_deref();
        Candidate {
            uid: player.uid,
            name: player.full_name.as_deref().or(player.name.as_deref()),
            age: player.age,
            positions: &player.natural_positions,
            club_uid: player.club_uid,
            club_name: player.club_name.as_deref(),
            gender: gender_of(player.club_uid),
            domestic: own_nation.is_some_and(|nation| {
                player.nation_id == Some(nation) || player.second_nation_ids.contains(&nation)
            }),
            ability: player.ability.current,
            potential: player.ability.potential,
            transfer_value: player.transfer_value,
            transfer_value_state: player.transfer_value_state,
            selected: contract.and_then(|c| c.selected_registration()),
            on_loan: contract.and_then(|c| c.loan.on_loan),
        }
    });
    Ok(scan(
        path,
        search,
        managed,
        own_gender,
        expiry_window,
        league_clubs.as_ref(),
        candidates,
    ))
}

// The scan only needs this view of each decoded record. No copying the player
// table or constructing entire saves for tests of the combined filters.
#[derive(Default)]
struct Candidate<'a> {
    uid: u32,
    name: Option<&'a str>,
    age: Option<u32>,
    positions: &'a [&'a str],
    club_uid: Option<u32>,
    club_name: Option<&'a str>,
    gender: Option<u32>,
    domestic: bool,
    ability: u32,
    potential: Option<u32>,
    transfer_value: Option<u32>,
    transfer_value_state: &'a str,
    selected: Option<&'a fm_core::contracts::Registration>,
    on_loan: Option<bool>,
}

fn scan<'a>(
    path: &Path,
    search: &Search,
    managed: Option<u32>,
    own_gender: Option<u32>,
    expiry_window: Option<ExpiryWindow>,
    league_clubs: Option<&HashSet<u32>>,
    candidates: impl IntoIterator<Item = Candidate<'a>>,
) -> Value {
    let Search {
        position,
        name,
        max_age,
        max_fee,
        min_ability,
        domestic_only,
        contract_expiry_months,
        ref league,
        limit,
    } = *search;
    let position_code = position.and_then(position_code);
    let filters = Filters {
        name,
        position_code,
        max_age,
        max_fee,
        min_ability,
    };

    let mut scanned = 0usize;
    let mut own_club_players = 0usize;
    let mut other_gender = 0usize;
    let mut unknown_value = 0usize;
    let mut unresolved_expiry = 0usize;
    let mut targets: Vec<Value> = Vec::new();
    for player in candidates {
        scanned += 1;
        if let Some(uid) = managed
            && player.club_uid == Some(uid)
        {
            own_club_players += 1;
            continue;
        }
        if let (Some(own), Some(theirs)) = (own_gender, player.gender)
            && own != theirs
        {
            other_gender += 1;
            continue;
        }
        if let Some(clubs) = league_clubs
            && !player.club_uid.is_some_and(|uid| clubs.contains(&uid))
        {
            continue;
        }
        if domestic_only && !player.domestic {
            continue;
        }
        if !matches(
            name,
            player.name,
            player.positions,
            player.age,
            Some(player.ability),
            player.transfer_value,
            &filters,
            &mut unknown_value,
        ) {
            continue;
        }
        let contract_end = if let Some(window) = expiry_window {
            let end = current_contract_end(
                player.club_uid,
                player.selected,
                player.on_loan,
                window.from,
            );
            match end {
                Some(end) if (window.from..=window.through).contains(&end) => Some(end),
                Some(_) => continue,
                None => {
                    unresolved_expiry += 1;
                    continue;
                }
            }
        } else {
            None
        };
        let mut row = json!({
            "uid": player.uid,
            "name": player.name,
            "age": player.age,
            "positions": player.positions,
            "club": player.club_name,
            "ability": Some(player.ability),
            "potential": Some(player.potential),
            "transfer_value": player.transfer_value,
            "transfer_value_state": player.transfer_value_state,
            "wage": player.selected.map(|registration| registration.wage),
        });
        if let Some(end) = contract_end {
            row["contract_end"] = json!(end.to_string());
        }
        targets.push(row);
    }

    // The strongest first, then the limit: cutting in table order would keep whichever rows the
    // save lists first, not the best.
    targets.sort_by_key(|row| std::cmp::Reverse(row["ability"].as_u64()));
    let matched_total = targets.len();
    targets.truncate(limit);

    let mut reply = json!({
        "save": path.display().to_string(),
        "filters": {
            "name": name,
            "position": position,
            "position_code": position_code,
            "max_age": max_age,
            "max_fee": max_fee,
            "min_ability": min_ability,
            "domestic_only": domestic_only,
        },
        "scanned": scanned,
        "own_club_players_excluded": own_club_players,
        "other_gender_excluded": other_gender,
        "matched": matched_total,
        "skipped_unknown_transfer_value": unknown_value,
        "returned": targets.len(),
        "limit": limit,
        "players": targets,
        "note": "the save holds every player's transfer value where the game states one; rows                 without one are skipped by a fee filter and counted, never guessed",
    });
    if let Some(window) = expiry_window {
        reply["filters"]["contract_expiry_months"] = json!(contract_expiry_months);
        reply["contract_expiry_window"] =
            json!({"from": window.from.to_string(), "through": window.through.to_string()});
        reply["skipped_unresolved_contract_expiry"] = json!(unresolved_expiry);
    }
    if let Some(league) = league {
        reply["filters"]["league"] = json!(league.name);
        reply["league_database_id"] = json!(league.database_id);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Player<'a> {
        name: &'a str,
        positions: &'a [&'a str],
        age: u32,
        ability: u32,
        value: Option<u32>,
    }

    fn row<'a>(
        name: &'a str,
        positions: &'a [&'a str],
        age: u32,
        ability: u32,
        value: Option<u32>,
    ) -> Player<'a> {
        Player {
            name,
            positions,
            age,
            ability,
            value,
        }
    }

    impl Player<'_> {
        fn matches(&self, filters: &Filters, unknown: &mut usize) -> bool {
            matches(
                None,
                Some(self.name),
                self.positions,
                Some(self.age),
                Some(self.ability),
                self.value,
                filters,
                unknown,
            )
        }
    }

    #[test]
    fn the_position_codes_map_the_schema_names() {
        assert_eq!(position_code("goalkeeper"), Some("GK"));
        assert_eq!(position_code("striker"), Some("STC"));
        assert_eq!(position_code("corner_back"), None);
    }

    #[test]
    fn a_row_matches_when_every_filter_agrees() {
        let filters = Filters {
            position_code: Some("STC"),
            max_age: Some(30),
            max_fee: Some(10_000_000),
            min_ability: Some(120),
            name: Some("silva"),
        };
        let mut unknown = 0;
        let player = row("Jo Silva", &["STC", "AMC"], 24, 145, Some(8_000_000));
        assert!(player.matches(&filters, &mut unknown));
        assert_eq!(unknown, 0);
    }

    #[test]
    fn each_filter_rejects_on_its_own_terms() {
        let mut unknown = 0;
        let player = row("Jo Silva", &["STC"], 24, 145, Some(8_000_000));
        assert!(!player.matches(
            &Filters {
                position_code: Some("GK"),
                ..Default::default()
            },
            &mut unknown
        ));
        assert!(!player.matches(
            &Filters {
                max_age: Some(20),
                ..Default::default()
            },
            &mut unknown
        ));
        assert!(!player.matches(
            &Filters {
                min_ability: Some(150),
                ..Default::default()
            },
            &mut unknown
        ));
        let player = row("Jo Silva", &["STC"], 24, 145, Some(20_000_000));
        assert!(!player.matches(
            &Filters {
                max_fee: Some(10_000_000),
                ..Default::default()
            },
            &mut unknown
        ));
        let player = row("Rui Costa", &["STC"], 24, 145, Some(8_000_000));
        assert!(!player.matches(
            &Filters {
                name: Some("silva"),
                ..Default::default()
            },
            &mut unknown
        ));
    }

    #[test]
    fn a_fee_filter_skips_and_counts_players_without_a_value() {
        let mut unknown = 0;
        let player = row("Sem Valor", &["STC"], 24, 145, None);
        assert!(!player.matches(
            &Filters {
                max_fee: Some(10_000_000),
                ..Default::default()
            },
            &mut unknown
        ));
        assert_eq!(unknown, 1);
        // Without a fee filter the same row matches: unknown value is only a fee problem.
        assert!(player.matches(&Filters::default(), &mut unknown));
    }
    fn date(year: u16, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn league_and_expiry_filter_before_ranking_without_exposing_other_players() {
        let now = date(2027, 1, 31);
        let window = ExpiryWindow::new(now, 1).unwrap();
        let deal = |uid, end| fm_core::contracts::Registration {
            club_uid: Some(uid),
            club_name: None,
            team_id: 3,
            wage: 128,
            start: Some(now),
            end: Some(end),
            has_terms: true,
        };
        let contracts = [
            deal(1, now),
            deal(2, window.through),
            deal(3, now),
            deal(2, date(2027, 3, 1)),
        ];
        let row = |uid, ability, index: usize| Candidate {
            uid,
            ability,
            club_uid: contracts[index].club_uid,
            gender: Some(0),
            selected: Some(&contracts[index]),
            on_loan: Some(false),
            ..Candidate::default()
        };
        let candidates = [
            row(11, 199, 0), // managed
            row(12, 120, 1),
            row(13, 178, 2), // outside this league
            row(14, 190, 3), // too late
            Candidate {
                on_loan: Some(true),
                ..row(15, 195, 1)
            },
            Candidate {
                gender: Some(1),
                ..row(16, 200, 1)
            },
            Candidate {
                club_uid: None,
                ..row(17, 198, 1)
            },
            row(18, 152, 1), // better match after the limit
        ];
        let search = Search {
            league: Some(League {
                name: "Liga Única".into(),
                database_id: 101,
            }),
            contract_expiry_months: Some(1),
            limit: 1,
            position: None,
            name: None,
            domestic_only: false,
            max_age: None,
            max_fee: None,
            min_ability: None,
        };
        let reply = scan(
            Path::new("synthetic.fm"),
            &search,
            Some(1),
            Some(0),
            Some(window),
            Some(&HashSet::from([1, 2])),
            candidates,
        );
        assert_eq!(reply["scanned"], 8);
        assert_eq!(reply["matched"], 2);
        assert_eq!(reply["returned"], 1);
        assert_eq!(reply["own_club_players_excluded"], 1);
        assert_eq!(reply["other_gender_excluded"], 1);
        assert_eq!(reply["skipped_unresolved_contract_expiry"], 1);
        assert_eq!(reply["players"][0]["uid"], 18);
        assert_eq!(
            reply["players"][0]["contract_end"],
            window.through.to_string()
        );
        assert_eq!(reply["players"][0]["wage"], 128);
        assert_eq!(reply["filters"]["league"], "Liga Única");
        assert_eq!(reply["league_database_id"], 101);
    }

    #[test]
    fn contract_window_is_inclusive_and_clips_calendar_months() {
        let from = date(2028, 1, 31);
        let win = ExpiryWindow::new(from, 1).unwrap();
        assert_eq!(win.from, from);
        assert_eq!(win.through, date(2028, 2, 29));
        assert!((win.from..=win.through).contains(&win.from));
        assert!((win.from..=win.through).contains(&win.through));
        assert!(!(win.from..=win.through).contains(&date(2028, 3, 1)));
        assert_eq!(
            ExpiryWindow::new(date(2027, 12, 31), 2).unwrap().through,
            date(2028, 2, 29)
        );
        assert_eq!(
            ExpiryWindow::new(date(2027, 1, 31), 1).unwrap().through,
            date(2027, 2, 28)
        );
        assert!(ExpiryWindow::new(from, 0).is_none());
        assert!(ExpiryWindow::new(from, 25).is_none());
    }

    #[test]
    fn expiry_requires_an_active_contract_with_terms_at_the_rendered_club() {
        let now = date(2028, 1, 31);
        let end = date(2028, 2, 29);
        let mut row = fm_core::contracts::Registration {
            club_uid: Some(12),
            club_name: None,
            team_id: 3,
            wage: 4000,
            start: Some(date(2027, 7, 1)),
            end: Some(end),
            has_terms: true,
        };
        assert_eq!(
            current_contract_end(Some(12), Some(&row), Some(false), now),
            Some(end)
        );
        for (club, loan) in [
            (None, Some(false)),
            (Some(13), Some(false)),
            (Some(12), None),
            (Some(12), Some(true)),
        ] {
            assert_eq!(current_contract_end(club, Some(&row), loan, now), None);
        }
        assert_eq!(current_contract_end(Some(12), None, Some(false), now), None);
        row.start = Some(date(2028, 2, 1));
        assert_eq!(
            current_contract_end(Some(12), Some(&row), Some(false), now),
            None
        );
        row.start = Some(now);
        row.has_terms = false;
        assert_eq!(
            current_contract_end(Some(12), Some(&row), Some(false), now),
            None
        );
    }
}
