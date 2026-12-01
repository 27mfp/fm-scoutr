//! JSON export of a league table group: standings, splits and matches.

use crate::clubs::{Club, ClubIndex};
use crate::json::{self, JsonObject};
use crate::layouts::LeagueTableLayout;

use super::blocks::{Block, Row};
use super::groups::Group;

pub(super) fn write_group(
    group: &Group<'_>,
    clubs: &ClubIndex,
    layout: &LeagueTableLayout,
) -> String {
    let mut json = String::with_capacity(4096);
    json::object(&mut json, |out| {
        out.optional_number("competition_id", group.competition_id.map(u64::from));
        out.null("competition_name");
        out.number("club_count", group.members.len() as u64);
        out.array(
            "rows",
            group.members.iter().enumerate(),
            |json, (index, block)| {
                write_standing(json, index + 1, block, clubs, layout);
            },
        );
    });
    json
}

fn write_standing(
    json: &mut String,
    position: usize,
    block: &Block,
    clubs: &ClubIndex,
    layout: &LeagueTableLayout,
) {
    let content = &block.content;
    let team = resolve_club(content.team_id, clubs, layout);
    json::object(json, |out| {
        out.number("position", position as u64);
        out.number("team_id", u64::from(content.team_id));
        write_club(out, team);
        out.optional_number("team_slot", team.map(|(_, slot, _)| u64::from(slot)));
        let [total, home, away, first, second] = content.aggregates;
        write_split(out, total);
        for (key, split) in [
            ("home", home),
            ("away", away),
            ("first_half", first),
            ("second_half", second),
        ] {
            out.object(key, |out| write_split(out, split));
        }
        out.optional_number("rounds_per_venue", content.rounds_per_venue.map(u64::from));
        out.array(
            "matches",
            content.matches.iter().enumerate(),
            |json, (slot, row)| {
                write_match(json, slot, row, clubs, layout);
            },
        );
        out.object("unknown", |out| {
            for (index, &value) in block.head.iter().enumerate() {
                out.number(&format!("head_minus_19_{index:02}"), u64::from(value));
            }
        });
    });
}

fn write_split(out: &mut JsonObject<'_>, row: Row) {
    out.number("played", u64::from(row.played));
    out.number("won", u64::from(row.won));
    out.number("drawn", u64::from(row.drawn));
    out.number("lost", u64::from(row.lost));
    out.number("goals_for", u64::from(row.goals_for));
    out.number("goals_against", u64::from(row.goals_against));
    out.optional_signed("points", Some(i64::from(row.points)));
}

fn write_match(
    json: &mut String,
    slot: usize,
    row: &Row,
    clubs: &ClubIndex,
    layout: &LeagueTableLayout,
) {
    let outcome = single_match(row, layout);
    let opponent = outcome.map(|_| row.key);
    let club = opponent.and_then(|id| resolve_club(id, clubs, layout));
    let name = club.and_then(|(_, _, club)| club);
    json::object(json, |out| {
        out.number("slot", slot as u64);
        out.optional_text(
            "home_or_away",
            layout.home_slot_parity.map(|parity| {
                if (slot % 2) as i64 == parity {
                    "home"
                } else {
                    "away"
                }
            }),
        );
        out.optional_number("opponent_team_id", opponent.map(u64::from));
        out.optional_number("opponent_club_uid", club.map(|(uid, _, _)| u64::from(uid)));
        out.optional_text("opponent_club_name", name.map(|club| club.name.as_str()));
        out.optional_text(
            "opponent_club_short_name",
            name.map(|club| club.short_name.as_str()),
        );
        out.optional_number("goals_for", outcome.map(|_| u64::from(row.goals_for)));
        out.optional_number(
            "goals_against",
            outcome.map(|_| u64::from(row.goals_against)),
        );
        out.optional_text("outcome", outcome);
        out.optional_signed("points", outcome.map(|_| i64::from(row.points)));
    });
}

fn single_match(row: &Row, layout: &LeagueTableLayout) -> Option<&'static str> {
    if row.key == layout.unplayed_key as u32
        || row.played != 1
        || u16::from(row.won) + u16::from(row.drawn) + u16::from(row.lost) != 1
        || i64::from(row.goals_for.max(row.goals_against)) > layout.match_goals_maximum
    {
        return None;
    }
    match (row.won, row.drawn, row.lost) {
        (1, 0, 0) if row.goals_for > row.goals_against => Some("win"),
        (0, 1, 0) if row.goals_for == row.goals_against => Some("draw"),
        (0, 0, 1) if row.goals_for < row.goals_against => Some("loss"),
        _ => None,
    }
}

type ClubFields<'a> = (u32, u32, Option<&'a Club>);

fn resolve_club<'a>(
    team_id: u32,
    clubs: &'a ClubIndex,
    layout: &LeagueTableLayout,
) -> Option<ClubFields<'a>> {
    let (low, high) = layout.team_id_range;
    if !(low..=high).contains(&i64::from(team_id)) {
        return None;
    }
    let &(uid, slot) = clubs.team_to_club.get(&team_id)?;
    Some((uid, slot, clubs.club(uid)))
}

fn write_club(out: &mut JsonObject<'_>, team: Option<ClubFields<'_>>) {
    let club = team.and_then(|(_, _, club)| club);
    out.optional_number("club_uid", team.map(|(uid, _, _)| u64::from(uid)));
    out.optional_text("club_name", club.map(|club| club.name.as_str()));
    out.optional_text("club_short_name", club.map(|club| club.short_name.as_str()));
}
