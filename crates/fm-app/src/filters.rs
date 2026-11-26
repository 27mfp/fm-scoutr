//! Filtering the player rows and writing them out as CSV.
//!
//! The catalog answers the name search with its FTS5 index; the club, position and ability
//! bounds are applied here, over rows already decoded, so each keystroke costs one FTS query
//! and one pass over the rows instead of another catalog round trip. None of this touches the
//! reader or the store's schema, and none of it needs a window, so the rules are unit-tested.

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
}

impl PlayerView {
    pub fn new(row: PlayerRow) -> Self {
        let club_key = fold(row.club.as_deref().unwrap_or(""));
        let position_keys = row
            .positions
            .iter()
            .map(|position| fold(position))
            .collect();
        Self {
            row,
            club_key,
            position_keys,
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
}

impl PlayerFilter {
    /// Read the bounds, refusing text that is not a number and a range that runs backwards.
    pub fn parse(fields: FilterFields<'_>) -> Result<Self, String> {
        let ca_min = bound(fields.ca_min, "CA minimum")?;
        let ca_max = bound(fields.ca_max, "CA maximum")?;
        let pa_min = bound(fields.pa_min, "PA minimum")?;
        let pa_max = bound(fields.pa_max, "PA maximum")?;
        check_range(ca_min, ca_max, "CA")?;
        check_range(pa_min, pa_max, "PA")?;
        Ok(Self {
            search: fields.search.trim().to_owned(),
            club: fields.club.trim().to_owned(),
            position: fields.position.trim().to_owned(),
            ca_min,
            ca_max,
            pa_min,
            pa_max,
        })
    }

    /// Indices into `players` of the rows the filter keeps, in table order.
    ///
    /// `matched` is the FTS5 answer for [`PlayerFilter::search`]; `Some(empty)` is a search
    /// that matched no player, which must show no rows rather than every row.
    pub fn apply(&self, players: &[PlayerView], matched: Option<&HashSet<i64>>) -> Vec<u32> {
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
            if !position.is_empty()
                && !player
                    .position_keys
                    .iter()
                    .any(|key| key.starts_with(&position))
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

    fn player(
        uid: i64,
        name: &str,
        club: &str,
        ca: i64,
        pa: Option<i64>,
        positions: &[&str],
    ) -> PlayerView {
        PlayerView::new(PlayerRow {
            unique_id: None,
            uid,
            name: name.into(),
            club_uid: None,
            club: if club.is_empty() {
                None
            } else {
                Some(club.into())
            },
            age: Some(24),
            current_ability: ca,
            potential_ability: pa,
            positions: positions
                .iter()
                .map(|position| (*position).to_owned())
                .collect(),
        })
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
        assert_eq!(filter.apply(&players, None), [0]);
        let filter = PlayerFilter::parse(fields("", "", "st")).unwrap();
        assert_eq!(filter.apply(&players, None), [0]);
        let filter = PlayerFilter::parse(fields("", "", "am")).unwrap();
        assert_eq!(filter.apply(&players, None), [1]);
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
        assert_eq!(filter.apply(&players, None), [0, 1]);
        let filter = PlayerFilter::parse(FilterFields {
            ca_max: "120",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None), [0]);
        // A PA bound drops the player whose potential is an unknown range.
        let filter = PlayerFilter::parse(FilterFields {
            pa_min: "1",
            ..fields("", "", "")
        })
        .unwrap();
        assert_eq!(filter.apply(&players, None), [0]);
    }

    #[test]
    fn a_name_search_matches_only_the_fts_answer() {
        let players = [
            player(1, "Toni", "One", 100, Some(150), &["DC"]),
            player(2, "Paul", "Two", 100, Some(150), &["DC"]),
        ];
        let matched = HashSet::from([2]);
        let filter = PlayerFilter::parse(fields("paul", "", "")).unwrap();
        assert_eq!(filter.apply(&players, Some(&matched)), [1]);
        // An FTS answer with no players must not fall back to every row.
        assert!(filter.apply(&players, Some(&HashSet::new())).is_empty());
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
            age: None,
            current_ability: 120,
            potential_ability: Some(160),
            positions: vec![String::from("DC"), String::from("DM")],
        });
        assert_eq!(line, "7,\"Silva, João\",Be Quick '28,DC|DM,,120,160");
    }

    #[test]
    fn slugs_stay_readable_and_lose_unusual_characters() {
        assert_eq!(slug("Miguel Paulo - Benfica"), "miguel-paulo-benfica");
        assert_eq!(slug("  ***  "), "save");
        assert_eq!(slug("Ação 2026"), "a-o-2026");
    }
}
