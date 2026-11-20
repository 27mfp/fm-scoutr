//! Decode statistics shared by current and archived season lines.

use crate::bytes::{byte_at, i16_at, u16_at};
use crate::clubs::ClubIndex;
use crate::json::{self, JsonObject};
use crate::layouts::SeasonStatsLayout;
use crate::players::Player;

use super::rates::Rates;

pub(super) struct SeasonPlayer {
    pub uid: u32,
    pub name: Option<String>,
    pub team_id: Option<u32>,
    pub goalkeeper: bool,
}

impl From<&Player> for SeasonPlayer {
    fn from(player: &Player) -> Self {
        Self {
            uid: player.uid,
            name: player.name.clone(),
            team_id: player.team_id,
            goalkeeper: player.natural_positions.contains(&"GK"),
        }
    }
}

#[derive(Clone, Copy)]
enum ReadMetric {
    Byte,
    Word,
    SignedWord,
}

pub(super) struct Metric {
    pub name: &'static str,
    pub reader: Option<MetricReader>,
}

#[derive(Clone, Copy)]
pub(super) struct MetricReader {
    at: i64,
    kind: ReadMetric,
    unit: i64,
}

impl MetricReader {
    fn raw(self, line: &[u8]) -> i64 {
        match self.kind {
            ReadMetric::Byte => byte_at(line, self.at).map(i64::from),
            ReadMetric::Word => u16_at(line, self.at).map(i64::from),
            ReadMetric::SignedWord => i16_at(line, self.at).map(i64::from),
        }
        .expect("a validated line holds every registered metric")
    }

    pub fn read(self, line: &[u8]) -> f64 {
        self.raw(line) as f64 / self.unit as f64
    }
}

pub(super) struct ArchiveTag {
    pub season_year: u16,
    pub competition_reference: u16,
}

pub(super) struct LineWriter<'a> {
    layout: &'a SeasonStatsLayout,
    clubs: &'a ClubIndex,
    outfield: Role,
    goalkeepers: Role,
}

/// One written line, with the club its `club_uid` reports.
pub(super) struct WrittenRow {
    pub json: String,
    pub club_uid: Option<u32>,
}

struct Role {
    metrics: Vec<Metric>,
    rates: Rates,
    minutes: Option<MetricReader>,
}

impl Role {
    fn new(layout: &SeasonStatsLayout, goalkeeper: bool) -> Self {
        let metrics = metrics(layout, goalkeeper);
        let rates = Rates::new(&metrics);
        let minutes = metrics
            .iter()
            .find(|metric| metric.name == "minutes")
            .and_then(|metric| metric.reader);
        Self {
            metrics,
            rates,
            minutes,
        }
    }
}

impl<'a> LineWriter<'a> {
    pub fn new(layout: &'a SeasonStatsLayout, clubs: &'a ClubIndex) -> Self {
        Self {
            layout,
            clubs,
            outfield: Role::new(layout, false),
            goalkeepers: Role::new(layout, true),
        }
    }

    pub fn row(
        &self,
        player: &SeasonPlayer,
        team_id: Option<u32>,
        kind: &str,
        line: &[u8],
        archive: Option<ArchiveTag>,
    ) -> WrittenRow {
        let team = team_id.and_then(|id| self.clubs.team_to_club.get(&id));
        let mut json = String::with_capacity(1024);
        json::object(&mut json, |out| {
            let club = team.and_then(|(uid, _)| self.clubs.club(*uid));
            out.number("player_uid", u64::from(player.uid));
            out.optional_text("player_name", player.name.as_deref());
            out.text("kind", kind);
            out.optional_number("team_id", team_id.map(u64::from));
            out.optional_number("club_uid", team.map(|(uid, _)| u64::from(*uid)));
            out.optional_text("club_name", club.map(|club| club.name.as_str()));
            out.optional_text("club_short_name", club.map(|club| club.short_name.as_str()));
            out.optional_number("team_slot", team.map(|(_, slot)| u64::from(*slot)));
            self.write_metrics(out, line, player.goalkeeper);
            if let Some(archive) = archive {
                out.number("season_year", u64::from(archive.season_year));
                out.number(
                    "competition_reference",
                    u64::from(archive.competition_reference),
                );
            }
        });
        WrittenRow {
            json,
            club_uid: team.map(|(uid, _)| *uid),
        }
    }

    /// The minutes the row's JSON reports, read the way that JSON reads them; None where the
    /// JSON writes `null`.
    pub fn minutes(&self, line: &[u8], goalkeeper: bool) -> Option<i64> {
        self.role(goalkeeper).minutes.map(|reader| reader.raw(line))
    }

    fn role(&self, goalkeeper: bool) -> &Role {
        if goalkeeper {
            &self.goalkeepers
        } else {
            &self.outfield
        }
    }

    fn write_metrics(&self, out: &mut JsonObject<'_>, line: &[u8], goalkeeper: bool) {
        let role = self.role(goalkeeper);
        for metric in &role.metrics {
            if let Some(reader) = metric.reader {
                let raw = reader.raw(line);
                if reader.unit == 1 {
                    out.optional_signed(metric.name, Some(raw));
                } else {
                    out.ratio(metric.name, raw, reader.unit);
                }
            } else {
                out.null(metric.name);
            }
        }

        let rated = byte_at(line, self.layout.rated_appearances_offset).unwrap_or_default();
        if rated == 0 {
            out.null("average_rating");
        } else {
            let sum = u16_at(line, self.layout.rating_sum_offset).unwrap_or_default();
            out.ratio(
                "average_rating",
                i64::from(sum),
                i64::from(rated) * self.layout.rating_scale,
            );
        }
        role.rates.write(out, line);
    }
}

fn metrics(layout: &SeasonStatsLayout, goalkeeper: bool) -> Vec<Metric> {
    [
        (layout.fields, true),
        (layout.outfield_fields, !goalkeeper),
        (layout.goalkeeper_fields, goalkeeper),
    ]
    .into_iter()
    .flat_map(|(fields, role_matches)| {
        fields.iter().map(move |&(name, at, format, unit)| {
            let needed = role_matches && !layout.unsupported_fields.contains(&name);
            let reader = needed.then(|| {
                let kind = match format {
                    "B" => ReadMetric::Byte,
                    "H" => ReadMetric::Word,
                    "h" => ReadMetric::SignedWord,
                    _ => unreachable!("unknown format in generated season layout"),
                };
                MetricReader { at, kind, unit }
            });
            Metric { name, reader }
        })
    })
    .collect()
}
