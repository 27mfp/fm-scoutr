//! Competition rules from the save's preambles and their neighbouring league-table blocks.

use std::collections::HashMap;
use std::time::Instant;

use crate::ReadSession;
use crate::container::{Container, Result};
use crate::fixtures;
use crate::info::SaveInfo;
use crate::json;
use crate::league_tables::{blocks::Block, groups};
use crate::tables::TableRead;

pub(crate) mod blocks;
mod division;
use blocks::{Round, RulesBlock};
pub use division::current_division_clubs;

pub fn read_table(container: &Container, info: &SaveInfo) -> Result<TableRead> {
    read_from(&ReadSession::with_rules(container, info, true))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TableRead> {
    let started = Instant::now();
    let rules = linked_rules(session)?;
    let linked = rules.iter().filter(|row| row.competition.is_some()).count();
    let rows = rules
        .into_iter()
        .map(|row| write_row(row.block, row.competition))
        .collect::<Vec<_>>();
    Ok(TableRead {
        summary: format!(
            "{} competition rules ({} linked to a competition) in {:.1} ms",
            rows.len(),
            linked,
            started.elapsed().as_secs_f64() * 1000.0,
        ),
        rows,
    })
}

struct LinkedRules<'a> {
    block: &'a RulesBlock,
    competition: Option<u32>,
    teams: Vec<u32>,
}

// Reuse the exact preamble ↔ team-set join for the exported rules and membership.
// Joining exported rows on competition_id alone could pick another season or group.
fn linked_rules<'a>(session: &'a ReadSession<'_>) -> Result<Vec<LinkedRules<'a>>> {
    let calendar = session.calendar()?;
    let tables_layout = fixtures::fixture_layouts_for(session.info)?.tables;
    let tables = groups::build(
        &calendar.table_blocks,
        &calendar.table.fixtures,
        tables_layout,
    );
    let mut competitions = HashMap::new();
    for table in tables {
        let teams = sorted_team_ids(table.members.into_iter());
        // A set claimed by several tables is ambiguous even when their votes agree.
        competitions
            .entry(teams)
            .and_modify(|id| *id = None)
            .or_insert(table.competition_id);
    }

    Ok(calendar
        .rules_blocks
        .iter()
        .enumerate()
        .map(|(index, block)| {
            let end = calendar
                .rules_blocks
                .get(index + 1)
                .map_or(i64::MAX, |next| next.span_offset);
            let after = following_tables(&calendar.table_blocks, block.span_offset, end);
            let teams = sorted_team_ids(after.iter());
            let competition = competitions.get(&teams).copied().flatten();
            LinkedRules {
                block,
                competition,
                teams,
            }
        })
        .collect())
}

fn following_tables(blocks: &[Block], start: i64, end: i64) -> &[Block] {
    let after = blocks.partition_point(|block| block.span_offset <= start);
    let before = blocks.partition_point(|block| block.span_offset < end);
    &blocks[after..before]
}

fn sorted_team_ids<'a>(blocks: impl Iterator<Item = &'a Block>) -> Vec<u32> {
    let mut teams: Vec<_> = blocks.map(|block| block.content.team_id).collect();
    teams.sort_unstable();
    teams.dedup();
    teams
}

fn write_row(block: &RulesBlock, competition: Option<u32>) -> String {
    let mut json = String::with_capacity(1024);
    json::object(&mut json, |out| {
        out.text("kind", "preamble");
        out.optional_number("competition_id", competition.map(u64::from));
        out.null("competition_name");
        out.optional_number(
            "fixtures_per_club",
            (!block.rounds.is_empty()).then_some(block.rounds.len() as u64),
        );
        let promotion_byte = |index: usize| block.promotion.map(|quad| u64::from(quad[index]));
        out.optional_number("promotion_places", promotion_byte(0));
        out.optional_number("playoff_places", promotion_byte(1));
        out.optional_number("relegation_places", promotion_byte(3));
        out.array("prize_money", &block.prize_money, |json, value| {
            json.push_str(&value.to_string())
        });
        out.array("rounds", &block.rounds, write_round);
        out.object("unknown", |out| {
            out.optional_number("promotion_byte2", promotion_byte(2));
            for index in 0..16 {
                let code = block.tie_breaks.get(index).copied();
                out.optional_number(&format!("tie_break_{index:02}"), code.map(u64::from));
            }
        });
    });
    json
}

fn write_round(json: &mut String, round: &Round) {
    json::object(json, |out| {
        out.number("number", u64::from(round.number));
        out.optional_date("date", Some(round.date));
        out.number("match_count", u64::from(round.match_count));
        out.object("unknown", |out| {
            out.number("kind", u64::from(round.kind));
            out.number("b5", u64::from(round.b5));
        });
    });
}
