//! Filtering the player rows and writing them out as CSV.
//!
//! The catalog answers the name search with its FTS5 index; the club, position, ability and
//! advanced bounds are applied here, over rows already decoded, so each keystroke costs one FTS
//! query and one pass over the rows instead of another catalog round trip. None of this touches
//! the reader or the store's schema, and none of it needs a window, so the rules are unit-tested.

use std::collections::HashSet;

use fm_store::PlayerRow;
use unicode_normalization::UnicodeNormalization;

/// A player row plus the folded keys its filters compare against.
///
/// Folding once per row keeps a keystroke from re-normalising 77,000 club names.
pub struct PlayerView {
    pub row: PlayerRow,
    club_key: String,
    position_keys: Vec<String>,
    position_ratings: Vec<(String, u8)>,
}

impl PlayerView {
    pub fn new(row: PlayerRow) -> Self {
        let club_key = fold(row.club.as_deref().unwrap_or(""));
        let position_keys = row
            .positions
            .iter()
            .map(|position| fold(position))
            .collect();
        let position_ratings = row
            .position_ratings
            .iter()
            .map(|(code, rating)| (fold(code), *rating))
            .collect();
        Self {
            row,
            club_key,
            position_keys,
            position_ratings,
        }
    }
}

/// Lowercase and strip accents, the comparison the name search also folds.
pub fn fold(text: &str) -> String {
    text.nfkd()
        .filter(|character| !unicode_normalization::char::is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .collect()
}

/// The filter fields as the inputs hold them.
pub struct FilterFields<'a> {
    pub search: &'a str,
    pub club: &'a str,
    pub position: &'a str,
    pub ca_min: &'a str,
    pub ca_max: &'a str,
    pub pa_min: &'a str,
    pub pa_max: &'a str,
    pub age_min: &'a str,
    pub age_max: &'a str,
    pub wage_max: &'a str,
    pub contract_before: &'a str,
    pub value_max: &'a str,
    pub familiarity_min: &'a str,
    pub my_club: bool,
}

/// A parsed filter. The empty filter keeps every row.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PlayerFilter {
    pub search: String,
    pub club: String,
    pub position: String,
    pub ca_min: Option<i64>,
    pub ca_max: Option<i64>,
    pub pa_min: Option<i64>,
    pub pa_max: Option<i64>,
    pub age_min: Option<i64>,
    pub age_max: Option<i64>,
    pub wage_max: Option<i64>,
    pub contract_before: Option<String>,
    pub value_max: Option<i64>,
    pub familiarity_min: Option<u8>,
    pub my_club: bool,
    /// When set (`0` = men's, `1` = women's), hide players belonging to clubs of the opposite
    /// gender while keeping free agents (whose club gender is `None`).
    pub club_gender: Option<i64>,
}

impl PlayerFilter {
    /// Read the bounds, refusing text that is not a number and a range that runs backwards.
    pub fn parse(fields: FilterFields<'_>) -> Result<Self, String> {
        let ca_min = bound(fields.ca_min, "CA minimum")?;
        let ca_max = bound(fields.ca_max, "CA maximum")?;
        let pa_min = bound(fields.pa_min, "PA minimum")?;
        let pa_max = bound(fields.pa_max, "PA maximum")?;
        let age_min = bound(fields.age_min, "Age minimum")?;
        let age_max = bound(fields.age_max, "Age maximum")?;
        let wage_max = bound(fields.wage_max, "Wage maximum")?;
        let value_max = bound(fields.value_max, "Value maximum")?;
        let familiarity_min = familiarity(fields.familiarity_min)?;
        check_range(ca_min, ca_max, "CA")?;
        check_range(pa_min, pa_max, "PA")?;
        check_range(age_min, age_max, "age")?;
        Ok(Self {
            search: fields.search.trim().to_owned(),
            club: fields.club.trim().to_owned(),
            position: fields.position.trim().to_owned(),
            ca_min,
            ca_max,
            pa_min,
            pa_max,
            age_min,
            age_max,
            wage_max,
            contract_before: contract_date(fields.contract_before)?,
            value_max,
            familiarity_min,
            my_club: fields.my_club,
            club_gender: None,
        })
    }

    /// Indices into `players` of the rows the filter keeps, in table order.
    ///
    /// `matched` is the FTS5 answer for [`PlayerFilter::search`]; `Some(empty)` is a search
    /// that matched no player, which must show no rows rather than every row. `my_club_uid` is
    /// the human manager's club for this snapshot, `None` when no club is known; a My club
    /// filter with no club to match keeps nothing rather than falling back to every row.
    pub fn apply(
        &self,
        players: &[PlayerView],
        matched: Option<&HashSet<i64>>,
        my_club_uid: Option<i64>,
    ) -> Vec<u32> {
        let club = fold(&self.club);
        let position = fold(&self.position);
        let mut visible = Vec::new();
        for (index, player) in players.iter().enumerate() {
            if let Some(matched) = matched
                && !matched.contains(&player.row.uid)
            {
                continue;
            }
            if !club.is_empty() && !player.club_key.contains(&club) {
                continue;
            }
            if self.my_club && player.row.club_uid != my_club_uid {
                continue;
            }
            if let (Some(wanted), Some(actual)) = (self.club_gender, player.row.club_gender)
                && actual != wanted
            {
                continue;
            }
            if !position.is_empty()
                && !player
                    .position_keys
                    .iter()
                    .any(|key| key.starts_with(&position))
            {
                continue;
            }
            // Familiarity narrows a position filter; on its own it asks nothing.
            if !position.is_empty()
                && let Some(minimum) = self.familiarity_min
                && !player
                    .position_ratings
                    .iter()
                    .any(|(code, rating)| code.starts_with(&position) && *rating >= minimum)
            {
                continue;
            }
            let ability = player.row.current_ability;
            if self.ca_min.is_some_and(|minimum| ability < minimum)
                || self.ca_max.is_some_and(|maximum| ability > maximum)
            {
                continue;
            }
            // A player whose potential is stored as an unknown range has no PA to compare.
            if self.pa_min.is_some() || self.pa_max.is_some() {
                let Some(potential) = player.row.potential_ability else {
                    continue;
                };
                if self.pa_min.is_some_and(|minimum| potential < minimum)
                    || self.pa_max.is_some_and(|maximum| potential > maximum)
                {
                    continue;
                }
            }
            if self.age_min.is_some() || self.age_max.is_some() {
                let Some(age) = player.row.age else {
                    continue;
                };
                if self.age_min.is_some_and(|minimum| age < minimum)
                    || self.age_max.is_some_and(|maximum| age > maximum)
                {
                    continue;
                }
            }
            // A row with no wage, value or contract date cannot satisfy a bound on it, the way
            // an unknown potential cannot satisfy a PA bound.
            if let Some(maximum) = self.wage_max {
                let Some(wage) = player.row.wage else {
                    continue;
                };
                if wage > maximum {
                    continue;
                }
            }
            if let Some(maximum) = self.value_max {
                let Some(value) = player.row.transfer_value else {
                    continue;
                };
                if value > maximum {
                    continue;
                }
            }
            if let Some(before) = &self.contract_before {
                let Some(end) = player.row.contract_end.as_deref() else {
                    continue;
                };
                if end > before.as_str() {
                    continue;
                }
            }
            visible.push(index as u32);
        }
        visible
    }
}

fn bound(text: &str, label: &str) -> Result<Option<i64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let value: i64 = text
        .parse()
        .map_err(|_| format!("{label} must be a whole number, not {text:?}"))?;
    if value < 0 {
        return Err(format!("{label} cannot be negative"));
    }
    Ok(Some(value))
}

/// A familiarity bound must be a game rating, 1..=20.
fn familiarity(text: &str) -> Result<Option<u8>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let value: u8 = text
        .parse()
        .map_err(|_| format!("Familiarity minimum must be a whole number, not {text:?}"))?;
    if !(1..=20).contains(&value) {
        return Err(format!(
            "Familiarity minimum must be from 1 to 20, not {value}"
        ));
    }
    Ok(Some(value))
}

/// A contract cut-off must be an ISO `YYYY-MM-DD` date, which sorts as text.
fn contract_date(text: &str) -> Result<Option<String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let bytes = text.as_bytes();
    let shaped = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit());
    let month = shaped.then(|| text[5..7].parse::<u8>().ok()).flatten();
    let day = shaped.then(|| text[8..10].parse::<u8>().ok()).flatten();
    if !matches!((month, day), (Some(1..=12), Some(1..=31))) {
        return Err(format!(
            "Contract end must be a date like 2028-06-30, not {text:?}"
        ));
    }
    Ok(Some(text.to_owned()))
}

fn check_range(min: Option<i64>, max: Option<i64>, label: &str) -> Result<(), String> {
    match (min, max) {
        (Some(min), Some(max)) if min > max => Err(format!(
            "the {label} minimum {min} is above its maximum {max}"
        )),
        _ => Ok(()),
    }
}

pub const CSV_HEADER: &str = "uid,name,club,positions,age,current_ability,potential_ability";

/// One CSV record, without its line ending.
pub fn csv_line(player: &PlayerRow) -> String {
    let fields = [
        player.uid.to_string(),
        csv_field(&player.name),
        csv_field(player.club.as_deref().unwrap_or("")),
        csv_field(&player.positions.join("|")),
        player.age.map(|age| age.to_string()).unwrap_or_default(),
        player.current_ability.to_string(),
        player
            .potential_ability
            .map(|ability| ability.to_string())
            .unwrap_or_default(),
    ];
    fields.join(",")
}

/// Neutralise spreadsheet formulas, then quote fields that would split the record.
pub fn csv_field(text: &str) -> String {
    let escaped;
    let text = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        escaped = format!("'{text}");
        escaped.as_str()
    } else {
        text
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// A file-name-safe folder name for an export of this save.
pub fn slug(text: &str) -> String {
    let mut slug = String::new();
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        String::from("save")
    } else {
        slug.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        uid: i64,
        name: &str,
        club: &str,
        ca: i64,
        pa: Option<i64>,
        positions: &[&str],
    ) -> PlayerRow {
        PlayerRow {
            unique_id: None,
            uid,
            name: name.into(),
            club_uid: None,
            club: if club.is_empty() {
                None
            } else {
                Some(club.into())
            },
            club_gender: None,
            nation_id: None,
            age: Some(24),
            current_ability: ca,
            potential_ability: pa,
            wage: None,
            contract_end: None,
            transfer_value: None,
            positions: positions
                .iter()
                .map(|position| (*position).to_owned())
                .collect(),
            position_ratings: Vec::new(),
        }
    }

    fn player(
        uid: i64,
        name: &str,
        club: &str,
        ca: i64,
        pa: Option<i64>,
        positions: &[&str],
    ) -> PlayerView {
        PlayerView::new(row(uid, name, club, ca, pa, positions))
    }

    fn fields<'a>(search: &'a str, club: &'a str, position: &'a str) -> FilterFields<'a> {
        FilterFields {
            search,
            club,
            position,
            ca_min: "",
            ca_max: "",
            pa_min: "",
            pa_max: "",
            age_min: "",
            age_max: "",
            wage_max: "",
            contract_before: "",
            value_max: "",
            familiarity_min: "",
            my_club: false,
        }
    }

    #[test]
    fn bounds_must_be_numbers_that_run_forwards() {
        let filter = PlayerFilter::parse(FilterFields {
            search: "",
            club: "",
            position: "",
            ca_min: " 120 ",
            ca_max: "180",
            pa_min: "",
            pa_max: "",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.ca_min, Some(120));
        assert_eq!(filter.ca_max, Some(180));
        assert!(
            PlayerFilter::parse(FilterFields {
                ca_min: "strong",
                ..fields("", "", "")
            })
            .unwrap_err()
            .contains("whole number")
        );
        assert!(
            PlayerFilter::parse(FilterFields {
                ca_max: "100",
                ca_min: "150",
                ..fields("", "", "")
            })
            .unwrap_err()
            .contains("above its maximum")
        );
        assert!(
            PlayerFilter::parse(FilterFields {
                pa_min: "-1",
                ..fields("", "", "")
            })
            .is_err()
        );
    }

    #[test]
    fn club_and_position_ignore_case_and_accents() {
        let players = [
            player(1, "Tonči", "FK Poeševo", 40, Some(122), &["STC"]),
            player(2, "Paul", "Greytown AFC", 90, Some(140), &["AML", "AMR"]),
        ];
        let filter = PlayerFilter::parse(fields("", "poesevo", "")).unwrap();
        assert_eq!(filter.apply(&players, None, None), [0]);
        let filter = PlayerFilter::parse(fields("", "", "st")).unwrap();
        assert_eq!(filter.apply(&players, None, None), [0]);
        let filter = PlayerFilter::parse(fields("", "", "am")).unwrap();
        assert_eq!(filter.apply(&players, None, None), [1]);
    }

    #[test]
    fn ability_ranges_keep_their_bounds_inclusive() {
        let players = [
            player(1, "A", "One", 100, Some(150), &["DC"]),
            player(2, "B", "Two", 150, None, &["MC"]),
        ];
        let filter = PlayerFilter::parse(FilterFields {
            ca_min: "100",
            ca_max: "150",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0, 1]);
        let filter = PlayerFilter::parse(FilterFields {
            ca_max: "120",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0]);
        // A PA bound drops the player whose potential is an unknown range.
        let filter = PlayerFilter::parse(FilterFields {
            pa_min: "1",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0]);
    }

    #[test]
    fn a_name_search_matches_only_the_fts_answer() {
        let players = [
            player(1, "Toni", "One", 100, Some(150), &["DC"]),
            player(2, "Paul", "Two", 100, Some(150), &["DC"]),
        ];
        let matched = HashSet::from([2]);
        let filter = PlayerFilter::parse(fields("paul", "", "")).unwrap();
        assert_eq!(filter.apply(&players, Some(&matched), None), [1]);
        // An FTS answer with no players must not fall back to every row.
        assert!(
            filter
                .apply(&players, Some(&HashSet::new()), None)
                .is_empty()
        );
    }

    #[test]
    fn age_bounds_are_inclusive_and_drop_unknown_ages() {
        let mut players = [
            player(1, "Young", "One", 100, Some(150), &["DC"]),
            player(2, "Old", "Two", 100, Some(150), &["DC"]),
            player(3, "Unknown", "Two", 100, Some(150), &["DC"]),
        ];
        players[0].row.age = Some(18);
        players[1].row.age = Some(32);
        players[2].row.age = None;
        let filter = PlayerFilter::parse(FilterFields {
            age_min: "18",
            age_max: "32",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0, 1]);
        let filter = PlayerFilter::parse(FilterFields {
            age_min: "19",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [1]);
        // An age bound cannot be met by a row that has no age.
        let filter = PlayerFilter::parse(FilterFields {
            age_max: "99",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0, 1]);
        assert!(
            PlayerFilter::parse(FilterFields {
                age_min: "40",
                age_max: "30",
                ..fields("", "", "")
            })
            .unwrap_err()
            .contains("above its maximum")
        );
    }

    #[test]
    fn wage_and_value_max_keep_their_bound_and_drop_unknowns() {
        let mut players = [
            player(1, "Cheap", "One", 100, Some(150), &["DC"]),
            player(2, "Dear", "Two", 100, Some(150), &["DC"]),
            player(3, "Unknown", "Two", 100, Some(150), &["DC"]),
        ];
        players[0].row.wage = Some(2_000);
        players[1].row.wage = Some(20_000);
        players[0].row.transfer_value = Some(500_000);
        players[1].row.transfer_value = Some(50_000_000);
        let filter = PlayerFilter::parse(FilterFields {
            wage_max: "2000",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0]);
        let filter = PlayerFilter::parse(FilterFields {
            value_max: "500000",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0]);
        let filter = PlayerFilter::parse(FilterFields {
            wage_max: "99999999",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0, 1]);
        assert!(
            PlayerFilter::parse(FilterFields {
                wage_max: "a lot",
                ..fields("", "", "")
            })
            .is_err()
        );
    }

    #[test]
    fn contract_before_keeps_dates_on_or_before_the_cut_off() {
        let mut players = [
            player(1, "Soon", "One", 100, Some(150), &["DC"]),
            player(2, "Later", "Two", 100, Some(150), &["DC"]),
            player(3, "Free", "Two", 100, Some(150), &["DC"]),
        ];
        players[0].row.contract_end = Some(String::from("2028-06-30"));
        players[1].row.contract_end = Some(String::from("2030-06-30"));
        let filter = PlayerFilter::parse(FilterFields {
            contract_before: "2028-06-30",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0]);
        // A row with no contract date is not "before" any date.
        let filter = PlayerFilter::parse(FilterFields {
            contract_before: "2031-01-01",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0, 1]);
        for bad in ["30-06-2028", "2028-13-01", "2028-06-32", "soon"] {
            assert!(
                PlayerFilter::parse(FilterFields {
                    contract_before: bad,
                    ..fields("", "", "")
                })
                .is_err(),
                "{bad} should be refused"
            );
        }
    }

    #[test]
    fn my_club_keeps_only_the_managers_club_and_needs_a_known_uid() {
        let mut players = [
            player(1, "Mine", "One", 100, Some(150), &["DC"]),
            player(2, "Other", "Two", 100, Some(150), &["DC"]),
        ];
        players[0].row.club_uid = Some(7);
        players[1].row.club_uid = Some(8);
        let filter = PlayerFilter::parse(FilterFields {
            my_club: true,
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, Some(7)), [0]);
        // Without a club identity, My club cannot match anything; it must not show every row.
        assert!(filter.apply(&players, None, None).is_empty());
        let filter = PlayerFilter::parse(fields("", "", "")).unwrap();
        assert_eq!(filter.apply(&players, None, Some(7)), [0, 1]);
    }

    #[test]
    fn familiarity_narrows_a_position_filter_only() {
        let mut natural = row(1, "Natural", "One", 100, Some(150), &["DC", "DM"]);
        natural.position_ratings = vec![(String::from("DC"), 18), (String::from("DM"), 12)];
        let mut accomplished = row(2, "Accomplished", "Two", 100, Some(150), &["DC"]);
        accomplished.position_ratings = vec![(String::from("DC"), 14)];
        let players = [PlayerView::new(natural), PlayerView::new(accomplished)];
        let filter = PlayerFilter::parse(FilterFields {
            position: "dc",
            familiarity_min: "15",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0]);
        let filter = PlayerFilter::parse(FilterFields {
            position: "dm",
            familiarity_min: "12",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0]);
        // On its own, a familiarity bound asks nothing.
        let filter = PlayerFilter::parse(FilterFields {
            familiarity_min: "20",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None, None), [0, 1]);
        for bad in ["0", "21", "high"] {
            assert!(
                PlayerFilter::parse(FilterFields {
                    familiarity_min: bad,
                    ..fields("", "", "")
                })
                .is_err(),
                "{bad} should be refused"
            );
        }
    }

    #[test]
    fn csv_fields_neutralise_spreadsheet_formula_leads() {
        for first in ['=', '+', '-', '@', '\t'] {
            assert_eq!(csv_field(&format!("{first}42")), format!("'{first}42"));
        }
        assert_eq!(csv_field("\r42"), "\"'\r42\"");
        assert_eq!(csv_field("=SUM(1,2)"), "\"'=SUM(1,2)\"");
    }

    #[test]
    fn csv_fields_quote_only_what_needs_it() {
        assert_eq!(csv_field("FC Porto"), "FC Porto");
        assert_eq!(csv_field("A, B"), "\"A, B\"");
        assert_eq!(csv_field("He said \"hi\""), "\"He said \"\"hi\"\"\"");
        assert_eq!(csv_field("two\nlines"), "\"two\nlines\"");
        let line = csv_line(&PlayerRow {
            club_uid: None,
            unique_id: None,
            uid: 7,
            name: String::from("Silva, João"),
            club: Some(String::from("Be Quick '28")),
            club_gender: None,
            nation_id: None,
            age: None,
            current_ability: 120,
            potential_ability: Some(160),
            wage: None,
            contract_end: None,
            transfer_value: None,
            positions: vec![String::from("DC"), String::from("DM")],
            position_ratings: Vec::new(),
        });
        assert_eq!(line, "7,\"Silva, João\",Be Quick '28,DC|DM,,120,160");
    }

    #[test]
    fn slugs_stay_readable_and_lose_unusual_characters() {
        assert_eq!(slug("Miguel Paulo - Benfica"), "miguel-paulo-benfica");
        assert_eq!(slug("  ***  "), "save");
        assert_eq!(slug("Ação 2026"), "a-o-2026");
    }

    #[test]
    fn club_gender_filter_hides_opposite_gender_clubs_and_keeps_free_agents() {
        let mut man = row(1, "João", "Benfica", 150, Some(165), &["MC"]);
        man.club_gender = Some(0);
        let mut woman = row(2, "Kika", "Benfica Women", 150, Some(165), &["AMC"]);
        woman.club_gender = Some(1);
        let free_agent = row(3, "Sem Clube", "", 120, Some(130), &["ST"]);
        let players = vec![
            PlayerView::new(man),
            PlayerView::new(woman),
            PlayerView::new(free_agent),
        ];

        let men_only = PlayerFilter {
            club_gender: Some(0),
            ..PlayerFilter::default()
        };
        assert_eq!(men_only.apply(&players, None, None), vec![0, 2]);

        let women_only = PlayerFilter {
            club_gender: Some(1),
            ..PlayerFilter::default()
        };
        assert_eq!(women_only.apply(&players, None, None), vec![1, 2]);

        let all = PlayerFilter::default();
        assert_eq!(all.apply(&players, None, None), vec![0, 1, 2]);
    }
}
