//! `fm catalog-players`: one snapshot's players as the window's Players tab reads them, filtered
//! the same way and printed as JSON lines.

use std::collections::HashSet;

use fm_core::json_string;
use fm_store::{Catalog, PlayerRow};

/// The filters `fm catalog-players` takes. Every bound is inclusive.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Filter {
    pub(super) name: Option<String>,
    pub(super) club: Option<String>,
    pub(super) position: Option<String>,
    pub(super) min_ca: Option<i64>,
    pub(super) max_ca: Option<i64>,
    pub(super) min_pa: Option<i64>,
    pub(super) max_pa: Option<i64>,
    pub(super) limit: Option<usize>,
}

impl Filter {
    /// Parse `--flag value` pairs. A flag given twice, a flag without a value, an unknown flag
    /// or a number that does not parse is `None`, which the caller reports as a usage error.
    pub(super) fn parse(options: &[String]) -> Option<Self> {
        let mut filter = Self::default();
        for option in options.chunks(2) {
            let [flag, value] = option else {
                return None;
            };
            let number = || value.parse::<i64>().ok();
            let slot_is_free = match flag.as_str() {
                "--name" => filter.name.replace(value.clone()).is_none(),
                "--club" => filter.club.replace(value.to_lowercase()).is_none(),
                "--position" => filter.position.replace(value.to_uppercase()).is_none(),
                "--min-ca" => filter.min_ca.replace(number()?).is_none(),
                "--max-ca" => filter.max_ca.replace(number()?).is_none(),
                "--min-pa" => filter.min_pa.replace(number()?).is_none(),
                "--max-pa" => filter.max_pa.replace(number()?).is_none(),
                "--limit" => filter.limit.replace(value.parse().ok()?).is_none(),
                _ => return None,
            };
            if !slot_is_free {
                return None;
            }
        }
        Some(filter)
    }

    /// Whether one row passes every filter but the name, which the catalog's search answers.
    ///
    /// A player with no potential ability recorded fails a PA bound rather than passing it: a
    /// filter asking for PA 150 or more must not list players whose PA nobody knows.
    pub(super) fn matches(&self, player: &PlayerRow) -> bool {
        let within = |value: Option<i64>, min: Option<i64>, max: Option<i64>| {
            if min.is_none() && max.is_none() {
                return true;
            }
            value.is_some_and(|value| {
                min.is_none_or(|min| value >= min) && max.is_none_or(|max| value <= max)
            })
        };
        let club = self.club.as_deref().is_none_or(|wanted| {
            player
                .club
                .as_deref()
                .is_some_and(|club| club.to_lowercase().contains(wanted))
        });
        let position = self
            .position
            .as_deref()
            .is_none_or(|wanted| player.positions.iter().any(|code| code == wanted));
        club && position
            && within(Some(player.current_ability), self.min_ca, self.max_ca)
            && within(player.potential_ability, self.min_pa, self.max_pa)
    }
}

pub(super) fn run(database: &str, id: i64, filter: &Filter) -> fm_store::Result<()> {
    let catalog = Catalog::open_read_only(database)?;
    let players = catalog.players(id)?;
    // The search is asked for every hit it holds: a smaller cap would drop matching players
    // before the other filters ever saw them.
    let named: Option<HashSet<i64>> = match &filter.name {
        Some(name) => Some(
            catalog
                .search_players(id, name, u32::try_from(players.len()).unwrap_or(u32::MAX))?
                .into_iter()
                .collect(),
        ),
        None => None,
    };
    let shown = players
        .iter()
        .enumerate()
        .filter(|(_, player)| named.as_ref().is_none_or(|uids| uids.contains(&player.uid)))
        .filter(|(_, player)| filter.matches(player))
        .take(filter.limit.unwrap_or(usize::MAX));
    for (ordinal, player) in shown {
        println!("{}", line(ordinal, player));
    }
    Ok(())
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
            club: Some("SL Benfica".to_owned()),
            club_gender: Some(0),
            nation_id: Some(126),
            age: Some(24),
            current_ability: 140,
            potential_ability: Some(165),
            wage: None,
            contract_end: Some("2029-06-30".to_owned()),
            transfer_value: Some(12_000_000),
            positions: vec!["DC".to_owned(), "DM".to_owned()],
            position_ratings: Vec::new(),
        }
    }

    #[test]
    fn no_options_is_no_filter() {
        assert_eq!(Filter::parse(&[]), Some(Filter::default()));
        assert!(Filter::default().matches(&player()));
    }

    #[test]
    fn a_repeated_missing_or_unknown_option_is_refused() {
        assert!(Filter::parse(&options(&["--club", "a", "--club", "b"])).is_none());
        assert!(Filter::parse(&options(&["--min-ca"])).is_none());
        assert!(Filter::parse(&options(&["--min-ca", "abc"])).is_none());
        assert!(Filter::parse(&options(&["--offset", "3"])).is_none());
    }

    #[test]
    fn club_is_a_case_insensitive_substring_and_position_any_natural_one() {
        let filter = Filter::parse(&options(&["--club", "benfica", "--position", "dm"])).unwrap();
        assert!(filter.matches(&player()));
        let filter = Filter::parse(&options(&["--position", "ST"])).unwrap();
        assert!(!filter.matches(&player()));
        let mut free_agent = player();
        free_agent.club = None;
        assert!(
            !Filter::parse(&options(&["--club", "a"]))
                .unwrap()
                .matches(&free_agent)
        );
    }

    #[test]
    fn ability_bounds_are_inclusive_and_an_unknown_pa_fails_them() {
        let filter = Filter::parse(&options(&["--min-ca", "140", "--max-pa", "165"])).unwrap();
        assert!(filter.matches(&player()));
        let filter = Filter::parse(&options(&["--min-ca", "141"])).unwrap();
        assert!(!filter.matches(&player()));
        let mut unknown = player();
        unknown.potential_ability = None;
        assert!(
            !Filter::parse(&options(&["--min-pa", "1"]))
                .unwrap()
                .matches(&unknown)
        );
        assert!(
            Filter::parse(&options(&["--min-ca", "1"]))
                .unwrap()
                .matches(&unknown)
        );
    }

    #[test]
    fn a_line_is_one_escaped_json_object_with_nulls_for_unknowns() {
        assert_eq!(
            line(4, &player()),
            "{\"ordinal\":4,\"uid\":7,\"unique_id\":91000007,\"name\":\"Rúben \\\"Test\\\" Silva\",\
             \"club_uid\":3,\"club\":\"SL Benfica\",\"nation_id\":126,\"age\":24,\
             \"current_ability\":140,\"potential_ability\":165,\"positions\":[\"DC\",\"DM\"],\
             \"wage\":null,\"contract_end\":\"2029-06-30\",\"transfer_value\":12000000}"
        );
    }
}
