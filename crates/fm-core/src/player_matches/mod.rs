//! Player match statistics retained by the save in per-player histories.

use std::collections::HashMap;
use std::time::Instant;

use crate::ReadSession;
use crate::clubs::ClubIndex;
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::json::{self, JsonObject};
use crate::layouts::{MatchRecordLayout, fm26, fm27};
use crate::players::Player;
use crate::tables::TableRead;

mod cache;
mod records;

use records::{Match, Performance};

pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let info = session.info;
    let layout = match info.game.as_str() {
        "FM26" => &fm26::MATCH_RECORDS,
        "FM27" => &fm27::MATCH_RECORDS,
        game => {
            return Err(Error::Corrupt(format!(
                "{game} has no player match statistics layout"
            )));
        }
    };
    let started = Instant::now();
    let index = session.player_index()?;
    let bytes = &session.game_db()?.bytes;
    let mut histories = records::locate(bytes, &index.records.record_offsets, index.clock, layout)?;
    let players_with_history = histories.len();
    let positions: HashMap<u16, String> = layout
        .position_bits
        .iter()
        .map(|&(bit, label)| (1u16 << bit, label.to_ascii_lowercase()))
        .collect();
    let mut rows = Vec::new();
    if players_with_history != 0 {
        let clubs = &session.clubs()?.index;
        session.visit_players(|position, player, _| {
            if let Some(matches) = histories.remove(&position) {
                rows.extend(
                    matches
                        .iter()
                        .map(|record| write_match(record, player, clubs, layout, &positions)),
                );
            }
            Ok(())
        })?;
    }
    Ok(TableRead {
        summary: format!(
            "{} match statistics rows from {} player histories in {:.1} ms",
            rows.len(),
            players_with_history,
            started.elapsed().as_secs_f64() * 1000.0,
        ),
        rows,
    })
}

fn write_match(
    record: &Match,
    player: &Player,
    clubs: &ClubIndex,
    layout: &MatchRecordLayout,
    positions: &HashMap<u16, String>,
) -> String {
    let mut json = String::with_capacity(512);
    json::object(&mut json, |out| {
        let team = clubs.team_to_club.get(&record.opponent);
        let club = team.and_then(|(uid, _)| clubs.club(*uid));
        out.number("player_uid", u64::from(player.uid));
        out.optional_text("player_name", player.name.as_deref());
        out.optional_date("date", Some(record.date));
        out.number("competition_id", u64::from(record.competition));
        out.number("opponent_team_id", u64::from(record.opponent));
        out.optional_number("opponent_club_uid", team.map(|(uid, _)| u64::from(*uid)));
        out.optional_text("opponent_club_name", club.map(|club| club.name.as_str()));
        out.optional_text(
            "opponent_club_short_name",
            club.map(|club| club.short_name.as_str()),
        );
        out.optional_number("opponent_team_slot", team.map(|(_, slot)| u64::from(*slot)));
        out.boolean("has_stats", record.stats.is_some());
        write_stats(out, record.stats.as_ref(), layout, positions);
        out.object("unknown", |out| {
            out.number("tag", u64::from(record.tag));
            out.optional_number(
                "role_code",
                record.stats.as_ref().map(|stats| u64::from(stats.role)),
            );
            out.optional_number(
                "rating_raw",
                record
                    .stats
                    .as_ref()
                    .filter(|stats| stats.rating == 0)
                    .map(|_| 0),
            );
        });
    });
    json
}

fn write_stats(
    out: &mut JsonObject<'_>,
    stats: Option<&Performance>,
    layout: &MatchRecordLayout,
    positions: &HashMap<u16, String>,
) {
    let mask = stats.map(|stats| stats.position);
    let label = mask.map(|mask| positions.get(&mask).map_or("unknown", String::as_str));
    out.optional_text("position", label);
    out.optional_number("position_code", mask.map(u64::from));
    out.optional_number("minutes", stats.map(|stats| u64::from(stats.minutes)));
    out.optional_number(
        "left_at_minute",
        stats
            .filter(|stats| stats.left_at != 0)
            .map(|stats| u64::from(stats.left_at)),
    );
    out.optional_number("goals", stats.map(|stats| u64::from(stats.goals)));
    out.optional_number("assists", stats.map(|stats| u64::from(stats.assists)));
    if let Some(stats) = stats.filter(|stats| stats.rating != 0) {
        out.ratio("rating", i64::from(stats.rating), layout.rating_scale);
    } else {
        out.null("rating");
    }
    out.optional_number(
        "passes_attempted",
        stats.map(|stats| u64::from(stats.passes_attempted)),
    );
    out.optional_number(
        "passes_completed",
        stats.map(|stats| u64::from(stats.passes_completed)),
    );
    let valid = stats.is_some_and(|stats| {
        i64::from(stats.minutes) <= layout.maximum_minutes
            && i64::from(stats.rating) <= layout.maximum_rating
            && i64::from(stats.goals) <= layout.maximum_goals
    });
    out.boolean("stats_in_range", valid);
}
