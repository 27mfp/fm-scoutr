//! The money a club keeps inside its own record, and the search that finds it.
//!
//! Ported from `fmsave`'s `readers/finances.py`, quirks included. Three readers need the search:
//! a club's monthly snapshots and the sponsor contracts that follow them (`finances.rs` and
//! `sponsorships.rs`), and the corporate facilities rating a fixed distance past the end of the
//! snapshots (`facilities.rs`). It lives here because it is the one thing all three need, and
//! because a club record is searched the way the reference searches it: by span, never by
//! scanning the section.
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

use crate::bytes::{byte_at, find_bytes, u32_at};
use crate::clubs::ClubSpan;
use crate::container::{Error, Result};
use crate::info::SaveInfo;
use crate::layouts::{fm26, fm27, FinanceChainLayout, SponsorChainLayout};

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
}

/// Four bytes read as a signed word. Money here is signed: a club can hold a negative balance,
/// and the same word read unsigned would put it outside every range the layout carries.
fn signed_at(buf: &[u8], at: i64) -> Option<i32> {
    u32_at(buf, at).map(|value| value as i32)
}

/// The fields a chain row is judged by: the tag, the balance, the two weekly figures and the
/// four that have to balance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChainRow {
    tag: u8,
    balance: i32,
    wage_budget: u32,
    wage_payroll: u32,
    income_excluding_transfers: i32,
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
        wage_budget: u32_at(game_db, at + layout.wage_budget_offset)?,
        wage_payroll: u32_at(game_db, at + layout.wage_payroll_offset)?,
        income_excluding_transfers: signed_at(game_db, at + layout.income_excluding_transfers_offset)?,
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
    while let Some(head) = find_bytes(game_db, &[tag], position, record_end) {
        let Some(row_count) = u32_at(game_db, head + layout.count_offset) else {
            break;
        };
        let chain_end = head + row_bytes * i64::from(row_count);
        if chain_end <= record_end {
            if (lowest_count..=highest_count).contains(&i64::from(row_count)) {
                if rows_check_out(game_db, head, chain_end, layout, false) {
                    first_chain.get_or_insert(LocatedChain { head, row_count });
                    // A row inside an accepted chain can never open a chain of its own.
                    position = chain_end;
                    continue;
                }
            } else if first_short_chain.is_none()
                && (lowest_short_count..=highest_short_count).contains(&i64::from(row_count))
                && rows_check_out(game_db, head, chain_end, layout, true)
            {
                first_short_chain = Some(LocatedChain { head, row_count });
            }
        }
        position = head + 1;
    }
    first_chain.or(first_short_chain)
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
        put(layout.expenditure_excluding_transfers_offset, expenditure / 2);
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
            write_row(&mut buf, head + layout.row_bytes * month, income, expenditure);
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
                row_count: 3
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
                row_count: 2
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
                row_count: 3
            })
        );
    }
}
