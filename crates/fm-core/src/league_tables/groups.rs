//! Recover the stored standings order and resolve competitions from calendar votes.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use crate::fixtures::Fixture;
use crate::layouts::LeagueTableLayout;

use super::blocks::{Block, BlockContent};

pub(crate) struct Group<'a> {
    pub competition_id: Option<u32>,
    pub members: Vec<&'a Block>,
}

pub(crate) fn build<'a>(
    blocks: &'a [Block],
    fixtures: &[Fixture],
    layout: &LeagueTableLayout,
) -> Vec<Group<'a>> {
    let mut seen = HashSet::new();
    let mut grouped = Vec::<Vec<&Block>>::new();
    let mut index = None;
    for block in blocks {
        // Copies have different headers, including their row index.
        if !seen.insert(&block.content) {
            continue;
        }
        let stored = u16::from(block.head[layout.stored_index_head_byte as usize]);
        if !index.is_some_and(|prior| stored == prior + 1) {
            grouped.push(Vec::new());
        }
        grouped
            .last_mut()
            .expect("the first block creates a group")
            .push(block);
        index = Some(stored);
    }

    let mut rows_by_team: HashMap<u32, Vec<&BlockContent>> = HashMap::new();
    for block in grouped.iter().flatten() {
        let content = &block.content;
        rows_by_team
            .entry(content.team_id)
            .or_default()
            .push(content);
    }
    let votes = CalendarVotes::new(fixtures);
    grouped
        .into_iter()
        .filter(|group| {
            let [only] = group.as_slice() else {
                return true;
            };
            let block = &only.content;
            !rows_by_team[&block.team_id]
                .iter()
                .any(|other| is_earlier_state(block, other, layout))
        })
        .map(|members| Group {
            competition_id: votes.resolve(&members),
            members,
        })
        .collect()
}

fn is_earlier_state(
    block: &BlockContent,
    later: &BlockContent,
    layout: &LeagueTableLayout,
) -> bool {
    if block.rounds_per_venue != later.rounds_per_venue
        || later.aggregates[0].played <= block.aggregates[0].played
    {
        return false;
    }
    if block.rounds_per_venue.is_none() {
        return block
            .aggregates
            .iter()
            .zip(&later.aggregates)
            .all(|(early, late)| {
                early.played <= late.played
                    && early.won <= late.won
                    && early.drawn <= late.drawn
                    && early.lost <= late.lost
                    && early.goals_for <= late.goals_for
                    && early.goals_against <= late.goals_against
            });
    }
    let key = layout.unplayed_key as u32;
    let mut played = block
        .matches
        .iter()
        .zip(&later.matches)
        .filter(|(row, _)| row.key != key);
    played.next().is_some_and(|(early, late)| early == late)
        && played.all(|(early, late)| early == late)
}

struct CalendarVotes {
    by_team: HashMap<u32, HashSet<u32>>,
    by_pair: HashMap<(u32, u32), HashMap<u32, usize>>,
}

impl CalendarVotes {
    fn new(fixtures: &[Fixture]) -> Self {
        let mut votes = Self {
            by_team: HashMap::new(),
            by_pair: HashMap::new(),
        };
        for fixture in fixtures {
            let Some(competition) = fixture.competition_id else {
                continue;
            };
            let home = fixture.home_team_id;
            let away = fixture.away_team_id;
            votes.by_team.entry(home).or_default().insert(competition);
            votes.by_team.entry(away).or_default().insert(competition);
            let pair = (home.min(away), home.max(away));
            *votes
                .by_pair
                .entry(pair)
                .or_default()
                .entry(competition)
                .or_default() += 1;
        }
        votes
    }

    fn resolve(&self, members: &[&Block]) -> Option<u32> {
        let mut coverage: HashMap<u32, usize> = HashMap::new();
        for block in members {
            if let Some(competitions) = self.by_team.get(&block.content.team_id) {
                for &competition in competitions {
                    *coverage.entry(competition).or_default() += 1;
                }
            }
        }
        let most_covered = coverage.values().copied().max()?;
        if most_covered < members.len().div_ceil(2) {
            return None;
        }
        let mut tied = coverage
            .into_iter()
            .filter_map(|(id, count)| (count == most_covered).then_some(id));
        let first = tied.next()?;
        let Some(second) = tied.next() else {
            return Some(first);
        };
        let mut teams: Vec<_> = members.iter().map(|block| block.content.team_id).collect();
        teams.sort_unstable();
        teams.dedup();
        let candidates = [first, second].into_iter().chain(tied);
        candidates.min_by_key(|id| (Reverse(self.meetings(&teams, *id)), *id))
    }

    fn meetings(&self, teams: &[u32], competition: u32) -> usize {
        teams
            .iter()
            .enumerate()
            .map(|(position, &team)| {
                teams[position + 1..]
                    .iter()
                    .filter_map(|&other| self.by_pair.get(&(team, other))?.get(&competition))
                    .sum::<usize>()
            })
            .sum()
    }
}
