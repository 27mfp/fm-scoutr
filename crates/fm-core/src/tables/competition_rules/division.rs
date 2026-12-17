//! Conservative, in-season membership. A standings table on its own can also be
//! a cup group or an old season; a fixture on its own need not be a league game.

use std::collections::{HashMap, HashSet};

use super::{LinkedRules, linked_rules};
use crate::fixtures::Fixture;
use crate::{Date, ReadSession, Result};

/// First-team club UIDs for an editor database ID, only when one division's
/// rules span the save date and its members agree with that season's calendar.
/// None means unsupported, not an empty league. In particular, closed leagues
/// lack the positive promotion/relegation signal used to exclude cup groups.
pub fn current_division_clubs(
    session: &ReadSession<'_>,
    database_id: u32,
) -> Result<Option<HashSet<u32>>> {
    let Some(today) = session.info.game_date else {
        return Ok(None);
    };
    // This index already rejects conflicts in both directions. Never compare a
    // calendar's save-local competition ID directly with an editor ID.
    let ids = crate::competitions::resolved_database_ids(session, session.stages()?)?;
    let Some(competition) = ids
        .into_iter()
        .find_map(|(id, db)| (db == Some(database_id)).then_some(id))
    else {
        return Ok(None);
    };
    let rules = linked_rules(session)?;
    Ok(members(
        &rules,
        &session.calendar()?.table.fixtures,
        competition,
        today,
    ))
}

fn members(
    rules: &[LinkedRules<'_>],
    fixtures: &[Fixture],
    competition: u32,
    today: Date,
) -> Option<HashSet<u32>> {
    let mut active = rules.iter().filter_map(|row| {
        if row.competition != Some(competition) {
            return None;
        }
        let dates = row.block.rounds.iter().map(|round| round.date);
        let first = dates.clone().min()?;
        let last = dates.max()?;
        (first < last && (first..=last).contains(&today)).then_some((row, first, last))
    });
    let (row, first, last) = active.next()?;
    let next_season = Date {
        year: first.year.saturating_add(1),
        ..first
    };
    if active.next().is_some() || last >= next_season {
        return None;
    }
    let [up, _, _, down] = row.block.promotion?;
    if !(1..row.teams.len()).contains(&(usize::from(up) + usize::from(down))) {
        return None;
    }

    // Calendar voting can name a table even with incomplete coverage. Require
    // every team in that exact block to appear in an in-season league fixture,
    // with an unambiguous owner/slot. A reserve side cannot qualify its parent.
    let mut seen = HashMap::new();
    for game in fixtures.iter().filter(|game| {
        game.competition_id == Some(competition)
            && game.round.is_none()
            && game.date.is_some_and(|date| (first..=last).contains(&date))
    }) {
        if game.season_start_year != Some(first.year)
            || game.home_team_id == game.away_team_id
            || game.home_club_uid == game.away_club_uid
        {
            return None;
        }
        for (team, owner) in [
            (
                game.home_team_id,
                (game.home_club_uid?, game.home_team_slot?),
            ),
            (
                game.away_team_id,
                (game.away_club_uid?, game.away_team_slot?),
            ),
        ] {
            if row.teams.binary_search(&team).is_err()
                || seen.insert(team, owner).is_some_and(|old| old != owner)
            {
                return None;
            }
        }
    }
    if seen.len() != row.teams.len() || seen.values().collect::<HashSet<_>>().len() != seen.len() {
        return None;
    }
    let clubs: HashSet<_> = seen
        .values()
        .filter_map(|&(uid, slot)| (slot == 0).then_some(uid))
        .collect();
    (!clubs.is_empty()).then_some(clubs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::competition_rules::{Round, RulesBlock};

    fn day(year: u16, month: u8) -> Date {
        Date {
            year,
            month,
            day: 1,
        }
    }

    fn rules() -> RulesBlock {
        let round = |number, date| Round {
            number,
            date,
            match_count: 1,
            kind: 1,
            b5: 0,
        };
        RulesBlock {
            span_offset: 10,
            promotion: Some([0, 0, 0, 1]),
            tie_breaks: vec![],
            prize_money: vec![],
            rounds: vec![round(1, day(2026, 8)), round(2, day(2027, 5))],
        }
    }

    fn linked(block: &RulesBlock) -> LinkedRules<'_> {
        LinkedRules {
            block,
            competition: Some(33),
            teams: vec![1, 2],
        }
    }

    fn fixture() -> Fixture {
        let mut game = Fixture::for_home_ground(Some(41), None, 0);
        game.competition_id = Some(33);
        game.date = Some(day(2027, 2));
        game.away_club_uid = Some(42);
        game.away_team_slot = Some(0);
        game
    }

    #[test]
    fn current_division_uses_club_uids_and_never_promotes_a_reserve_side() {
        let block = rules();
        let rows = [linked(&block)];
        let mut game = fixture();
        let today = day(2027, 1);
        assert_eq!(
            members(&rows, &[game.clone()], 33, today),
            Some(HashSet::from([41, 42]))
        );
        game.away_team_slot = Some(1);
        assert_eq!(
            members(&rows, &[game], 33, today),
            Some(HashSet::from([41]))
        );
    }

    #[test]
    fn a_cup_closed_league_or_unverified_date_is_not_a_division() {
        let mut block = rules();
        let games = [fixture()];
        let today = day(2027, 1);
        for date in [day(2026, 7), day(2027, 6), day(2028, 1)] {
            assert!(members(&[linked(&block)], &games, 33, date).is_none());
        }
        assert!(members(&[linked(&block), linked(&block)], &games, 33, today).is_none());
        block.rounds[1].date = day(2027, 9);
        assert!(members(&[linked(&block)], &games, 33, today).is_none());
        block.rounds[1].date = day(2027, 5);
        for places in [None, Some([0, 1, 0, 0]), Some([255; 4])] {
            block.promotion = places;
            assert!(members(&[linked(&block)], &games, 33, today).is_none());
        }
    }

    #[test]
    fn a_partial_mismatched_or_historical_calendar_cannot_confirm_membership() {
        let block = rules();
        let rows = [linked(&block)];
        let today = day(2027, 1);
        for game in [
            Fixture {
                season_start_year: Some(2025),
                ..fixture()
            },
            Fixture {
                date: Some(day(2026, 4)),
                ..fixture()
            },
            Fixture {
                competition_id: Some(44),
                ..fixture()
            },
            Fixture {
                round: Some((1, "Final")),
                ..fixture()
            },
            Fixture {
                away_team_id: 3,
                ..fixture()
            },
            Fixture {
                away_club_uid: Some(41),
                ..fixture()
            },
            Fixture {
                away_club_uid: None,
                ..fixture()
            },
        ] {
            assert!(members(&rows, &[game], 33, today).is_none());
        }
        let mut collision = linked(&block);
        collision.teams.push(3);
        let same_owner = Fixture {
            away_team_id: 3,
            ..fixture()
        };
        assert!(members(&[collision], &[fixture(), same_owner], 33, today).is_none());
        let conflict = Fixture {
            home_club_uid: Some(99),
            ..fixture()
        };
        assert!(members(&rows, &[fixture(), conflict], 33, today).is_none());
    }
}
