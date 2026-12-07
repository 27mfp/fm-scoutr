//! `fm catalog-players`: one snapshot's players filtered by the rules the window's Players tab
//! uses (`fm_store::filters`), sorted on request, and printed as JSON lines or the tab's CSV.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::process::ExitCode;

use fm_core::json_string;
use fm_store::filters::{CSV_HEADER, FilterFields, PlayerFilter, PlayerView, csv_line};
use fm_store::{Catalog, PlayerRow};

/// What a player list is sorted by. Abilities, value, wage and age sort largest first, name and
/// contract end earliest first; `--reverse` flips either. A player with no value for the key
/// sorts last in both directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SortKey {
    Name,
    Age,
    CurrentAbility,
    PotentialAbility,
    Value,
    Wage,
    ContractEnd,
}

impl SortKey {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "name" => Self::Name,
            "age" => Self::Age,
            "ca" => Self::CurrentAbility,
            "pa" => Self::PotentialAbility,
            "value" => Self::Value,
            "wage" => Self::Wage,
            "contract" => Self::ContractEnd,
            _ => return None,
        })
    }

    fn ascending_by_default(self) -> bool {
        matches!(self, Self::Name | Self::ContractEnd)
    }

    /// Compare two rows that both hold the key; `None` when either does not.
    fn compare(self, left: &PlayerView, right: &PlayerView) -> Option<Ordering> {
        let (a, b) = (&left.row, &right.row);
        let number = |x: Option<i64>, y: Option<i64>| Some(x?.cmp(&y?));
        match self {
            Self::Name => Some(left.name_key.cmp(&right.name_key)),
            Self::Age => number(a.age, b.age),
            Self::CurrentAbility => Some(a.current_ability.cmp(&b.current_ability)),
            Self::PotentialAbility => number(a.potential_ability, b.potential_ability),
            Self::Value => number(a.transfer_value, b.transfer_value),
            Self::Wage => number(a.wage, b.wage),
            Self::ContractEnd => Some(a.contract_end.as_deref()?.cmp(b.contract_end.as_deref()?)),
        }
    }

    fn holds(self, view: &PlayerView) -> bool {
        let row = &view.row;
        match self {
            Self::Name | Self::CurrentAbility => true,
            Self::Age => row.age.is_some(),
            Self::PotentialAbility => row.potential_ability.is_some(),
            Self::Value => row.transfer_value.is_some(),
            Self::Wage => row.wage.is_some(),
            Self::ContractEnd => row.contract_end.is_some(),
        }
    }
}

/// Everything `fm catalog-players` was asked for, before the filter's bounds are checked.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Request {
    pub(super) name: String,
    pub(super) club: String,
    pub(super) position: String,
    pub(super) min_ca: String,
    pub(super) max_ca: String,
    pub(super) min_pa: String,
    pub(super) max_pa: String,
    pub(super) min_age: String,
    pub(super) max_age: String,
    pub(super) max_wage: String,
    pub(super) max_value: String,
    pub(super) contract_before: String,
    pub(super) min_familiarity: String,
    /// `0` men's clubs, `1` women's; free agents are always kept.
    pub(super) gender: Option<i64>,
    pub(super) my_club: bool,
    pub(super) sort: Option<SortKey>,
    pub(super) reverse: bool,
    pub(super) limit: Option<usize>,
    pub(super) csv: bool,
}

impl Request {
    /// Parse the flags. A flag given twice, a flag missing its value, an unknown flag or a
    /// value outside its set is `None`, a usage error; bounds are checked by
    /// [`Request::filter`], which can say what is wrong with them.
    pub(super) fn parse(options: &[String]) -> Option<Self> {
        let mut request = Self::default();
        let mut seen = HashSet::new();
        let mut rest = options.iter();
        while let Some(flag) = rest.next() {
            if !seen.insert(flag.as_str()) {
                return None;
            }
            match flag.as_str() {
                "--my-club" => request.my_club = true,
                "--reverse" => request.reverse = true,
                "--csv" => request.csv = true,
                _ => {
                    let value = rest.next()?.clone();
                    match flag.as_str() {
                        "--name" => request.name = value,
                        "--club" => request.club = value,
                        "--position" => request.position = value,
                        "--min-ca" => request.min_ca = value,
                        "--max-ca" => request.max_ca = value,
                        "--min-pa" => request.min_pa = value,
                        "--max-pa" => request.max_pa = value,
                        "--min-age" => request.min_age = value,
                        "--max-age" => request.max_age = value,
                        "--max-wage" => request.max_wage = value,
                        "--max-value" => request.max_value = value,
                        "--contract-before" => request.contract_before = value,
                        "--min-familiarity" => request.min_familiarity = value,
                        "--gender" => {
                            request.gender = Some(match value.as_str() {
                                "men" => 0,
                                "women" => 1,
                                _ => return None,
                            });
                        }
                        "--sort" => request.sort = Some(SortKey::parse(&value)?),
                        "--limit" => request.limit = Some(value.parse().ok()?),
                        _ => return None,
                    }
                }
            }
        }
        if request.reverse && request.sort.is_none() {
            return None;
        }
        Some(request)
    }

    /// The Players tab's filter for these flags, or what is wrong with them.
    pub(super) fn filter(&self) -> Result<PlayerFilter, String> {
        // Familiarity narrows a position filter and asks nothing on its own, so alone it is
        // refused rather than silently ignored.
        if !self.min_familiarity.trim().is_empty() && self.position.trim().is_empty() {
            return Err("--min-familiarity needs --position".into());
        }
        let mut filter = PlayerFilter::parse(FilterFields {
            search: &self.name,
            club: &self.club,
            position: &self.position,
            ca_min: &self.min_ca,
            ca_max: &self.max_ca,
            pa_min: &self.min_pa,
            pa_max: &self.max_pa,
            age_min: &self.min_age,
            age_max: &self.max_age,
            wage_max: &self.max_wage,
            contract_before: &self.contract_before,
            value_max: &self.max_value,
            familiarity_min: &self.min_familiarity,
            my_club: self.my_club,
        })?;
        filter.club_gender = self.gender;
        Ok(filter)
    }
}

pub(super) fn run(database: &str, id: i64, request: &Request) -> ExitCode {
    let filter = match request.filter() {
        Ok(filter) => filter,
        Err(wrong) => {
            eprintln!("fm: {wrong}");
            return ExitCode::from(2);
        }
    };
    match list(database, id, request, &filter) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fm: {error}");
            ExitCode::FAILURE
        }
    }
}

fn list(database: &str, id: i64, request: &Request, filter: &PlayerFilter) -> Result<(), String> {
    let catalog = Catalog::open_read_only(database).map_err(|error| error.to_string())?;
    let players: Vec<PlayerView> = catalog
        .players(id)
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(PlayerView::new)
        .collect();
    // The search is asked for every hit it holds: a smaller cap would drop matching players
    // before the other filters ever saw them.
    let matched: Option<HashSet<i64>> = if filter.search.is_empty() {
        None
    } else {
        let cap = u32::try_from(players.len()).unwrap_or(u32::MAX);
        Some(
            catalog
                .search_players(id, &filter.search, cap)
                .map_err(|error| error.to_string())?
                .into_iter()
                .collect(),
        )
    };
    let my_club = if request.my_club {
        let club = catalog
            .managed_club(id)
            .map_err(|error| error.to_string())?;
        Some(
            club.ok_or_else(|| format!("snapshot {id} records no club managed by a human"))?
                .0,
        )
    } else {
        None
    };
    let mut shown = filter.apply(&players, matched.as_ref(), my_club);
    if let Some(key) = request.sort {
        sort(&mut shown, &players, key, request.reverse);
    }
    shown.truncate(request.limit.unwrap_or(usize::MAX));
    if request.csv {
        println!("{CSV_HEADER}");
    }
    for index in shown {
        let row = &players[index as usize].row;
        if request.csv {
            println!("{}", csv_line(row));
        } else {
            println!("{}", line(index as usize, row));
        }
    }
    Ok(())
}

/// Sort the kept indices by `key`, ties left in snapshot order, rows without the key last.
pub(super) fn sort(shown: &mut [u32], players: &[PlayerView], key: SortKey, reverse: bool) {
    let descending = key.ascending_by_default() == reverse;
    shown.sort_by(|&a, &b| {
        let (a, b) = (&players[a as usize], &players[b as usize]);
        match (key.holds(a), key.holds(b)) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => Ordering::Equal,
            (true, true) => {
                let order = key.compare(a, b).unwrap_or(Ordering::Equal);
                if descending { order.reverse() } else { order }
            }
        }
    });
}

/// One player as a JSON object. `ordinal` is the row's place in the snapshot, the key a
/// player's archived profile is read back by. Wage and transfer value are the raw units the
/// catalog stores.
pub(super) fn line(ordinal: usize, player: &PlayerRow) -> String {
    fn number(value: Option<i64>) -> String {
        value.map_or_else(|| "null".to_owned(), |value| value.to_string())
    }
    fn text(value: Option<&str>) -> String {
        value.map_or_else(|| "null".to_owned(), json_string)
    }
    let positions: Vec<String> = player
        .positions
        .iter()
        .map(|code| json_string(code))
        .collect();
    format!(
        "{{\"ordinal\":{ordinal},\"uid\":{},\"unique_id\":{},\"name\":{},\"club_uid\":{},\
         \"club\":{},\"nation_id\":{},\"age\":{},\"current_ability\":{},\
         \"potential_ability\":{},\"positions\":[{}],\"wage\":{},\"contract_end\":{},\
         \"transfer_value\":{}}}",
        player.uid,
        number(player.unique_id),
        json_string(&player.name),
        number(player.club_uid),
        text(player.club.as_deref()),
        number(player.nation_id),
        number(player.age),
        player.current_ability,
        number(player.potential_ability),
        positions.join(","),
        number(player.wage),
        text(player.contract_end.as_deref()),
        number(player.transfer_value),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn player() -> PlayerRow {
        PlayerRow {
            uid: 7,
            unique_id: Some(91_000_007),
            name: "Rúben \"Test\" Silva".to_owned(),
            club_uid: Some(3),
            club: Some("Atlético Clube".to_owned()),
            club_gender: Some(0),
            nation_id: Some(126),
            age: Some(24),
            current_ability: 140,
            potential_ability: Some(165),
            wage: None,
            contract_end: Some("2029-06-30".to_owned()),
            transfer_value: Some(12_000_000),
            positions: vec!["DC".to_owned(), "DM".to_owned()],
            position_ratings: vec![("DC".to_owned(), 20), ("DM".to_owned(), 15)],
        }
    }

    fn kept(flags: &[&str], rows: Vec<PlayerRow>) -> Vec<u32> {
        let filter = Request::parse(&options(flags)).unwrap().filter().unwrap();
        let views: Vec<PlayerView> = rows.into_iter().map(PlayerView::new).collect();
        filter.apply(&views, None, None)
    }

    #[test]
    fn no_options_keeps_every_player() {
        assert_eq!(Request::parse(&[]), Some(Request::default()));
        assert_eq!(kept(&[], vec![player()]), vec![0]);
    }

    #[test]
    fn a_repeated_missing_or_unknown_option_is_refused() {
        assert!(Request::parse(&options(&["--club", "a", "--club", "b"])).is_none());
        assert!(Request::parse(&options(&["--min-ca"])).is_none());
        assert!(Request::parse(&options(&["--offset", "3"])).is_none());
        assert!(Request::parse(&options(&["--gender", "mixed"])).is_none());
        assert!(Request::parse(&options(&["--sort", "speed"])).is_none());
        assert!(Request::parse(&options(&["--reverse"])).is_none());
        assert!(Request::parse(&options(&["--csv", "--csv"])).is_none());
    }

    #[test]
    fn bad_bounds_are_refused_with_a_reason() {
        for flags in [
            &["--min-ca", "abc"][..],
            &["--min-ca", "150", "--max-ca", "100"],
            &["--max-wage", "-1"],
            &["--contract-before", "2029-13-01"],
            &["--min-familiarity", "15"],
        ] {
            assert!(
                Request::parse(&options(flags)).unwrap().filter().is_err(),
                "{flags:?} must be refused"
            );
        }
    }

    #[test]
    fn club_folds_accents_and_position_is_a_prefix_of_a_natural_one() {
        assert_eq!(kept(&["--club", "atletico"], vec![player()]), vec![0]);
        assert_eq!(kept(&["--position", "d"], vec![player()]), vec![0]);
        assert!(kept(&["--position", "ST"], vec![player()]).is_empty());
        assert!(
            kept(
                &["--position", "DM", "--min-familiarity", "16"],
                vec![player()]
            )
            .is_empty()
        );
    }

    #[test]
    fn the_advanced_bounds_reach_the_filter() {
        assert_eq!(
            kept(
                &[
                    "--max-age",
                    "24",
                    "--max-value",
                    "12000000",
                    "--contract-before",
                    "2029-06-30"
                ],
                vec![player()]
            ),
            vec![0]
        );
        // A wage nobody recorded fails a wage bound.
        assert!(kept(&["--max-wage", "100000"], vec![player()]).is_empty());
        let mut women = player();
        women.club_gender = Some(1);
        let mut free = player();
        free.club_gender = None;
        assert_eq!(
            kept(&["--gender", "men"], vec![player(), women, free]),
            vec![0, 2]
        );
    }

    #[test]
    fn sorting_puts_rows_without_the_key_last_in_either_direction() {
        let mut rows = Vec::new();
        for (uid, value) in [(1, Some(5)), (2, None), (3, Some(9)), (4, Some(5))] {
            let mut row = player();
            row.uid = uid;
            row.transfer_value = value;
            rows.push(PlayerView::new(row));
        }
        let mut shown = vec![0, 1, 2, 3];
        sort(&mut shown, &rows, SortKey::Value, false);
        assert_eq!(shown, vec![2, 0, 3, 1]);
        sort(&mut shown, &rows, SortKey::Value, true);
        assert_eq!(shown, vec![0, 3, 2, 1]);
    }

    #[test]
    fn a_line_is_one_escaped_json_object_with_nulls_for_unknowns() {
        assert_eq!(
            line(4, &player()),
            "{\"ordinal\":4,\"uid\":7,\"unique_id\":91000007,\"name\":\"Rúben \\\"Test\\\" Silva\",\
             \"club_uid\":3,\"club\":\"Atlético Clube\",\"nation_id\":126,\"age\":24,\
             \"current_ability\":140,\"potential_ability\":165,\"positions\":[\"DC\",\"DM\"],\
             \"wage\":null,\"contract_end\":\"2029-06-30\",\"transfer_value\":12000000}"
        );
    }
}
