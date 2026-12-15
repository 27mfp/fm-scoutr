//! The money a club keeps inside its own record, and the search that finds it.
//!
//! Ported from `fmsave`'s `readers/finances.py`, quirks included. Three tables need the search:
//! the monthly snapshots this module reads, the sponsor contracts that follow them
//! (`sponsorships.rs`), and the corporate facilities rating a fixed distance past their end
//! (`facilities.rs`). It lives here because it is the one thing all three need, and because a
//! club record is searched the way the reference searches it: by span, never by scanning the
//! section.
//!
//! A club's record holds a **chain**: a u32 row count four bytes before a tag byte, then that
//! many fixed-size rows. Nothing marks the chain as the club's money, so a candidate is accepted
//! only when the whole chain fits inside the record, its count is inside the layout's range, and
//! every row carries the tag, a balance inside the layout's range, and weekly wage figures no
//! larger than the layout's ceiling. The search resumes past an accepted chain, so a row inside
//! one can never open a chain of its own.
//!
//! A record holding no such chain may still hold a **short** one: a career saved on its first
//! days keeps one or two months, which a count alone cannot tell from a stray tag byte. Those
//! are accepted only when the record holds no longer chain, every row passes the same tests and
//! also balances — its net equal to its total income less its total expenditure, and its income
//! and expenditure excluding transfers each between zero and its total — and money moved in at
//! least one row, since a row of zeros balances whatever bytes it was read from.
//!
//! Only records of at least the layout's minimum byte count are searched at all, which no club
//! holding a chain falls below and which skips most of the section's club records. Most clubs
//! hold no chain: the save keeps a series for the clubs of the one or two league nations it
//! tracks, so an empty result is ordinary rather than a fault.

use std::collections::HashMap;
use std::time::Instant;

use crate::ReadSession;
use crate::bytes::{byte_at, find_bytes, u32_at};
use crate::clubs::ClubSpan;
use crate::container::{Container, Error, Result};
use crate::info::{Date, SaveInfo};
use crate::json;
use crate::layouts::{FinanceChainLayout, SponsorChainLayout, fm26, fm27};

/// The months in a year, for the label a row's month is worked out from.
const MONTHS_PER_YEAR: i64 = 12;

/// The finance chain layout of a game edition, or None for an edition this reader does not
/// carry. Both editions register the same one, which is why the chain itself reads the same
/// wherever a save came from.
pub fn finance_chain_layout(major: u16) -> Option<&'static FinanceChainLayout> {
    match major {
        26 => Some(&fm26::FINANCE_CHAINS),
        27 => Some(&fm27::FINANCE_CHAINS),
        _ => None,
    }
}

/// The finance chain layout of the save's game, or the error `fm` reports when it carries none.
pub fn finance_chain_layout_for(info: &SaveInfo) -> Result<&'static FinanceChainLayout> {
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(finance_chain_layout)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no finance layouts for",
                info.game
            ))
        })
}

/// The sponsor chain layout of a game edition, or None for an edition this reader does not
/// carry. FM27 re-registers FM26's with the labels, the balance word and the day rule a career
/// on that build displays, so the two differ even though they read the same prefix and rows.
pub fn sponsor_chain_layout(major: u16) -> Option<&'static SponsorChainLayout> {
    match major {
        26 => Some(&fm26::SPONSOR_CHAINS),
        27 => Some(&fm27::SPONSOR_CHAINS),
        _ => None,
    }
}

/// The sponsor chain layout of the save's game, or the error `fm` reports when it carries none.
pub fn sponsor_chain_layout_for(info: &SaveInfo) -> Result<&'static SponsorChainLayout> {
    if info.measured_272_read_game_db() {
        return Ok(&fm27::SPONSOR_CHAINS_27_2);
    }
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(sponsor_chain_layout)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no sponsorship layouts for",
                info.game
            ))
        })
}

/// Whether a club record is long enough to be searched for a chain.
///
/// This is the one place the size is judged: the locator and every pass that counts searched
/// records ask here, so the two can never disagree about which records were searched.
pub(crate) fn searched_record(span: &ClubSpan, layout: &FinanceChainLayout) -> bool {
    span.record_end - span.record_start >= layout.minimum_record_bytes
}

/// A chain of monthly snapshots found inside one club record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LocatedChain {
    /// Offset of the first row, which is also where the tag byte sits.
    pub head: i64,
    pub row_count: u32,
    /// How many full-size chains the record holds. More than one has never been measured, and a
    /// short chain is always reported as the one chain found.
    pub chains_found: u32,
}

/// Four bytes read as a signed word. Money here is signed: a club can hold a negative balance,
/// and the same word read unsigned would put it outside every range the layout carries.
fn signed_at(buf: &[u8], at: i64) -> Option<i32> {
    u32_at(buf, at).map(|value| value as i32)
}

/// The days in each month of a common year.
pub(crate) const MONTH_DAYS: [u16; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

pub(crate) fn is_leap(year: u16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub(crate) fn days_in_month(year: u16, month: u8) -> u16 {
    MONTH_DAYS
        .get(usize::from(month.saturating_sub(1)))
        .copied()
        .unwrap_or(0)
        + u16::from(month == 2 && is_leap(year))
}

/// A day count on an arbitrary epoch: only the distance between two of them is used, and the
/// years are counted whole rather than walked because a contract can start years before the save
/// and a career's first month can be years behind its clock.
pub(crate) fn day_number(date: Date) -> i64 {
    let year = i64::from(date.year);
    let leap = is_leap(date.year);
    let mut day_of_year = i64::from(date.day);
    for (index, days) in MONTH_DAYS.iter().enumerate() {
        if index + 1 < usize::from(date.month) {
            day_of_year += i64::from(*days) + i64::from(index == 1 && leap);
        }
    }
    // The leap days of the years before this one, counted from year one.
    let years_before = year - 1;
    365 * years_before + years_before / 4 - years_before / 100 + years_before / 400 + day_of_year
}

/// The day after `date`, which is how the reference asks whether a month has been closed.
fn next_day(date: Date) -> Date {
    if date.day < days_in_month(date.year, date.month) as u8 {
        return Date {
            day: date.day + 1,
            ..date
        };
    }
    if date.month < MONTHS_PER_YEAR as u8 {
        return Date {
            month: date.month + 1,
            day: 1,
            ..date
        };
    }
    Date {
        year: date.year + 1,
        month: 1,
        day: 1,
    }
}

/// The first day of the month each row of a series covers, oldest first.
///
/// The last row is `month_lag` months before the month the save's clock falls in, so with a lag
/// of one it is the month before it — the lag that put a club's two oldest rows on the months its
/// own finances screen labelled them with, and the only lag that does. The game closes a month on
/// its last day, so a clock on that day already holds the month's row and counts as the day after
/// it.
fn month_labels(clock: Date, row_count: u32, month_lag: i64) -> Vec<Date> {
    let after = next_day(clock);
    let closed_by = if after.day == 1 { after } else { clock };
    let last =
        i64::from(closed_by.year) * MONTHS_PER_YEAR + i64::from(closed_by.month) - 1 - month_lag;
    (last - i64::from(row_count) + 1..=last)
        .map(|number| Date {
            // A clock decodes inside the game-date years and a club keeps at most the layout's
            // ceiling of months, so this year is always inside u16 and the fallback never fires.
            year: u16::try_from(number.div_euclid(MONTHS_PER_YEAR)).unwrap_or_default(),
            month: (number.rem_euclid(MONTHS_PER_YEAR) + 1) as u8,
            day: 1,
        })
        .collect()
}

/// One month of one club's money, exactly as its record stores it.
///
/// The sentence each field carries is the reference's, kept because a wrong reading here looks
/// as plausible as a right one: `net_transfers` is positive for a net **spend**, the two weekly
/// figures are per week while every other money field is one month's amount, `balance` is the
/// balance at the **end** of the month, and `transfer_budget_allocated` is not the budget the
/// board allocated — a club's own finances screen showed a budget well above it with almost none
/// of it spent, so what the field is stays unnamed. Nothing here is converted: money is a whole
/// number in the save's base currency, which can differ from the one the game displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChainRow {
    tag: u8,
    balance: i32,
    transfer_allocated: i32,
    transfer_remaining: i32,
    wage_budget: u32,
    wage_payroll: u32,
    income_excluding_transfers: i32,
    net_transfers: i32,
    wage_bill: i32,
    expenditure_excluding_transfers: i32,
    net: i32,
    total_income: i32,
    total_expenditure: i32,
}

/// The fields of the row at `at`, or None when the record's bytes do not reach past it.
///
/// A row that does not fit is not a row the game wrote: the reference's unpack raises here, and
/// a chain whose last row falls outside the section is treated as no chain at all.
fn chain_row(game_db: &[u8], at: i64, layout: &FinanceChainLayout) -> Option<ChainRow> {
    Some(ChainRow {
        tag: byte_at(game_db, at)?,
        balance: signed_at(game_db, at + layout.balance_offset)?,
        transfer_allocated: signed_at(game_db, at + layout.transfer_allocated_offset)?,
        transfer_remaining: signed_at(game_db, at + layout.transfer_remaining_offset)?,
        wage_budget: u32_at(game_db, at + layout.wage_budget_offset)?,
        wage_payroll: u32_at(game_db, at + layout.wage_payroll_offset)?,
        income_excluding_transfers: signed_at(
            game_db,
            at + layout.income_excluding_transfers_offset,
        )?,
        net_transfers: signed_at(game_db, at + layout.net_transfers_offset)?,
        wage_bill: signed_at(game_db, at + layout.wage_bill_offset)?,
        expenditure_excluding_transfers: signed_at(
            game_db,
            at + layout.expenditure_excluding_transfers_offset,
        )?,
        net: signed_at(game_db, at + layout.net_offset)?,
        total_income: signed_at(game_db, at + layout.total_income_offset)?,
        total_expenditure: signed_at(game_db, at + layout.total_expenditure_offset)?,
    })
}

/// Whether every row of `head..chain_end` passes the checks the locator applies.
///
/// `balanced` adds the tests a short chain's count says nothing about, and asks that money moved
/// in at least one row.
fn rows_check_out(
    game_db: &[u8],
    head: i64,
    chain_end: i64,
    layout: &FinanceChainLayout,
    balanced: bool,
) -> bool {
    let (lowest_balance, highest_balance) = layout.balance_range;
    let weekly_maximum = layout.weekly_maximum;
    let mut money_moved = !balanced;
    let mut at = head;
    while at < chain_end {
        let Some(row) = chain_row(game_db, at, layout) else {
            return false;
        };
        if i64::from(row.tag) != layout.tag
            || i64::from(row.balance) < lowest_balance
            || i64::from(row.balance) > highest_balance
            || i64::from(row.wage_budget) > weekly_maximum
            || i64::from(row.wage_payroll) > weekly_maximum
        {
            return false;
        }
        if balanced {
            let income = i64::from(row.total_income);
            let expenditure = i64::from(row.total_expenditure);
            if i64::from(row.net) != income - expenditure
                || !(0..=expenditure).contains(&i64::from(row.expenditure_excluding_transfers))
                || !(0..=income).contains(&i64::from(row.income_excluding_transfers))
            {
                return false;
            }
            money_moved = money_moved || income != 0 || expenditure != 0;
        }
        at += layout.row_bytes;
    }
    money_moved
}

/// The chain of monthly snapshots inside one club record, or None when it holds none.
///
/// A record shorter than the layout's minimum is not searched at all. A full-size chain wins
/// over a short one, and only a record holding no full-size chain falls back to its first short
/// chain, since a count of one or two is evidence of nothing on its own.
pub(crate) fn locate_finance_chain(
    game_db: &[u8],
    span: ClubSpan,
    layout: &FinanceChainLayout,
) -> Option<LocatedChain> {
    if !searched_record(&span, layout) {
        return None;
    }
    // The last span ends where the club scan stopped, which the reference does not assume is
    // inside the section either; every search here is bounded by both.
    let record_end = span.record_end.min(game_db.len() as i64);
    let row_bytes = layout.row_bytes;
    let tag = u8::try_from(layout.tag).ok()?;
    let (lowest_count, highest_count) = layout.count_range;
    let (lowest_short_count, highest_short_count) = layout.short_count_range;
    // The count sits in front of the first row, so the search starts far enough in that a found
    // head always has room for its count inside the record.
    let mut position = span.record_start - layout.count_offset.min(0);
    let mut first_chain: Option<LocatedChain> = None;
    let mut first_short_chain: Option<LocatedChain> = None;
    let mut chains_found = 0;
    while let Some(head) = find_bytes(game_db, &[tag], position, record_end) {
        let Some(row_count) = u32_at(game_db, head + layout.count_offset) else {
            break;
        };
        let chain_end = head + row_bytes * i64::from(row_count);
        if chain_end <= record_end {
            if (lowest_count..=highest_count).contains(&i64::from(row_count)) {
                if rows_check_out(game_db, head, chain_end, layout, false) {
                    chains_found += 1;
                    first_chain.get_or_insert(LocatedChain {
                        head,
                        row_count,
                        chains_found: 0,
                    });
                    // A row inside an accepted chain can never open a chain of its own.
                    position = chain_end;
                    continue;
                }
            } else if first_short_chain.is_none()
                && (lowest_short_count..=highest_short_count).contains(&i64::from(row_count))
                && rows_check_out(game_db, head, chain_end, layout, true)
            {
                first_short_chain = Some(LocatedChain {
                    head,
                    row_count,
                    chains_found: 1,
                });
            }
        }
        position = head + 1;
    }
    let mut located = first_chain.or(first_short_chain)?;
    located.chains_found = chains_found.max(located.chains_found);
    Some(located)
}

/// One club's money in one month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinanceMonth {
    pub club_uid: u32,
    pub club_name: String,
    /// The first day of the month the row covers, worked out from the save's own date.
    pub month: Date,
    pub balance: i32,
    pub transfer_budget_allocated: i32,
    pub transfer_budget_remaining: i32,
    pub wage_budget_weekly: u32,
    pub wage_payroll_weekly: u32,
    pub income_excluding_transfers: i32,
    pub net_transfers: i32,
    pub wage_bill: i32,
    pub net: i32,
    pub expenditure_excluding_transfers: i32,
    pub total_income: i32,
    pub total_expenditure: i32,
}

impl FinanceMonth {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `FinanceMonth`.
    fn json_line(&self) -> String {
        let mut out = String::with_capacity(384);
        json::object(&mut out, |out| {
            out.number("club_uid", u64::from(self.club_uid));
            out.text("club_name", &self.club_name);
            out.optional_date("month", Some(self.month));
            // Money is signed, so every one of these is written rather than left absent.
            out.optional_signed("balance", Some(i64::from(self.balance)));
            out.optional_signed(
                "transfer_budget_allocated",
                Some(i64::from(self.transfer_budget_allocated)),
            );
            out.optional_signed(
                "transfer_budget_remaining",
                Some(i64::from(self.transfer_budget_remaining)),
            );
            out.number("wage_budget_weekly", u64::from(self.wage_budget_weekly));
            out.number("wage_payroll_weekly", u64::from(self.wage_payroll_weekly));
            out.optional_signed(
                "income_excluding_transfers",
                Some(i64::from(self.income_excluding_transfers)),
            );
            out.optional_signed("net_transfers", Some(i64::from(self.net_transfers)));
            out.optional_signed("wage_bill", Some(i64::from(self.wage_bill)));
            out.optional_signed("net", Some(i64::from(self.net)));
            out.optional_signed(
                "expenditure_excluding_transfers",
                Some(i64::from(self.expenditure_excluding_transfers)),
            );
            out.optional_signed("total_income", Some(i64::from(self.total_income)));
            out.optional_signed("total_expenditure", Some(i64::from(self.total_expenditure)));
        });
        out
    }
}

/// The finance table of one save, with what the pass counted.
pub struct FinanceTable {
    pub months: Vec<FinanceMonth>,
    /// Club records long enough to be searched.
    pub records_searched: u32,
    pub clubs_with_series: u32,
    pub clubs_with_two_chains: u32,
    /// Rows whose net is their total income less their total expenditure.
    pub net_identity_rows: u32,
    pub balance_steps: u32,
    /// Steps whose balance is the previous one plus the month's net.
    pub balance_continuous_steps: u32,
    /// Steps whose oldest row stores a balance from before its own month's net.
    pub opening_balance_steps: u32,
    pub expenditure_split_rows: u32,
    pub section_ms: f64,
    pub clubs_ms: f64,
    pub search_ms: f64,
}

impl FinanceTable {
    /// Every row's JSON line, club index order and then oldest month first.
    pub fn json_lines(&self) -> Vec<String> {
        self.months.iter().map(FinanceMonth::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        format!(
            "{} finance months over {} club(s) with a series in {:.1} ms: search {:.1} ms, club \
             index {:.1} ms (game_db section {:.1} ms); {} record(s) searched, {} club(s) with \
             two chains, {} net-identity row(s), {} row(s) splitting expenditure inside its \
             total, {} balance step(s) of which {} continue and {} open a series",
            self.months.len(),
            self.clubs_with_series,
            self.section_ms + self.clubs_ms + self.search_ms,
            self.search_ms,
            self.clubs_ms,
            self.section_ms,
            self.records_searched,
            self.clubs_with_two_chains,
            self.net_identity_rows,
            self.expenditure_split_rows,
            self.balance_steps,
            self.balance_continuous_steps,
            self.opening_balance_steps,
        )
    }
}

/// Read the finances table of one save.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<FinanceTable> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<FinanceTable> {
    let layout = finance_chain_layout_for(session.info)?;
    // The month each row covers is worked out from the clock, not stored, so a save whose clock
    // does not read cannot be dated at all: no row here would have a month to carry.
    let Some(clock) = session.info.game_date else {
        return Err(Error::Corrupt(
            "the save's in-game date is unreadable, so the month each finance row covers \
             cannot be worked out"
                .into(),
        ));
    };
    let database = session.game_db()?;
    let section_ms = database.elapsed_ms;
    let game_db = database.bytes.as_slice();
    let club_read = session.clubs()?;
    let clubs_ms = club_read.total_ms;
    let started = Instant::now();

    let span_by_club_uid: HashMap<u32, ClubSpan> = club_read
        .index
        .record_spans
        .iter()
        .map(|span| (span.club_uid, *span))
        .collect();
    let mut months = Vec::new();
    let mut records_searched = 0u32;
    let mut clubs_with_series = 0u32;
    let mut clubs_with_two_chains = 0u32;
    let mut net_identity_rows = 0u32;
    let mut balance_steps = 0u32;
    let mut balance_continuous_steps = 0u32;
    let mut opening_balance_steps = 0u32;
    let mut expenditure_split_rows = 0u32;
    for club in &club_read.index.clubs {
        let Some(span) = span_by_club_uid.get(&club.uid).copied() else {
            continue;
        };
        if !searched_record(&span, layout) {
            continue;
        }
        records_searched += 1;
        let Some(chain) = locate_finance_chain(game_db, span, layout) else {
            continue;
        };
        clubs_with_series += 1;
        if chain.chains_found > 1 {
            clubs_with_two_chains += 1;
        }
        let labels = month_labels(clock, chain.row_count, layout.month_lag);
        let mut previous: Option<ChainRow> = None;
        let mut previous_net = 0i32;
        for (step, (month, ordinary)) in labels.into_iter().zip(0..chain.row_count).enumerate() {
            let at = chain.head + layout.row_bytes * i64::from(ordinary);
            let row = chain_row(game_db, at, layout).expect("a located chain's rows read whole");
            let income = i64::from(row.total_income);
            let expenditure = i64::from(row.total_expenditure);
            if i64::from(row.net) == income - expenditure {
                net_identity_rows += 1;
            }
            if (0..=expenditure).contains(&i64::from(row.expenditure_excluding_transfers)) {
                expenditure_split_rows += 1;
            }
            if let Some(before) = previous {
                balance_steps += 1;
                let balance = i64::from(row.balance);
                if balance == i64::from(before.balance) + i64::from(row.net) {
                    balance_continuous_steps += 1;
                } else if step == 1
                    && balance
                        == i64::from(before.balance) + i64::from(previous_net) + i64::from(row.net)
                {
                    // The oldest row holds an opening balance, before its own month's net.
                    balance_continuous_steps += 1;
                    opening_balance_steps += 1;
                }
            }
            months.push(FinanceMonth {
                club_uid: club.uid,
                club_name: club.name.clone(),
                month,
                balance: row.balance,
                transfer_budget_allocated: row.transfer_allocated,
                transfer_budget_remaining: row.transfer_remaining,
                wage_budget_weekly: row.wage_budget,
                wage_payroll_weekly: row.wage_payroll,
                income_excluding_transfers: row.income_excluding_transfers,
                net_transfers: row.net_transfers,
                wage_bill: row.wage_bill,
                net: row.net,
                expenditure_excluding_transfers: row.expenditure_excluding_transfers,
                total_income: row.total_income,
                total_expenditure: row.total_expenditure,
            });
            previous = Some(row);
            previous_net = row.net;
        }
    }
    let search_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(FinanceTable {
        months,
        records_searched,
        clubs_with_series,
        clubs_with_two_chains,
        net_identity_rows,
        balance_steps,
        balance_continuous_steps,
        opening_balance_steps,
        expenditure_split_rows,
        section_ms,
        clubs_ms,
        search_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> &'static FinanceChainLayout {
        // Both editions register the same chain layout.
        &fm27::FINANCE_CHAINS
    }

    /// One row as the game stores it: a tag, a balance, both weekly figures, a month's income
    /// and expenditure, and the two excluding transfers, inside their totals.
    fn write_row(buf: &mut [u8], at: i64, income: i32, expenditure: i32) {
        let at = at as usize;
        let layout = layout();
        buf[at] = layout.tag as u8;
        let mut put = |offset: i64, value: i32| {
            let at = at + offset as usize;
            buf[at..at + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(layout.balance_offset, 1_000);
        put(layout.wage_budget_offset, 100);
        put(layout.wage_payroll_offset, 50);
        put(layout.income_excluding_transfers_offset, income / 2);
        put(
            layout.expenditure_excluding_transfers_offset,
            expenditure / 2,
        );
        put(layout.net_offset, income - expenditure);
        put(layout.total_income_offset, income);
        put(layout.total_expenditure_offset, expenditure);
    }

    /// A club record holding one chain of `months` rows at `head`, plus room to spare.
    fn chain_record(head: i64, months: u32, income: i32, expenditure: i32) -> Vec<u8> {
        let layout = layout();
        // A record the locator will search: at least the layout's minimum, plus the chain.
        let chain_end = head + layout.row_bytes * (i64::from(months) + 2);
        let mut buf = vec![0u8; chain_end.max(layout.minimum_record_bytes + 512) as usize];
        let count_at = (head + layout.count_offset) as usize;
        buf[count_at..count_at + 4].copy_from_slice(&months.to_le_bytes());
        for month in 0..i64::from(months) {
            write_row(
                &mut buf,
                head + layout.row_bytes * month,
                income,
                expenditure,
            );
        }
        buf
    }

    fn span(buf: &[u8]) -> ClubSpan {
        ClubSpan {
            club_uid: 7,
            record_start: 0,
            record_end: buf.len() as i64,
            team_list_end: None,
        }
    }

    fn locate(buf: &[u8]) -> Option<LocatedChain> {
        locate_finance_chain(buf, span(buf), layout())
    }

    #[test]
    fn a_full_size_chain_is_found_at_its_tag() {
        let buf = chain_record(200, 3, 500, 200);
        assert_eq!(
            locate(&buf),
            Some(LocatedChain {
                head: 200,
                row_count: 3,
                chains_found: 1
            })
        );
    }

    #[test]
    fn a_record_too_short_to_hold_a_chain_is_not_searched() {
        let buf = chain_record(200, 3, 500, 200);
        let short = ClubSpan {
            record_end: layout().minimum_record_bytes - 1,
            ..span(&buf)
        };
        assert_eq!(locate_finance_chain(&buf, short, layout()), None);
    }

    #[test]
    fn a_short_chain_counts_only_when_it_balances_and_money_moved() {
        // One or two months are what a career saved on its first days keeps.
        let balanced = chain_record(200, 2, 500, 200);
        assert_eq!(
            locate(&balanced),
            Some(LocatedChain {
                head: 200,
                row_count: 2,
                chains_found: 1
            })
        );
        // A row that does not balance is not a short chain.
        let mut broken = chain_record(200, 2, 500, 200);
        let net_at = (200 + layout().net_offset) as usize;
        broken[net_at..net_at + 4].copy_from_slice(&7i32.to_le_bytes());
        assert_eq!(locate(&broken), None);
        // A row of zeros balances whatever bytes it was read from, so nothing moved.
        let idle = chain_record(200, 2, 0, 0);
        assert_eq!(locate(&idle), None);
    }

    #[test]
    fn a_row_outside_the_layouts_ranges_takes_the_chain_with_it() {
        let mut buf = chain_record(200, 4, 500, 200);
        // Row 2's balance is outside the range the layout carries for money.
        let balance_at = (200 + layout().row_bytes * 2 + layout().balance_offset) as usize;
        buf[balance_at..balance_at + 4].copy_from_slice(&(-500_000_000i32).to_le_bytes());
        assert_eq!(locate(&buf), None);
        // A weekly figure above the layout's ceiling is not a wage the game stores either.
        let mut wagey = chain_record(200, 4, 500, 200);
        let payroll_at = (200 + layout().wage_payroll_offset) as usize;
        wagey[payroll_at..payroll_at + 4]
            .copy_from_slice(&(layout().weekly_maximum as u32 + 1).to_le_bytes());
        assert_eq!(locate(&wagey), None);
    }

    #[test]
    fn a_tag_byte_outside_a_chain_does_not_hide_the_chain() {
        // A stray tag byte with a count too large to fit ends that candidate, not the search.
        let mut buf = chain_record(200, 3, 500, 200);
        buf[20] = layout().tag as u8;
        buf[16..20].copy_from_slice(&999u32.to_le_bytes());
        assert_eq!(
            locate(&buf),
            Some(LocatedChain {
                head: 200,
                row_count: 3,
                chains_found: 1
            })
        );
    }

    #[test]
    fn a_month_closes_on_its_last_day() {
        let date = |year, month, day| Date { year, month, day };
        assert_eq!(next_day(date(2026, 6, 15)), date(2026, 6, 16));
        assert_eq!(next_day(date(2026, 6, 30)), date(2026, 7, 1));
        assert_eq!(next_day(date(2027, 12, 31)), date(2028, 1, 1));
        // The leap day exists in a leap year and not otherwise.
        assert_eq!(next_day(date(2028, 2, 28)), date(2028, 2, 29));
        assert_eq!(next_day(date(2027, 2, 28)), date(2027, 3, 1));
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(days_in_month(2027, 2), 28);
    }

    #[test]
    fn the_last_row_is_the_month_before_the_clocks_month() {
        let date = |year, month, day| Date { year, month, day };
        // A lag of one puts the last row on the month before the clock's.
        assert_eq!(
            month_labels(date(2026, 6, 15), 3, 1),
            [date(2026, 3, 1), date(2026, 4, 1), date(2026, 5, 1)]
        );
        // A clock on a month's last day already holds that month's row, so it counts as the day
        // after: the last row is that same month.
        assert_eq!(
            month_labels(date(2026, 6, 30), 2, 1),
            [date(2026, 5, 1), date(2026, 6, 1)]
        );
        // A lag of zero makes the last row the clock's own month.
        assert_eq!(month_labels(date(2026, 6, 15), 1, 0), [date(2026, 6, 1)]);
        // A series can start in an earlier year.
        assert_eq!(
            month_labels(date(2026, 1, 2), 3, 1),
            [date(2025, 10, 1), date(2025, 11, 1), date(2025, 12, 1)]
        );
    }

    #[test]
    fn a_month_exports_every_whole_number_it_carries() {
        let row = FinanceMonth {
            club_uid: 77,
            club_name: "Argentinos Juniors".to_owned(),
            month: Date {
                year: 2026,
                month: 6,
                day: 1,
            },
            balance: 3_481_069,
            transfer_budget_allocated: 1_298_586,
            transfer_budget_remaining: 1_298_586,
            wage_budget_weekly: 106_681,
            wage_payroll_weekly: 91_027,
            income_excluding_transfers: 1_255_285,
            net_transfers: 0,
            wage_bill: 0,
            net: 1_118_726,
            expenditure_excluding_transfers: 136_559,
            total_income: 1_255_285,
            total_expenditure: 136_559,
        };
        assert_eq!(
            row.json_line(),
            "{\"club_uid\":77,\"club_name\":\"Argentinos Juniors\",\"month\":\"2026-06-01\",\
             \"balance\":3481069,\"transfer_budget_allocated\":1298586,\
             \"transfer_budget_remaining\":1298586,\"wage_budget_weekly\":106681,\
             \"wage_payroll_weekly\":91027,\"income_excluding_transfers\":1255285,\
             \"net_transfers\":0,\"wage_bill\":0,\"net\":1118726,\
             \"expenditure_excluding_transfers\":136559,\"total_income\":1255285,\
             \"total_expenditure\":136559}"
        );
    }
}
