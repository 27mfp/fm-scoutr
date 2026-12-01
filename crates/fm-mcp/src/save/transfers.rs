//! The transfer search: players the managed club could sign, read from the save.
//!
//! The save holds every player with his positions, age, ability and transfer value, so the
//! whole search is a filtered scan — no game, reproducible (ADR 0001). The club's own players
//! are not transfer targets for themselves and are excluded.

use std::path::Path;

use crate::reply::ToolError;
use crate::save::saves::save_failed;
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
    pub limit: usize,
}

/// Run one search against one save and return the reply object.
pub fn search_json(path: &Path, search: &Search) -> Result<Value, ToolError> {
    let Search {
        position,
        name,
        max_age,
        max_fee,
        min_ability,
        domestic_only,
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

    let save = fm_core::SaveFile::open(path).map_err(save_failed)?;
    let table = fm_core::players::read_table(save.container(), save.info()).map_err(save_failed)?;
    let managed = fm_core::managed_clubs::read(save.container(), save.info())
        .ok()
        .and_then(|managed| managed.clubs.first().map(|club| club.club_uid));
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

    let mut scanned = 0usize;
    let mut own_club_players = 0usize;
    let mut other_gender = 0usize;
    let mut unknown_value = 0usize;
    let mut targets: Vec<Value> = Vec::new();
    for player in &table.players {
        scanned += 1;
        if let Some(uid) = managed
            && player.club_uid == Some(uid)
        {
            own_club_players += 1;
            continue;
        }
        if let (Some(own), Some(theirs)) = (own_gender, gender_of(player.club_uid))
            && own != theirs
        {
            other_gender += 1;
            continue;
        }
        if domestic_only
            && !own_nation.is_some_and(|nation| {
                player.nation_id == Some(nation) || player.second_nation_ids.contains(&nation)
            })
        {
            continue;
        }
        if !matches(
            name,
            player.full_name.as_deref().or(player.name.as_deref()),
            &player.natural_positions,
            player.age,
            Some(player.ability.current),
            player.transfer_value,
            &filters,
            &mut unknown_value,
        ) {
            continue;
        }
        {
            targets.push(json!({
                "uid": player.uid,
                "name": player.full_name.as_deref().or(player.name.as_deref()),
                "age": player.age,
                "positions": player.natural_positions,
                "club": player.club_name,
                "ability": Some(player.ability.current),
                "potential": Some(player.ability.potential),
                "transfer_value": player.transfer_value,
                "transfer_value_state": player.transfer_value_state,
                "wage": player.contract.as_ref().and_then(|contract| {
                    contract.selected_registration().map(|registration| registration.wage)
                }),
            }));
        }
    }

    // The strongest first, then the limit: cutting in table order would keep whichever rows the
    // save lists first, not the best.
    targets.sort_by_key(|row| std::cmp::Reverse(row["ability"].as_u64()));
    let matched_total = targets.len();
    targets.truncate(limit);

    let matched = unknown_value;
    Ok(json!({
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
        "skipped_unknown_transfer_value": matched,
        "returned": targets.len(),
        "limit": limit,
        "players": targets,
        "note": "the save holds every player's transfer value where the game states one; rows                 without one are skipped by a fee filter and counted, never guessed",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        full_name: &'static str,
        positions: &'static [&'static str],
        age: u32,
        ability: u32,
        transfer_value: Option<u32>,
    ) -> (
        Option<&'static str>,
        Option<&'static str>,
        &'static [&'static str],
        Option<u32>,
        Option<u32>,
        Option<u32>,
    ) {
        (
            None,
            Some(full_name),
            positions,
            Some(age),
            Some(ability),
            transfer_value,
        )
    }

    fn call(
        filters: &Filters,
        full_name: Option<&str>,
        positions: &[&str],
        age: Option<u32>,
        ability: Option<u32>,
        value: Option<u32>,
        unknown: &mut usize,
    ) -> bool {
        matches(
            None, full_name, positions, age, ability, value, filters, unknown,
        )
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
        let (name, full, positions, age, ability, value) =
            row("Jo Silva", &["STC", "AMC"], 24, 145, Some(8_000_000));
        assert!(call(
            &filters,
            full,
            &positions,
            age,
            ability,
            value,
            &mut unknown
        ));
        assert_eq!(unknown, 0);
    }

    #[test]
    fn each_filter_rejects_on_its_own_terms() {
        let mut unknown = 0;
        let (name, full, positions, age, ability, value) =
            row("Jo Silva", &["STC"], 24, 145, Some(8_000_000));
        assert!(!call(
            &Filters {
                position_code: Some("GK"),
                ..Default::default()
            },
            full,
            &positions,
            age,
            ability,
            value,
            &mut unknown
        ));
        assert!(!call(
            &Filters {
                max_age: Some(20),
                ..Default::default()
            },
            full,
            &positions,
            age,
            ability,
            value,
            &mut unknown
        ));
        assert!(!call(
            &Filters {
                min_ability: Some(150),
                ..Default::default()
            },
            full,
            &positions,
            age,
            ability,
            value,
            &mut unknown
        ));
        let (name, full, positions, age, ability, value) =
            row("Jo Silva", &["STC"], 24, 145, Some(20_000_000));
        assert!(!call(
            &Filters {
                max_fee: Some(10_000_000),
                ..Default::default()
            },
            full,
            &positions,
            age,
            ability,
            value,
            &mut unknown
        ));
        let (name, full, positions, age, ability, value) =
            row("Rui Costa", &["STC"], 24, 145, Some(8_000_000));
        assert!(!call(
            &Filters {
                name: Some("silva"),
                ..Default::default()
            },
            full,
            &positions,
            age,
            ability,
            value,
            &mut unknown
        ));
    }

    #[test]
    fn a_fee_filter_skips_and_counts_players_without_a_value() {
        let mut unknown = 0;
        let (name, full, positions, age, ability, value) =
            row("Sem Valor", &["STC"], 24, 145, None);
        assert!(!call(
            &Filters {
                max_fee: Some(10_000_000),
                ..Default::default()
            },
            full,
            &positions,
            age,
            ability,
            value,
            &mut unknown
        ));
        assert_eq!(unknown, 1);
        // Without a fee filter the same row matches: unknown value is only a fee problem.
        assert!(call(
            &Filters::default(),
            full,
            &positions,
            age,
            ability,
            value,
            &mut unknown
        ));
    }
}
