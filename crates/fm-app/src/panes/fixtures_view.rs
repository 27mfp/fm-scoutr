//! Window-free state and parsers for the Fixtures & Calendar tab (`FixturesView`).
//!
//! Reads the exact JSON lines emitted by `fm_core`'s `fixtures` and `player-match-stats` tables
//! without touching `gpui` or a window.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

/// One fixture row displayed in the Fixtures & Calendar list or Dashboard preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureRow {
    pub fixture_uid: Option<i64>,
    pub date: String,
    pub competition: String,
    pub opponent: String,
    pub venue: String,
    pub played: bool,
    pub score: Option<String>,
    pub result_tag: Option<&'static str>,
    pub goals_for: Option<i64>,
    pub goals_against: Option<i64>,
}

/// One player's line from `player-match-stats` for a selected played fixture.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchPlayerStat {
    pub player: String,
    pub position: String,
    pub started: bool,
    pub minutes: Option<i64>,
    pub goals: i64,
    pub assists: i64,
    pub rating: Option<f64>,
    pub entered: Option<i64>,
    pub left: Option<i64>,
}

/// Visibility filter for the Fixtures & Calendar list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FixtureFilter {
    #[default]
    All,
    Upcoming,
    Played,
}

impl FixtureFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Upcoming, Self::Played];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Upcoming => "Upcoming",
            Self::Played => "Played",
        }
    }
}

fn non_empty_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn matches_club(
    row: &Value,
    uid_key: &str,
    name_key: &str,
    short_key: &str,
    club_uid: u32,
    club_name: &str,
) -> bool {
    if let Some(uid) = row.get(uid_key).and_then(Value::as_u64) {
        return uid == u64::from(club_uid);
    }
    if club_name.trim().is_empty() {
        return false;
    }
    non_empty_str(row, name_key).is_some_and(|n| n.eq_ignore_ascii_case(club_name))
        || non_empty_str(row, short_key).is_some_and(|n| n.eq_ignore_ascii_case(club_name))
}

/// Parse a `competition_id -> name` map from `fm_core`'s `competitions` JSON rows.
///
/// Exact keys from `crates/fm-core/src/tables/competitions.rs`: `id` (save-local competition id
/// matching `fixtures.competition_id`), `database_id`, `name`. Also accepts `competition_id` /
/// `uid` as fallback id keys and `short_name` as a fallback name when `name` is absent.
pub fn parse_competition_names(comp_jsons: &[String]) -> HashMap<u64, String> {
    let mut names = HashMap::new();
    for raw in comp_jsons {
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let Some(name) =
            non_empty_str(&value, "name").or_else(|| non_empty_str(&value, "short_name"))
        else {
            continue;
        };
        let id = value
            .get("id")
            .or_else(|| value.get("competition_id"))
            .or_else(|| value.get("uid"))
            .or_else(|| value.get("database_id"))
            .and_then(Value::as_u64);
        if let Some(id) = id {
            names.insert(id, name.to_owned());
        }
    }
    names
}

fn competition_label(row: &Value, competition_names: &HashMap<u64, String>) -> String {
    let comp_id = row.get("competition_id").and_then(Value::as_u64);
    let comp_name = non_empty_str(row, "competition_name")
        .map(str::to_owned)
        .or_else(|| comp_id.and_then(|id| competition_names.get(&id).cloned()));
    let round = non_empty_str(row, "round")
        .filter(|r| !r.eq_ignore_ascii_case("unknown"))
        .map(crate::labels::label)
        .filter(|r| !r.is_empty());

    match (comp_name, round) {
        (Some(name), Some(r)) => format!("{name} · {r}"),
        (Some(name), None) => name,
        (None, Some(r)) => r,
        (None, None) => {
            if let Some(id) = comp_id {
                format!("Comp #{id}")
            } else if let Some(stage_id) = row.get("stage_id").and_then(Value::as_u64) {
                format!("Stage #{stage_id}")
            } else {
                String::from("—")
            }
        }
    }
}

/// Parse one club's fixtures into `(upcoming, played)` from `fm_core`'s `fixtures` JSON rows.
///
/// Upcoming matches are sorted ascending by date; played matches are sorted newest first.
/// When the club has first-team fixtures (`team_slot == 0` or unset), youth/reserve fixtures
/// (`team_slot > 0`) are excluded automatically.
pub fn parse_club_fixtures(
    fixture_jsons: &[String],
    club_uid: u32,
    club_name: &str,
    save_date: Option<&str>,
) -> (Vec<FixtureRow>, Vec<FixtureRow>) {
    parse_club_fixtures_with_competitions(
        fixture_jsons,
        club_uid,
        club_name,
        save_date,
        &HashMap::new(),
    )
}

/// Same as [`parse_club_fixtures`], enriching `competition` labels from a `competition_id -> name`
/// map when available.
pub fn parse_club_fixtures_with_competitions(
    fixture_jsons: &[String],
    club_uid: u32,
    club_name: &str,
    save_date: Option<&str>,
    competition_names: &HashMap<u64, String>,
) -> (Vec<FixtureRow>, Vec<FixtureRow>) {
    struct TaggedFixture {
        first_team: bool,
        row: FixtureRow,
    }

    let mut tagged = Vec::new();
    for raw in fixture_jsons {
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let is_home = matches_club(
            &value,
            "home_club_uid",
            "home_club_name",
            "home_club_short_name",
            club_uid,
            club_name,
        );
        let is_away = !is_home
            && matches_club(
                &value,
                "away_club_uid",
                "away_club_name",
                "away_club_short_name",
                club_uid,
                club_name,
            );
        if !is_home && !is_away {
            continue;
        }

        let team_slot = if is_home {
            value.get("home_team_slot").and_then(Value::as_u64)
        } else {
            value.get("away_team_slot").and_then(Value::as_u64)
        };
        let first_team = team_slot.is_none_or(|slot| slot == 0);

        let date = non_empty_str(&value, "date").unwrap_or_default().to_owned();
        let home_goals = value.get("home_goals").and_then(Value::as_i64);
        let away_goals = value.get("away_goals").and_then(Value::as_i64);
        let played = value
            .get("played")
            .and_then(Value::as_bool)
            .unwrap_or(home_goals.is_some() && away_goals.is_some());

        // Drop unplayed fixtures dated strictly before the save's in-game clock.
        if !played
            && let Some(today) = save_date
            && !date.is_empty()
            && date.as_str() < today
        {
            continue;
        }

        let opponent = if is_home {
            non_empty_str(&value, "away_club_short_name")
                .or_else(|| non_empty_str(&value, "away_club_name"))
                .unwrap_or("Unknown")
                .to_owned()
        } else {
            non_empty_str(&value, "home_club_short_name")
                .or_else(|| non_empty_str(&value, "home_club_name"))
                .unwrap_or("Unknown")
                .to_owned()
        };

        let is_neutral = value
            .get("is_neutral_venue")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let venue = if is_neutral {
            String::from("Neutral")
        } else if is_home {
            String::from("Home")
        } else {
            String::from("Away")
        };

        let (goals_for, goals_against, score, result_tag) = if played {
            match (home_goals, away_goals) {
                (Some(hg), Some(ag)) => {
                    let (gf, ga) = if is_home { (hg, ag) } else { (ag, hg) };
                    let tag = if gf > ga {
                        "W"
                    } else if gf < ga {
                        "L"
                    } else {
                        "D"
                    };
                    (Some(gf), Some(ga), Some(format!("{gf}-{ga}")), Some(tag))
                }
                _ => (None, None, None, None),
            }
        } else {
            (None, None, None, None)
        };

        let fixture_uid = value
            .get("fixture_uid")
            .or_else(|| value.get("uid"))
            .and_then(Value::as_i64);

        tagged.push(TaggedFixture {
            first_team,
            row: FixtureRow {
                fixture_uid,
                date,
                competition: competition_label(&value, competition_names),
                opponent,
                venue,
                played,
                score,
                result_tag,
                goals_for,
                goals_against,
            },
        });
    }

    let has_first_team = tagged.iter().any(|t| t.first_team);
    let mut upcoming = Vec::new();
    let mut played = Vec::new();
    for item in tagged {
        if has_first_team && !item.first_team {
            continue;
        }
        if item.row.played {
            played.push(item.row);
        } else {
            upcoming.push(item.row);
        }
    }

    // Upcoming: ascending by date (empty dates last).
    upcoming.sort_by(|a, b| {
        a.date
            .is_empty()
            .cmp(&b.date.is_empty())
            .then_with(|| a.date.cmp(&b.date))
            .then_with(|| a.opponent.cmp(&b.opponent))
            .then_with(|| a.competition.cmp(&b.competition))
    });

    // Played: newest first (empty dates last).
    played.sort_by(|a, b| {
        a.date
            .is_empty()
            .cmp(&b.date.is_empty())
            .then_with(|| b.date.cmp(&a.date))
            .then_with(|| a.opponent.cmp(&b.opponent))
            .then_with(|| a.competition.cmp(&b.competition))
    });

    (upcoming, played)
}

/// Extract per-player performance lines for one match from `fm_core`'s `player-match-stats` JSON.
///
/// Mirrors the starter and substitution-minute inference in `fm_mcp::save::analysis::match_depth_json`:
/// a match with any player above 95 minutes is treated as 120 minutes (extra time), otherwise 90.
pub fn parse_match_player_stats(
    match_stat_jsons: &[String],
    date: &str,
    opponent_name: Option<&str>,
    squad_uids: Option<&HashSet<u64>>,
) -> Vec<MatchPlayerStat> {
    let mut matching_rows: Vec<Value> = Vec::new();
    let opp_filter = opponent_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    for raw in match_stat_jsons {
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        if non_empty_str(&value, "date") != Some(date) {
            continue;
        }
        if let Some(uids) = squad_uids {
            let Some(puid) = value.get("player_uid").and_then(Value::as_u64) else {
                continue;
            };
            if !uids.contains(&puid) {
                continue;
            }
        }
        if let Some(ref want_opp) = opp_filter {
            let opp_long = non_empty_str(&value, "opponent_club_name")
                .unwrap_or("")
                .to_ascii_lowercase();
            let opp_short = non_empty_str(&value, "opponent_club_short_name")
                .unwrap_or("")
                .to_ascii_lowercase();
            if !opp_long.is_empty() || !opp_short.is_empty() {
                let matched = opp_long.contains(want_opp)
                    || opp_short.contains(want_opp)
                    || want_opp.contains(&opp_long) && !opp_long.is_empty()
                    || want_opp.contains(&opp_short) && !opp_short.is_empty();
                if !matched {
                    continue;
                }
            }
        }
        matching_rows.push(value);
    }

    if matching_rows.is_empty() {
        return Vec::new();
    }

    let max_minutes = matching_rows
        .iter()
        .filter_map(|r| r.get("minutes").and_then(Value::as_i64))
        .max()
        .unwrap_or(90);
    let full_length = if max_minutes > 95 { 120 } else { 90 };

    let mut stats: Vec<MatchPlayerStat> = matching_rows
        .iter()
        .map(|row| {
            let player = non_empty_str(row, "player_name")
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    row.get("player_uid")
                        .and_then(Value::as_u64)
                        .map_or_else(|| String::from("Unknown"), |uid| format!("Player #{uid}"))
                });
            let position = non_empty_str(row, "position")
                .map(|p| p.to_ascii_uppercase())
                .unwrap_or_else(|| String::from("-"));
            let minutes = row.get("minutes").and_then(Value::as_i64);
            let left = row.get("left_at_minute").and_then(Value::as_i64);
            let mins_val = minutes.unwrap_or(0);

            let (started, entered) = match left {
                Some(off_min) => {
                    if mins_val + 2 >= off_min {
                        (true, Some(0))
                    } else {
                        (false, Some((off_min - mins_val).max(0)))
                    }
                }
                None => {
                    if mins_val + 2 >= full_length {
                        (true, Some(0))
                    } else if mins_val > 0 {
                        (false, Some((full_length - mins_val).max(0)))
                    } else {
                        (false, None)
                    }
                }
            };

            MatchPlayerStat {
                player,
                position,
                started,
                minutes,
                goals: row.get("goals").and_then(Value::as_i64).unwrap_or(0),
                assists: row.get("assists").and_then(Value::as_i64).unwrap_or(0),
                rating: row.get("rating").and_then(Value::as_f64),
                entered,
                left,
            }
        })
        .collect();

    // Starters first, then highest minutes, then highest rating, then name ascending.
    stats.sort_by(|a, b| {
        b.started
            .cmp(&a.started)
            .then_with(|| b.minutes.cmp(&a.minutes))
            .then_with(|| {
                b.rating
                    .partial_cmp(&a.rating)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.player.cmp(&b.player))
    });
    stats
}

/// Window-free state for the Fixtures & Calendar tab across renders.
#[derive(Debug, Default)]
pub struct FixturesView {
    pub save: Option<PathBuf>,
    pub reading: bool,
    pub error: Option<String>,
    pub club_name: Option<String>,
    pub upcoming: Vec<FixtureRow>,
    pub played: Vec<FixtureRow>,
    pub filter: FixtureFilter,
    pub selected_fixture: Option<usize>,
    pub match_stats: Vec<MatchPlayerStat>,
}

impl FixturesView {
    pub fn new() -> Self {
        Self::default()
    }

    /// True when the pane has not yet started or completed a read for `save`.
    pub fn begin(&mut self, save: &Path) -> bool {
        let held = self.save.as_deref() == Some(save);
        if held
            && (self.reading
                || self.club_name.is_some()
                || !self.upcoming.is_empty()
                || !self.played.is_empty()
                || self.error.is_some())
        {
            return false;
        }
        self.save = Some(save.to_path_buf());
        self.reading = true;
        self.error = None;
        self.club_name = None;
        self.upcoming.clear();
        self.played.clear();
        self.selected_fixture = None;
        self.match_stats.clear();
        true
    }

    /// Record completed fixture load for `save` (ignores stale reads for another save).
    pub fn finish(
        &mut self,
        save: &Path,
        club_name: Option<String>,
        upcoming: Vec<FixtureRow>,
        played: Vec<FixtureRow>,
    ) {
        if self.save.as_deref() != Some(save) {
            return;
        }
        self.reading = false;
        self.error = None;
        self.club_name = club_name;
        self.upcoming = upcoming;
        self.played = played;
        self.selected_fixture = None;
        self.match_stats.clear();
    }

    /// Record a read failure for `save` (ignores stale failures for another save).
    pub fn failed(&mut self, save: &Path, error: String) {
        if self.save.as_deref() != Some(save) {
            return;
        }
        self.reading = false;
        self.error = Some(error);
    }

    pub fn is_reading(&self) -> bool {
        self.reading
    }

    /// Switch the active list filter, clearing the current match selection and stats.
    pub fn set_filter(&mut self, filter: FixtureFilter) {
        if self.filter != filter {
            self.filter = filter;
            self.selected_fixture = None;
            self.match_stats.clear();
        }
    }

    /// Fixtures currently visible under [`Self::filter`].
    pub fn visible_fixtures(&self) -> Vec<&FixtureRow> {
        match self.filter {
            FixtureFilter::All => self.upcoming.iter().chain(self.played.iter()).collect(),
            FixtureFilter::Upcoming => self.upcoming.iter().collect(),
            FixtureFilter::Played => self.played.iter().collect(),
        }
    }

    /// Select a fixture by index within [`Self::visible_fixtures`].
    pub fn select(&mut self, index: Option<usize>) {
        let len = self.visible_fixtures().len();
        self.selected_fixture = index.filter(|&i| i < len);
        self.match_stats.clear();
    }

    /// The currently selected fixture row, if any.
    pub fn selected_row(&self) -> Option<&FixtureRow> {
        let idx = self.selected_fixture?;
        self.visible_fixtures().get(idx).copied()
    }

    /// Store parsed player match stats for the currently selected fixture.
    pub fn set_match_stats(&mut self, stats: Vec<MatchPlayerStat>) {
        self.match_stats = stats;
    }

    /// Reset all loaded state so the next [`Self::begin`] re-reads from disk.
    pub fn clear(&mut self) {
        self.save = None;
        self.reading = false;
        self.error = None;
        self.club_name = None;
        self.upcoming.clear();
        self.played.clear();
        self.selected_fixture = None;
        self.match_stats.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_club_fixtures_splits_sorts_and_computes_results() {
        let rows = vec![
            // Played home win (older)
            json!({
                "stage_id": 10,
                "competition_id": 1,
                "competition_name": null,
                "round": null,
                "date": "2026-08-15",
                "home_club_uid": 680,
                "home_club_name": "Sport Lisboa e Benfica",
                "home_club_short_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 681,
                "away_club_name": "FC Porto",
                "away_club_short_name": "Porto",
                "away_team_slot": 0,
                "home_goals": 2,
                "away_goals": 1,
                "played": true,
                "is_neutral_venue": false
            })
            .to_string(),
            // Played away draw (newer)
            json!({
                "stage_id": 11,
                "competition_id": 2,
                "competition_name": "Taca de Portugal",
                "round": "Quarter-Final",
                "date": "2026-08-22",
                "home_club_uid": 682,
                "home_club_name": "Sporting CP",
                "home_club_short_name": "Sporting",
                "home_team_slot": 0,
                "away_club_uid": 680,
                "away_club_name": "Sport Lisboa e Benfica",
                "away_club_short_name": "Benfica",
                "away_team_slot": 0,
                "home_goals": 1,
                "away_goals": 1,
                "played": true,
                "is_neutral_venue": false
            })
            .to_string(),
            // Played neutral loss
            json!({
                "stage_id": 12,
                "competition_id": 3,
                "competition_name": null,
                "round": "Final",
                "date": "2026-08-01",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 683,
                "away_club_name": "SC Braga",
                "away_club_short_name": "Braga",
                "away_team_slot": 0,
                "home_goals": 0,
                "away_goals": 2,
                "played": true,
                "is_neutral_venue": true
            })
            .to_string(),
            // Upcoming (later)
            json!({
                "competition_id": 1,
                "date": "2026-09-12",
                "home_club_uid": 684,
                "home_club_name": "Vitoria SC",
                "home_team_slot": 0,
                "away_club_uid": 680,
                "away_club_name": "Benfica",
                "away_team_slot": 0,
                "home_goals": null,
                "away_goals": null,
                "played": false,
                "is_neutral_venue": false
            })
            .to_string(),
            // Upcoming (sooner)
            json!({
                "competition_id": 1,
                "date": "2026-09-01",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 685,
                "away_club_name": "Boavista",
                "away_team_slot": 0,
                "played": false,
                "is_neutral_venue": false
            })
            .to_string(),
            // Stale unplayed fixture before save_date -> skipped
            json!({
                "competition_id": 1,
                "date": "2026-07-10",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 686,
                "away_club_name": "Old Friendly",
                "away_team_slot": 0,
                "played": false
            })
            .to_string(),
            // Youth team fixture (team_slot=2) -> excluded because first-team fixtures exist
            json!({
                "competition_id": 99,
                "date": "2026-09-02",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 2,
                "away_club_uid": 687,
                "away_club_name": "U19 Rival",
                "away_team_slot": 2,
                "played": false
            })
            .to_string(),
            // Unrelated clubs -> ignored
            json!({
                "competition_id": 1,
                "date": "2026-09-01",
                "home_club_uid": 681,
                "home_club_name": "Porto",
                "away_club_uid": 682,
                "away_club_name": "Sporting",
                "played": false
            })
            .to_string(),
            "not json".to_owned(),
        ];

        let (upcoming, played) = parse_club_fixtures(&rows, 680, "Benfica", Some("2026-08-25"));

        assert_eq!(upcoming.len(), 2);
        assert_eq!(upcoming[0].date, "2026-09-01");
        assert_eq!(upcoming[0].opponent, "Boavista");
        assert_eq!(upcoming[0].venue, "Home");
        assert_eq!(upcoming[0].score, None);
        assert_eq!(upcoming[0].result_tag, None);
        assert_eq!(upcoming[1].date, "2026-09-12");
        assert_eq!(upcoming[1].opponent, "Vitoria SC");
        assert_eq!(upcoming[1].venue, "Away");

        assert_eq!(played.len(), 3);
        // Newest first
        assert_eq!(played[0].date, "2026-08-22");
        assert_eq!(played[0].competition, "Taca de Portugal · Quarter Final");
        assert_eq!(played[0].opponent, "Sporting");
        assert_eq!(played[0].venue, "Away");
        assert_eq!(played[0].score.as_deref(), Some("1-1"));
        assert_eq!(played[0].result_tag, Some("D"));

        assert_eq!(played[1].date, "2026-08-15");
        assert_eq!(played[1].competition, "Comp #1");
        assert_eq!(played[1].opponent, "Porto");
        assert_eq!(played[1].venue, "Home");
        assert_eq!(played[1].score.as_deref(), Some("2-1"));
        assert_eq!(played[1].result_tag, Some("W"));
        assert_eq!(played[1].goals_for, Some(2));
        assert_eq!(played[1].goals_against, Some(1));

        assert_eq!(played[2].date, "2026-08-01");
        assert_eq!(played[2].competition, "Final");
        assert_eq!(played[2].venue, "Neutral");
        assert_eq!(played[2].score.as_deref(), Some("0-2"));
        assert_eq!(played[2].result_tag, Some("L"));
    }

    #[test]
    fn parse_match_player_stats_infers_starters_subs_and_sorts() {
        let rows = vec![
            // Full 90 starter
            json!({
                "player_uid": 10,
                "player_name": "Starter Mid",
                "date": "2026-08-15",
                "opponent_club_name": "FC Porto",
                "position": "mc",
                "minutes": 90,
                "left_at_minute": null,
                "goals": 1,
                "assists": 1,
                "rating": 8.1
            })
            .to_string(),
            // Starter subbed off at 70'
            json!({
                "player_uid": 11,
                "player_name": "Subbed Off",
                "date": "2026-08-15",
                "opponent_club_name": "FC Porto",
                "position": "stc",
                "minutes": 70,
                "left_at_minute": 70,
                "goals": 1,
                "assists": 0,
                "rating": 7.4
            })
            .to_string(),
            // Substitute who came on at 70' (played 20 mins)
            json!({
                "player_uid": 12,
                "player_name": "Impact Sub",
                "date": "2026-08-15",
                "opponent_club_name": "FC Porto",
                "position": "stc",
                "minutes": 20,
                "left_at_minute": null,
                "goals": 0,
                "assists": 1,
                "rating": 7.0
            })
            .to_string(),
            // Another match date -> ignored
            json!({
                "player_uid": 10,
                "player_name": "Starter Mid",
                "date": "2026-08-22",
                "opponent_club_name": "Sporting CP",
                "position": "mc",
                "minutes": 90,
                "rating": 6.8
            })
            .to_string(),
        ];

        let squad: HashSet<u64> = [10, 11, 12].into_iter().collect();
        let stats = parse_match_player_stats(&rows, "2026-08-15", Some("Porto"), Some(&squad));
        assert_eq!(stats.len(), 3);

        assert_eq!(stats[0].player, "Starter Mid");
        assert!(stats[0].started);
        assert_eq!(stats[0].position, "MC");
        assert_eq!(stats[0].entered, Some(0));
        assert_eq!(stats[0].left, None);
        assert_eq!(stats[0].goals, 1);
        assert_eq!(stats[0].assists, 1);

        assert_eq!(stats[1].player, "Subbed Off");
        assert!(stats[1].started);
        assert_eq!(stats[1].entered, Some(0));
        assert_eq!(stats[1].left, Some(70));

        assert_eq!(stats[2].player, "Impact Sub");
        assert!(!stats[2].started);
        assert_eq!(stats[2].entered, Some(70));
        assert_eq!(stats[2].left, None);
    }

    #[test]
    fn fixtures_view_lifecycle_filters_and_selection() {
        let mut view = FixturesView::new();
        let save_a = PathBuf::from("/saves/a.fm");
        let save_b = PathBuf::from("/saves/b.fm");

        assert!(view.begin(&save_a));
        assert!(view.is_reading());
        assert!(!view.begin(&save_a), "already reading same save");

        let upcoming = vec![FixtureRow {
            fixture_uid: Some(1),
            date: "2026-09-01".into(),
            competition: "Liga".into(),
            opponent: "Boavista".into(),
            venue: "Home".into(),
            played: false,
            score: None,
            result_tag: None,
            goals_for: None,
            goals_against: None,
        }];
        let played = vec![FixtureRow {
            fixture_uid: Some(2),
            date: "2026-08-15".into(),
            competition: "Liga".into(),
            opponent: "Porto".into(),
            venue: "Home".into(),
            played: true,
            score: Some("2-1".into()),
            result_tag: Some("W"),
            goals_for: Some(2),
            goals_against: Some(1),
        }];

        // Stale finish for another save is ignored.
        view.finish(&save_b, Some("Other".into()), Vec::new(), Vec::new());
        assert!(view.is_reading());

        view.finish(&save_a, Some("Benfica".into()), upcoming, played);
        assert!(!view.is_reading());
        assert_eq!(view.visible_fixtures().len(), 2);

        view.select(Some(1));
        assert_eq!(view.selected_row().unwrap().opponent, "Porto");

        view.set_filter(FixtureFilter::Upcoming);
        assert_eq!(view.selected_fixture, None);
        assert_eq!(view.visible_fixtures().len(), 1);
        assert_eq!(view.visible_fixtures()[0].opponent, "Boavista");

        view.set_filter(FixtureFilter::Played);
        assert_eq!(view.visible_fixtures().len(), 1);
        assert_eq!(view.visible_fixtures()[0].opponent, "Porto");

        // Out-of-bounds selection becomes None.
        view.select(Some(99));
        assert_eq!(view.selected_fixture, None);
    }

    #[test]
    fn parse_competition_names_reads_competitions_table_and_formats_rounds() {
        let comp_rows = vec![
            json!({
                "id": 45,
                "database_id": 60,
                "name": "Liga Portugal",
                "stage_ids": [1, 2]
            })
            .to_string(),
            json!({
                "id": 46,
                "database_id": 61,
                "name": null,
                "short_name": "Taça de Portugal",
                "stage_ids": [3]
            })
            .to_string(),
            json!({
                "id": 47,
                "database_id": 62,
                "name": null,
                "stage_ids": [4]
            })
            .to_string(),
            "not json".to_owned(),
        ];

        let names = parse_competition_names(&comp_rows);
        assert_eq!(names.get(&45).map(String::as_str), Some("Liga Portugal"));
        assert_eq!(names.get(&46).map(String::as_str), Some("Taça de Portugal"));
        assert!(!names.contains_key(&47));

        let fixtures = vec![
            json!({
                "competition_id": 45,
                "competition_name": null,
                "round": null,
                "date": "2026-09-01",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 681,
                "away_club_name": "Porto",
                "played": false
            })
            .to_string(),
            json!({
                "competition_id": 46,
                "competition_name": null,
                "round": "quarter_final",
                "date": "2026-09-05",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 682,
                "away_club_name": "Sporting",
                "played": false
            })
            .to_string(),
            json!({
                "competition_id": 99,
                "competition_name": null,
                "round": "semi_final",
                "date": "2026-09-10",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 683,
                "away_club_name": "Braga",
                "played": false
            })
            .to_string(),
            json!({
                "competition_id": 45,
                "competition_name": null,
                "round": "unknown",
                "date": "2026-09-15",
                "home_club_uid": 680,
                "home_club_name": "Benfica",
                "home_team_slot": 0,
                "away_club_uid": 684,
                "away_club_name": "Boavista",
                "played": false
            })
            .to_string(),
        ];

        let (upcoming, _) = parse_club_fixtures_with_competitions(
            &fixtures,
            680,
            "Benfica",
            Some("2026-08-25"),
            &names,
        );
        assert_eq!(upcoming.len(), 4);
        assert_eq!(upcoming[0].competition, "Liga Portugal");
        assert_eq!(upcoming[1].competition, "Taça de Portugal · Quarter Final");
        assert_eq!(upcoming[2].competition, "Semi Final");
        assert_eq!(upcoming[3].competition, "Liga Portugal");
    }
}
