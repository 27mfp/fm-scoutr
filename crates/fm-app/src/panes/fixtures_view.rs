//! Window-free state and parsers for the Fixtures & Calendar tab (`FixturesView`).

use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureRow {
    pub fixture_uid: Option<i64>,
    pub opponent_uid: Option<i64>,
    pub competition_id: Option<i64>,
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FixtureFilter {
    #[default]
    All,
    Upcoming,
    Played,
}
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

fn ts<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v[k].as_str().map(str::trim).filter(|s| !s.is_empty())
}
#[cfg_attr(not(test), allow(dead_code))]
pub fn parse_club_fixtures(
    jsons: &[String],
    uid: u32,
    name: &str,
    save_date: Option<&str>,
) -> (Vec<FixtureRow>, Vec<FixtureRow>) {
    parse_club_fixtures_with_competitions(jsons, uid, name, save_date, &HashMap::new())
}
fn matches_club(row: &Value, keys: (&str, &str, &str), uid: u32, name: &str) -> bool {
    row[keys.0].as_u64().map_or_else(
        || {
            !name.trim().is_empty()
                && (ts(row, keys.1).is_some_and(|n| n.eq_ignore_ascii_case(name))
                    || ts(row, keys.2).is_some_and(|n| n.eq_ignore_ascii_case(name)))
        },
        |u| u == u64::from(uid),
    )
}

pub fn parse_competition_names(comp_jsons: &[String]) -> HashMap<u64, String> {
    comp_jsons
        .iter()
        .filter_map(|raw| {
            let v: Value = serde_json::from_str(raw).ok()?;
            let name = ts(&v, "name").or_else(|| ts(&v, "short_name"))?;
            let id = ["id", "competition_id", "uid", "database_id"]
                .iter()
                .find_map(|k| v[*k].as_u64())?;
            Some((id, name.to_owned()))
        })
        .collect()
}

fn competition_label(row: &Value, comps: &HashMap<u64, String>) -> String {
    let cid = row["competition_id"].as_u64();
    let cname = ts(row, "competition_name")
        .map(str::to_owned)
        .or_else(|| cid.and_then(|id| comps.get(&id).cloned()));
    let round = ts(row, "round")
        .filter(|r| !r.eq_ignore_ascii_case("unknown"))
        .map(crate::labels::label)
        .filter(|r| !r.is_empty());
    match (cname, round) {
        (Some(n), Some(r)) => format!("{n} · {r}"),
        (Some(n), None) | (None, Some(n)) => n,
        (None, None) => cid
            .map(|id| format!("Comp #{id}"))
            .or_else(|| row["stage_id"].as_u64().map(|s| format!("Stage #{s}")))
            .unwrap_or_else(|| "—".into()),
    }
}

fn raw_may_match(raw: &str, uid: &str, name: &str) -> bool {
    // Escaped JSON can encode either a key or a name differently from its decoded text.
    if raw.contains('\\') {
        return true;
    }
    // Check where the digits occur so a club ID shared by a date or score cannot defeat the filter.
    let uid_found = raw.match_indices(uid).any(|(start, _)| {
        let (prefix, rest) = raw.split_at(start);
        if rest
            .as_bytes()
            .get(uid.len())
            .is_some_and(u8::is_ascii_digit)
        {
            return false;
        }
        let Some(key) = prefix.trim_end().strip_suffix(':').map(str::trim_end) else {
            return false;
        };
        key.ends_with("\"home_club_uid\"") || key.ends_with("\"away_club_uid\"")
    });
    let name_matches = |first: char| {
        raw.match_indices(first).any(|(start, _)| {
            raw.as_bytes()
                .get(start..start + name.len())
                .is_some_and(|bytes| bytes.eq_ignore_ascii_case(name.as_bytes()))
        })
    };
    uid_found
        || name.chars().next().is_some_and(|first| {
            let lower = first.to_ascii_lowercase();
            let upper = first.to_ascii_uppercase();
            name_matches(lower) || (lower != upper && name_matches(upper))
        })
}

fn sort_fixtures(rows: &mut [FixtureRow], desc: bool) {
    rows.sort_by(|a, b| {
        let dt = if desc {
            b.date.cmp(&a.date)
        } else {
            a.date.cmp(&b.date)
        };
        a.date
            .is_empty()
            .cmp(&b.date.is_empty())
            .then(dt)
            .then(a.opponent.cmp(&b.opponent))
            .then(a.competition.cmp(&b.competition))
    });
}

pub fn parse_club_fixtures_with_competitions(
    jsons: &[String],
    club_uid: u32,
    club_name: &str,
    save_date: Option<&str>,
    comps: &HashMap<u64, String>,
) -> (Vec<FixtureRow>, Vec<FixtureRow>) {
    let uid_needle = club_uid.to_string();
    let name_needle = club_name.trim();
    let candidates = jsons
        .iter()
        .map(String::as_str)
        .filter(|raw| raw_may_match(raw, &uid_needle, name_needle));
    parse_club_fixture_rows(candidates, club_uid, club_name, save_date, comps)
}

pub(crate) fn parse_club_fixture_rows<'a>(
    rows: impl IntoIterator<Item = &'a str>,
    club_uid: u32,
    club_name: &str,
    save_date: Option<&str>,
    comps: &HashMap<u64, String>,
) -> (Vec<FixtureRow>, Vec<FixtureRow>) {
    let mut tagged: Vec<(bool, FixtureRow)> = Vec::new();
    for raw in rows {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let home = matches_club(
            &v,
            ("home_club_uid", "home_club_name", "home_club_short_name"),
            club_uid,
            club_name,
        );
        if !home
            && !matches_club(
                &v,
                ("away_club_uid", "away_club_name", "away_club_short_name"),
                club_uid,
                club_name,
            )
        {
            continue;
        }
        let ft = v[if home {
            "home_team_slot"
        } else {
            "away_team_slot"
        }]
        .as_u64()
        .is_none_or(|s| s == 0);
        let date = ts(&v, "date").unwrap_or_default().to_owned();
        let (hg, ag) = (v["home_goals"].as_i64(), v["away_goals"].as_i64());
        let played = v["played"]
            .as_bool()
            .unwrap_or(hg.is_some() && ag.is_some());
        if !played
            && let Some(today) = save_date
            && !date.is_empty()
            && date.as_str() < today
        {
            continue;
        }
        let (os, ol) = if home {
            ("away_club_short_name", "away_club_name")
        } else {
            ("home_club_short_name", "home_club_name")
        };
        let opponent = ts(&v, os)
            .or_else(|| ts(&v, ol))
            .unwrap_or("Unknown")
            .to_owned();
        let venue = if v["is_neutral_venue"].as_bool() == Some(true) {
            "Neutral"
        } else if home {
            "Home"
        } else {
            "Away"
        }
        .into();
        let (goals_for, goals_against, score, result_tag) = match (played, hg, ag) {
            (true, Some(h), Some(a)) => {
                let (gf, ga) = if home { (h, a) } else { (a, h) };
                let tag = match gf.cmp(&ga) {
                    std::cmp::Ordering::Greater => "W",
                    std::cmp::Ordering::Less => "L",
                    _ => "D",
                };
                (Some(gf), Some(ga), Some(format!("{gf}-{ga}")), Some(tag))
            }
            _ => (None, None, None, None),
        };
        tagged.push((
            ft,
            FixtureRow {
                fixture_uid: v["fixture_uid"].as_i64().or_else(|| v["uid"].as_i64()),
                opponent_uid: v[if home {
                    "away_club_uid"
                } else {
                    "home_club_uid"
                }]
                .as_i64(),
                competition_id: v["competition_id"].as_i64(),
                date,
                competition: competition_label(&v, comps),
                opponent,
                venue,
                played,
                score,
                result_tag,
                goals_for,
                goals_against,
            },
        ));
    }
    let has_ft = tagged.iter().any(|(ft, _)| *ft);
    let (mut played, mut upcoming): (Vec<_>, Vec<_>) = tagged
        .into_iter()
        .filter(|(ft, _)| !has_ft || *ft)
        .map(|(_, r)| r)
        .partition(|r| r.played);
    sort_fixtures(&mut upcoming, false);
    sort_fixtures(&mut played, true);
    (upcoming, played)
}

pub fn parse_match_player_stats(
    jsons: &[String],
    date: &str,
    opponent_name: Option<&str>,
    squad_uids: Option<&HashSet<u64>>,
) -> Vec<MatchPlayerStat> {
    let want_opp = opponent_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let rows: Vec<Value> = jsons
        .iter()
        .filter_map(|raw| {
            let v = serde_json::from_str::<Value>(raw).ok()?;
            if ts(&v, "date") != Some(date) {
                return None;
            }
            if let Some(uids) = squad_uids
                && !v["player_uid"].as_u64().is_some_and(|u| uids.contains(&u))
            {
                return None;
            }
            if let Some(ref want) = want_opp {
                let (ol, os) = (
                    ts(&v, "opponent_club_name")
                        .unwrap_or("")
                        .to_ascii_lowercase(),
                    ts(&v, "opponent_club_short_name")
                        .unwrap_or("")
                        .to_ascii_lowercase(),
                );
                let hit =
                    |s: &str| !s.is_empty() && (s.contains(want.as_str()) || want.contains(s));
                if (!ol.is_empty() || !os.is_empty()) && !hit(&ol) && !hit(&os) {
                    return None;
                }
            }
            Some(v)
        })
        .collect();
    if rows.is_empty() {
        return Vec::new();
    }
    let full = if rows
        .iter()
        .filter_map(|r| r["minutes"].as_i64())
        .max()
        .unwrap_or(90)
        > 95
    {
        120
    } else {
        90
    };
    let mut stats: Vec<MatchPlayerStat> = rows
        .iter()
        .map(|r| {
            let (minutes, left) = (r["minutes"].as_i64(), r["left_at_minute"].as_i64());
            let mv = minutes.unwrap_or(0);
            let (started, entered) = match left {
                Some(off) if mv + 2 >= off => (true, Some(0)),
                Some(off) => (false, Some((off - mv).max(0))),
                None if mv + 2 >= full => (true, Some(0)),
                None if mv > 0 => (false, Some((full - mv).max(0))),
                None => (false, None),
            };
            let player = ts(r, "player_name").map(str::to_owned).unwrap_or_else(|| {
                r["player_uid"]
                    .as_u64()
                    .map_or_else(|| "Unknown".into(), |u| format!("Player #{u}"))
            });
            MatchPlayerStat {
                player,
                position: ts(r, "position")
                    .map(str::to_ascii_uppercase)
                    .unwrap_or_else(|| "-".into()),
                started,
                minutes,
                entered,
                left,
                goals: r["goals"].as_i64().unwrap_or(0),
                assists: r["assists"].as_i64().unwrap_or(0),
                rating: r["rating"].as_f64(),
            }
        })
        .collect();
    stats.sort_by(|a, b| {
        b.started
            .cmp(&a.started)
            .then(b.minutes.cmp(&a.minutes))
            .then(
                b.rating
                    .partial_cmp(&a.rating)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(a.player.cmp(&b.player))
    });
    stats
}

impl FixturesView {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_reading(&self) -> bool {
        self.reading
    }
    pub fn set_match_stats(&mut self, stats: Vec<MatchPlayerStat>) {
        self.match_stats = stats;
    }
    pub fn selected_row(&self) -> Option<&FixtureRow> {
        self.visible_fixtures().get(self.selected_fixture?).copied()
    }
    pub fn clear(&mut self) {
        *self = Self {
            filter: self.filter,
            ..Self::default()
        };
    }
    pub fn failed(&mut self, save: &Path, error: String) {
        if self.save.as_deref() == Some(save) {
            (self.reading, self.error) = (false, Some(error));
        }
    }
    pub fn set_filter(&mut self, filter: FixtureFilter) {
        if self.filter != filter {
            (self.filter, self.selected_fixture) = (filter, None);
            self.match_stats.clear();
        }
    }
    pub fn select(&mut self, index: Option<usize>) {
        let len = self.visible_fixtures().len();
        self.selected_fixture = index.filter(|&i| i < len);
        self.match_stats.clear();
    }
    pub fn visible_fixtures(&self) -> Vec<&FixtureRow> {
        match self.filter {
            FixtureFilter::All => self.upcoming.iter().chain(&self.played).collect(),
            FixtureFilter::Upcoming => self.upcoming.iter().collect(),
            FixtureFilter::Played => self.played.iter().collect(),
        }
    }

    pub fn begin(&mut self, save: &Path) -> bool {
        let loaded = self.reading
            || self.club_name.is_some()
            || !self.upcoming.is_empty()
            || !self.played.is_empty()
            || self.error.is_some();
        if self.save.as_deref() == Some(save) && loaded {
            return false;
        }
        self.clear();
        (self.save, self.reading) = (Some(save.to_path_buf()), true);
        true
    }
    pub fn finish(
        &mut self,
        save: &Path,
        club_name: Option<String>,
        upcoming: Vec<FixtureRow>,
        played: Vec<FixtureRow>,
    ) {
        if self.save.as_deref() == Some(save) {
            (self.reading, self.error, self.club_name) = (false, None, club_name);
            (self.upcoming, self.played, self.selected_fixture) = (upcoming, played, None);
            self.match_stats.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fixtures_keep_opponent_and_competition_ids_but_do_not_substitute_names() {
        for home in [true, false] {
            let (hu, au) = if home { (7, 42) } else { (42, 7) };
            let row = json!({"home_club_uid":hu,"away_club_uid":au,"competition_id":99,
                "date":"2026-07-14","fixture_uid": 214})
            .to_string();
            let (upcoming, _) = parse_club_fixtures(&[row], 7, "Home", None);
            assert_eq!(upcoming.len(), 1);
            assert_eq!(upcoming[0].opponent_uid, Some(42));
            assert_eq!(upcoming[0].competition_id, Some(99));
        }
    }

    #[test]
    fn fixture_club_matching_survives_json_encodings_and_unresolved_ids() {
        for side in ["home", "away"] {
            let other = if side == "home" { "away" } else { "home" };
            for name in [r#""Benfica""#, r#""BENFICA""#, r#""\u0042enfica""#] {
                for (id, matches) in [
                    (None, true),
                    (Some("null"), true),
                    (Some(r#""unknown""#), true),
                    (Some("27"), false),
                    (Some("1487"), true),
                ] {
                    let id =
                        id.map_or_else(String::new, |id| format!(r#", "{side}_club_uid": {id}"#));
                    let raw = format!(
                        r#"{{"fixture_uid": 1, "{side}_club_name": {name}, "{other}_club_uid": 30{id}}}"#
                    );
                    let (upcoming, played) =
                        parse_club_fixtures(std::slice::from_ref(&raw), 1487, "Benfica", None);
                    assert_eq!(!upcoming.is_empty() || !played.is_empty(), matches, "{raw}");
                }
            }
        }
    }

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
            opponent_uid: None,
            competition_id: None,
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
            opponent_uid: None,
            competition_id: None,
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
