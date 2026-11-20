//! Injury history, expected returns, and the save's localized names for injury types.

use std::collections::HashMap;
use std::time::Instant;

use crate::clubs::ClubIndex;
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::json::{self, JsonObject};
use crate::layouts::{fm26, fm27};
use crate::tables::TableRead;
use crate::ReadSession;

mod section;
mod types;

use section::{Injury, Row};
pub use types::read_table as read_types;

pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let info = session.info;
    let container = session.container;
    let layout = match info.game.as_str() {
        "FM26" => &fm26::INJURY_MANAGER,
        "FM27" => &fm27::INJURY_MANAGER,
        game => {
            return Err(Error::Corrupt(format!(
                "{game} has no injury manager layout"
            )));
        }
    };
    let started = Instant::now();
    let types = types::read(container, info)?;
    let type_names: HashMap<_, _> = types
        .iter()
        .map(|kind| (kind.id, kind.name.as_str()))
        .collect();
    let section = container.section("injury_manager")?;
    let injuries = section::read(&section, layout)?;
    let clubs = &session.clubs()?.index;
    let mut players = HashMap::with_capacity(session.player_index()?.records.pindexes.len());
    session.visit_players(|_, player, window| {
        players.insert(window.pindex, (player.uid, player.name.clone()));
        Ok(())
    })?;

    let rows = injuries
        .iter()
        .map(|row| {
            let player = row
                .selector
                .checked_sub(1)
                .and_then(|pindex| players.get(&pindex));
            let mut json = String::with_capacity(384);
            json::object(&mut json, |out| {
                write_row(out, row, player, clubs, &type_names)
            });
            json
        })
        .collect::<Vec<_>>();
    Ok(TableRead {
        summary: format!(
            "{} injury rows in {:.1} ms",
            rows.len(),
            started.elapsed().as_secs_f64() * 1000.0
        ),
        rows,
    })
}

fn write_row(
    out: &mut JsonObject<'_>,
    row: &Row,
    player: Option<&(u32, Option<String>)>,
    clubs: &ClubIndex,
    types: &HashMap<u16, &str>,
) {
    let (kind, team, type_id, cause, severity, codes) = match row.injury {
        Injury::History {
            team_id,
            cause,
            severity,
        } => ("history", team_id, None, Some(cause), Some(severity), None),
        Injury::Typed { type_id, r11, r12 } => {
            ("typed", None, Some(type_id), None, None, Some((r11, r12)))
        }
    };
    let club = team.and_then(|team| {
        clubs
            .affiliate_team_to_club
            .get(&team)
            .or_else(|| clubs.team_to_club.get(&team))
    });
    out.text("kind", kind);
    out.optional_number("player_uid", player.map(|(uid, _)| u64::from(*uid)));
    out.optional_text("player_name", player.and_then(|(_, name)| name.as_deref()));
    out.optional_date("date", row.date);
    out.optional_number("team_id", team.map(u64::from));
    out.optional_number("club_uid", club.map(|(uid, _)| u64::from(*uid)));
    out.optional_text(
        "club_name",
        club.and_then(|(uid, _)| clubs.club(*uid))
            .map(|club| club.name.as_str()),
    );
    out.optional_number("team_slot", club.map(|(_, slot)| u64::from(*slot)));
    out.optional_number("type_id", type_id.map(u64::from));
    out.optional_text("type_name", type_id.and_then(|id| types.get(&id).copied()));
    out.optional_text("cause", cause.map(cause_label));
    out.optional_number("cause_code", cause.map(u64::from));
    out.optional_text("severity", severity.map(severity_label));
    out.optional_number("severity_code", severity.map(u64::from));
    out.object("unknown", |out| {
        out.number("r0", u64::from(row.lead));
        out.optional_number("r11", codes.map(|(r11, _)| u64::from(r11)));
        out.optional_number("r12", codes.map(|(_, r12)| u64::from(r12)));
        out.number("hi7_date", u64::from(row.time_slot));
    });
}

fn cause_label(code: u8) -> &'static str {
    match code {
        0 => "in_training",
        1 => "in_match",
        _ => "unknown",
    }
}

fn severity_label(code: u8) -> &'static str {
    match code {
        0 => "slight",
        1 => "minor",
        2 => "moderate",
        3 => "major",
        _ => "unknown",
    }
}
