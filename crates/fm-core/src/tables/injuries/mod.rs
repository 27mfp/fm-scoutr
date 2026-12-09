//! Injury history, expected returns, and the save's localized names for injury types.

use std::collections::HashMap;
use std::time::Instant;

use crate::ReadSession;
use crate::clubs::ClubIndex;
use crate::container::{Container, Error, Result};
use crate::info::{Date, SaveInfo};
use crate::json::{self, JsonObject};
use crate::layouts::{fm26, fm27};
use crate::tables::TableRead;

mod section;
mod types;

use section::{Injury, Row};
pub use types::read_table as read_types;

/// Parse a `YYYY-MM-DD` date string into a [`Date`].
pub fn parse_iso_date(text: &str) -> Option<Date> {
    let mut parts = text.trim().split('-');
    let year: u16 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(Date { year, month, day })
}

/// Whether a decoded `injuries` row represents an active typed injury on `in_game_date`.
///
/// Football Manager retains recently recovered `typed` rows in the save for roughly a week past
/// their expected return date, whereas `history` rows form the chronological injury log. A row is
/// active when `kind == "typed"` and its expected return date is on or after `in_game_date` (or
/// either date is absent/unparseable).
pub fn is_active_typed_row(
    kind: &str,
    return_date: Option<&str>,
    in_game_date: Option<&str>,
) -> bool {
    if kind != "typed" {
        return false;
    }
    if let (Some(today), Some(ret)) = (
        in_game_date.and_then(parse_iso_date),
        return_date.and_then(parse_iso_date),
    ) {
        return ret >= today;
    }
    true
}

pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_from(&ReadSession::with_rules(container, info, false))
}

/// Read only active typed injuries (`kind == "typed"` with expected return date `>= info.game_date`).
pub fn read_active_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_active_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    read_filtered_from(session, false)
}

pub(crate) fn read_active_from(session: &ReadSession<'_>) -> Result<TableRead> {
    read_filtered_from(session, true)
}

fn read_filtered_from(session: &ReadSession<'_>, active_only: bool) -> Result<TableRead> {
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
        .filter(|row| {
            !active_only
                || (matches!(row.injury, Injury::Typed { .. })
                    && match (info.game_date, row.date) {
                        (Some(today), Some(ret)) => ret >= today,
                        _ => true,
                    })
        })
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
    let kind_label = if active_only {
        "active injury rows"
    } else {
        "injury rows"
    };
    Ok(TableRead {
        summary: format!(
            "{} {kind_label} in {:.1} ms",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_typed_row_filters_history_and_expired_typed_injuries() {
        assert!(!is_active_typed_row(
            "history",
            Some("2026-09-20"),
            Some("2026-09-05")
        ));
        assert!(!is_active_typed_row(
            "typed",
            Some("2026-09-01"),
            Some("2026-09-05")
        ));
        assert!(is_active_typed_row(
            "typed",
            Some("2026-09-05"),
            Some("2026-09-05")
        ));
        assert!(is_active_typed_row(
            "typed",
            Some("2026-09-20"),
            Some("2026-09-05")
        ));
        assert!(is_active_typed_row("typed", None, Some("2026-09-05")));
        assert!(is_active_typed_row("typed", Some("2026-09-01"), None));
    }
}
