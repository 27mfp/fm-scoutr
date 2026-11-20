//! Run the independent record readers over one bounded stream of Zstandard frames.

use std::collections::HashSet;

use crate::competition_rules::blocks::{RulesBlock, RulesScan};
use crate::container::{Container, RegionBounds, Result};
use crate::layouts::{FixtureCalendarLayout, RulesPreambleLayout};
use crate::league_tables::blocks::{Block, TableScan};

use super::calendar::{
    CacheState, CacheStep, Continuation, FixtureScan, RawFixture, RawFixtureContinuation,
    RawFixturePresence, RawFixtureScore, collect_fixture_records,
};
use super::results::{RawStageResult, ResultScan, collect_results};
use super::{FixtureLayouts, SPAN_REGION};

/// How much of one window is carried into the next. A record and the counted packet before it
/// can straddle a frame boundary, and this is longer than either of them can be.
const CARRY_OVER_BYTES: usize = 65_536;

/// What one streamed pass over the span found that this table needs.
pub(super) struct SpanRecords {
    pub(super) fixtures: Vec<RawFixture>,
    pub(super) continuations: Vec<RawFixtureContinuation>,
    pub(super) presence: Vec<RawFixturePresence>,
    pub(super) scores: Vec<RawFixtureScore>,
    pub(super) cache_offsets: HashSet<i64>,
    pub(super) table_blocks: Vec<Block>,
    pub(super) rules_blocks: Vec<RulesBlock>,
    pub(super) results: Vec<RawStageResult>,
    pub(super) fixtures_considered: u64,
    pub(super) results_considered: u64,
    pub(super) frame_count: usize,
    pub(super) span_bytes: u64,
}

/// One streamed pass over the span's frames, keeping only what the calendar needs.
pub(super) fn scan_span(
    container: &Container,
    layouts: &FixtureLayouts,
    clock_year: u16,
    rules: Option<&RulesPreambleLayout>,
) -> Result<SpanRecords> {
    let mut state = SpanState {
        scan: FixtureScan::new(layouts.calendar, clock_year)?,
        table_scan: TableScan::new(layouts.tables)?,
        result_scan: ResultScan::new(layouts.results)?,
        rules_scan: rules.map(RulesScan::new),
        layout: layouts.calendar,
        clock_year,
        continuation: Continuation::EMPTY,
        cache_states: Vec::new(),
        records: SpanRecords {
            fixtures: Vec::new(),
            continuations: Vec::new(),
            presence: Vec::new(),
            scores: Vec::new(),
            cache_offsets: HashSet::new(),
            table_blocks: Vec::new(),
            rules_blocks: Vec::new(),
            results: Vec::new(),
            fixtures_considered: 0,
            results_considered: 0,
            frame_count: 0,
            span_bytes: 0,
        },
        carry: Vec::new(),
        window_origin: 0,
        tables_considered_to: -1,
        fixtures_considered_to: -1,
        results_considered_to: -1,
    };
    for frame in container.region_frames(SPAN_REGION, RegionBounds::default())? {
        state.push_frame(&frame?);
    }
    if let Some(scan) = &mut state.rules_scan {
        scan.collect(
            &state.carry,
            state.window_origin,
            0,
            true,
            &mut state.records.rules_blocks,
        );
    }
    Ok(state.records)
}

/// The streaming state of one span pass: the carry between windows and every high-water mark.
///
/// Four scans share one pass because each of them reads the same frames and only one of them
/// needs a buffered region. What survives a window is scalar: the carry, one high-water mark per
/// scan, the continuation's cursors and the caches that have not closed yet.
struct SpanState<'a> {
    scan: FixtureScan<'a>,
    table_scan: TableScan<'a>,
    result_scan: ResultScan<'a>,
    rules_scan: Option<RulesScan<'a>>,
    layout: &'a FixtureCalendarLayout,
    clock_year: u16,
    continuation: Continuation,
    cache_states: Vec<CacheState>,
    records: SpanRecords,
    carry: Vec<u8>,
    window_origin: i64,
    tables_considered_to: i64,
    fixtures_considered_to: i64,
    results_considered_to: i64,
}

impl SpanState<'_> {
    /// Scan one window: the carry of the frames before it plus this frame.
    fn push_frame(&mut self, frame: &[u8]) {
        let mut window = Vec::with_capacity(self.carry.len() + frame.len());
        window.extend_from_slice(&self.carry);
        window.extend_from_slice(frame);
        let carry_length = self.carry.len();
        let origin = self.window_origin;
        self.records.frame_count += 1;
        self.records.span_bytes += frame.len() as u64;

        let first_new_fixture = self.records.fixtures.len();
        self.records.fixtures_considered += collect_fixture_records(
            &window,
            origin,
            carry_length.saturating_sub(self.scan.search_back_bytes),
            &self.scan,
            &mut self.fixtures_considered_to,
            &mut self.records.fixtures,
        );
        let anchors: Vec<RawFixture> = self.records.fixtures[first_new_fixture..].to_vec();
        for anchor in &anchors {
            let closed = self.continuation.advance(
                &window,
                origin,
                &self.scan,
                self.layout,
                self.clock_year,
                Some(anchor.span_offset),
            );
            if closed && !self.continuation.pending.is_empty() {
                self.records.continuations.push(RawFixtureContinuation {
                    left_offset: self.continuation.left.unwrap_or_default(),
                    right_offset: anchor.span_offset,
                    fixtures: std::mem::take(&mut self.continuation.pending),
                });
            }
            if closed {
                self.records
                    .scores
                    .append(&mut self.continuation.pending_scores);
                self.records
                    .presence
                    .append(&mut self.continuation.pending_presence);
            }
            // The walk resumes from this anchor, so the record just read is what it frames
            // the next stretch from.
            self.continuation.reset(Some(anchor));
        }
        // Advance on every frame, including frames without a new anchor: only scalar cursors
        // and provisional records survive the next frame.
        self.continuation.advance(
            &window,
            origin,
            &self.scan,
            self.layout,
            self.clock_year,
            None,
        );

        let first_new_block = self.records.table_blocks.len();
        self.table_scan.collect(
            &window,
            origin,
            carry_length.saturating_sub(self.table_scan.longest_block.max(0) as usize),
            &mut self.tables_considered_to,
            &mut self.records.table_blocks,
        );
        for block in &self.records.table_blocks[first_new_block..] {
            let Some(rounds) = block.content.rounds_per_venue else {
                // A block without match rows has no known end for a cache to follow.
                continue;
            };
            let block_end = block.span_offset
                + self.table_scan.layout.matches_offset
                + self.table_scan.layout.row_bytes * 2 * i64::from(rounds);
            self.cache_states.push(CacheState::new(
                block_end,
                block_end + self.layout.cluster_gap_bytes,
            ));
        }
        let mut pending = Vec::new();
        for mut cache in self.cache_states.drain(..) {
            match cache.advance(&window, origin, self.layout) {
                CacheStep::Pending => pending.push(cache),
                CacheStep::Finished(offsets) => {
                    self.records.cache_offsets.extend(offsets);
                }
            }
        }
        self.cache_states = pending;

        if let Some(scan) = &mut self.rules_scan {
            scan.collect(
                &window,
                origin,
                carry_length.saturating_sub(scan.search_back_bytes),
                false,
                &mut self.records.rules_blocks,
            );
        }

        self.records.results_considered += collect_results(
            &window,
            origin,
            carry_length.saturating_sub(self.result_scan.layout.record_bytes as usize),
            &self.result_scan,
            &mut self.results_considered_to,
            &mut self.records.results,
        );

        let window_end = origin + window.len() as i64;
        if window.len() > CARRY_OVER_BYTES {
            self.carry.clear();
            self.carry
                .extend_from_slice(&window[window.len() - CARRY_OVER_BYTES..]);
        } else {
            self.carry = window;
        }
        self.window_origin = window_end - self.carry.len() as i64;
    }
}
