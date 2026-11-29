//! Rate and percentage fields derived from the stored season counts.

use crate::json::JsonObject;

use super::lines::{Metric, MetricReader};

const PERCENTAGES: &[(&str, &str, &str)] = &[
    (
        "pass_completion_percent",
        "passes_completed",
        "passes_attempted",
    ),
    (
        "cross_completion_percent",
        "crosses_completed",
        "crosses_attempted",
    ),
    (
        "open_play_cross_completion_percent",
        "open_play_crosses_completed",
        "open_play_crosses_attempted",
    ),
    (
        "headers_won_percent",
        "headers_won",
        "aerial_challenges_attempted",
    ),
    (
        "tackle_completion_percent",
        "tackles_completed",
        "tackles_attempted",
    ),
    ("shots_on_target_percent", "shots_on_target", "shots"),
    ("conversion_percent", "goals", "shots"),
];

const PER_90: &[&str] = &[
    "goals",
    "assists",
    "expected_goals",
    "non_penalty_expected_goals",
    "expected_assists",
    "expected_goals_prevented",
    "shots",
    "shots_on_target",
    "shots_outside_box",
    "passes_attempted",
    "passes_completed",
    "progressive_passes",
    "key_passes",
    "open_play_key_passes",
    "clear_cut_chances_created",
    "crosses_attempted",
    "crosses_completed",
    "open_play_crosses_attempted",
    "open_play_crosses_completed",
    "dribbles",
    "distance_km",
    "high_intensity_sprints",
    "aerial_challenges_attempted",
    "headers_won",
    "key_headers",
    "tackles_completed",
    "key_tackles",
    "interceptions",
    "possession_won",
    "possession_lost",
    "pressures_attempted",
    "pressures_completed",
    "blocks",
    "shots_blocked",
    "clearances",
    "goals_allowed",
];

pub(super) struct Rates(Vec<Rate>);

struct Rate {
    name: String,
    part: Part,
    divisor: Option<MetricReader>,
    scale: f64,
}

enum Part {
    Metric(Option<MetricReader>),
    Losses([Option<MetricReader>; 2]),
    Saves([Option<MetricReader>; 3]),
}

impl Rates {
    pub fn new(metrics: &[Metric]) -> Self {
        let reader = |name: &str| {
            metrics
                .iter()
                .find(|field| field.name == name)
                .expect("derived season statistic is registered")
                .reader
        };
        let mut rates: Vec<_> = PERCENTAGES
            .iter()
            .map(|&(name, part, whole)| Rate {
                name: name.to_owned(),
                part: Part::Metric(reader(part)),
                divisor: reader(whole),
                scale: 100.0,
            })
            .collect();
        rates.push(Rate {
            name: "save_percent".into(),
            part: Part::Saves([
                reader("saves_held"),
                reader("saves_parried"),
                reader("saves_tipped"),
            ]),
            divisor: reader("shots_on_target_faced"),
            scale: 100.0,
        });
        rates.push(Rate {
            name: "expected_goals_per_shot".into(),
            part: Part::Metric(reader("expected_goals")),
            divisor: reader("shots"),
            scale: 1.0,
        });
        let minutes = reader("minutes");
        rates.extend(PER_90.iter().map(|&name| Rate {
            name: format!("{name}_per_90"),
            part: Part::Metric(reader(name)),
            divisor: minutes,
            scale: 90.0,
        }));
        rates.push(Rate {
            name: "headers_lost_per_90".into(),
            part: Part::Losses([reader("aerial_challenges_attempted"), reader("headers_won")]),
            divisor: minutes,
            scale: 90.0,
        });
        Self(rates)
    }

    pub fn write(&self, out: &mut JsonObject<'_>, line: &[u8]) {
        for rate in &self.0 {
            out.decimal(&rate.name, rate.value(line));
        }
    }
}

impl Rate {
    fn value(&self, line: &[u8]) -> Option<f64> {
        let divisor = self.divisor?.read(line);
        if divisor == 0.0 {
            return None;
        }
        let part = match self.part {
            Part::Metric(value) => value?.read(line),
            Part::Losses([attempted, won]) => attempted?.read(line) - won?.read(line),
            Part::Saves([held, parried, tipped]) => {
                held?.read(line) + parried?.read(line) + tipped?.read(line)
            }
        };
        Some(part * self.scale / divisor)
    }
}
