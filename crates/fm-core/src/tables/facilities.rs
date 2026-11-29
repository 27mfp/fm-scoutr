//! The `facilities` table: one club's corporate facilities rating, as its own record stores it.
//!
//! Ported from `fmsave`'s `readers/facilities.py`, quirks included. The rating is a single byte
//! a fixed number of bytes past the **end** of the club's monthly finance chain, so it moves
//! down the record as a career adds months to that chain. An offset counted from the record's
//! head lands on the rating only while the chain holds one particular number of rows, which is
//! how an earlier reading of this format went wrong; this reader locates the chain the way the
//! finance reader does and then steps forward from where that chain ends.
//!
//! **Only a club with a chain has a rating.** The save keeps a series for the clubs of the one or
//! two league nations it tracks, so most of a save's 34,000 clubs yield no row, which is
//! ordinary rather than a fault and is the same population `finances` covers. A club whose
//! record ends before the rating would sit is counted as a club with a series and yields no row.
//!
//! A rating outside the layout's range is reported **exactly as stored**, labelled `unknown`
//! like any unnamed code: blanking it would hide the one measurement that says whether the
//! offset still lands on the rating at all. The same zero is told apart by its surroundings,
//! since a club that never filled the block the rating sits in leaves a run of zeros covering
//! the layout's margin either side of it, which no club storing a rating has. That case ships as
//! a zero too, and is only counted as unset in the report, so the check on the offset is judged
//! on the clubs that do store one.
//!
//! The screen's other facility lines — the stadium and pitch, the training and youth grounds,
//! the academy — are not stored near this byte and are not read at all.

use std::collections::HashMap;
use std::time::Instant;

use crate::ReadSession;
use crate::clubs::ClubSpan;
use crate::container::{Container, Result};
use crate::finances::{self, locate_finance_chain, searched_record};
use crate::info::SaveInfo;
use crate::json;
use crate::layouts::{FacilityByteLayout, fm26, fm27};

/// One club's corporate facilities rating.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubFacilities {
    pub club_uid: u32,
    pub club_name: String,
    /// The stored byte, exactly as the record holds it.
    pub rating: u8,
}

impl ClubFacilities {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `ClubFacilities`.
    ///
    /// A coded value exports as its label and the raw code beside it, which is why the rating
    /// travels twice: the word the game's screen shows, and the number the save stores.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(128);
        json::object(&mut out, |out| {
            out.number("club_uid", u64::from(self.club_uid));
            out.text("club_name", &self.club_name);
            out.text("corporate_facilities", rating_label(self.rating));
            out.number("corporate_facilities_code", u64::from(self.rating));
        });
        out
    }
}

/// The word `fmsave`'s `CorporateFacilities` gives a stored code, its member name lowercased.
///
/// Nineteen of these codes were read off a club's own Facilities screen, one club per code, and
/// the words rise with the number: several numbers share a word, which is what a rating shown as
/// a word rather than a number looks like. Two more, 8 and 14, are named by the codes either
/// side of them, which a screen displayed the same word for, and nothing else is filled in that
/// way. A code above 20 keeps its raw number and reads `unknown`, because a word nobody has seen
/// displayed is silently wrong where a raw number is plainly incomplete.
fn rating_label(rating: u8) -> &'static str {
    match rating {
        0 => "none",
        1 | 2 => "basic",
        3..=5 => "fairly_basic",
        6..=9 => "adequate",
        10..=12 => "average",
        13..=15 => "good",
        16..=20 => "excellent",
        _ => "unknown",
    }
}

/// The facilities table of one save.
pub struct FacilityTable {
    pub facilities: Vec<ClubFacilities>,
    /// Clubs whose record holds a monthly finance chain, rated or not.
    pub clubs_with_series: u32,
    /// Ratings inside the layout's range.
    pub in_range: u32,
    /// Zero ratings sitting in a block the club never filled, so it stores no rating at all.
    pub unset: u32,
    pub section_ms: f64,
    pub clubs_ms: f64,
    pub search_ms: f64,
}

impl FacilityTable {
    /// Every row's JSON line, in club index order.
    pub fn json_lines(&self) -> Vec<String> {
        self.facilities
            .iter()
            .map(ClubFacilities::json_line)
            .collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        let rows = self.facilities.len() as u32;
        format!(
            "{} facilities rating(s) from {} club(s) with a finance series in {:.1} ms: search \
             {:.1} ms, club index {:.1} ms (game_db section {:.1} ms); {} in range, {} unset, \
             {} outside the layout's range",
            rows,
            self.clubs_with_series,
            self.section_ms + self.clubs_ms + self.search_ms,
            self.search_ms,
            self.clubs_ms,
            self.section_ms,
            self.in_range,
            self.unset,
            rows - self.in_range - self.unset,
        )
    }
}

/// The facility layout of a game edition, or None for an edition this reader does not carry.
pub fn facility_layout(major: u16) -> Option<&'static FacilityByteLayout> {
    match major {
        26 => Some(&fm26::FACILITY_BYTE),
        27 => Some(&fm27::FACILITY_BYTE),
        _ => None,
    }
}

/// The facility layout of the save's game, or the error `fm` reports when it carries none.
pub fn facility_layout_for(info: &SaveInfo) -> Result<&'static FacilityByteLayout> {
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(facility_layout)
        .ok_or_else(|| {
            crate::Error::Corrupt(format!(
                "{} is a game this reader carries no facility layout for",
                info.game
            ))
        })
}

/// Whether the `margin` bytes either side of a zero rating, inside the record, are zero too.
fn unset_block(game_db: &[u8], rating_offset: i64, margin: i64, record_end: i64) -> bool {
    let block_end = rating_offset + margin + 1;
    if block_end > record_end.min(game_db.len() as i64) {
        return false;
    }
    let from = usize::try_from(rating_offset - margin).unwrap_or(0);
    let to = block_end as usize;
    game_db
        .get(from..to)
        .is_some_and(|block| block.iter().all(|&byte| byte == 0))
}

/// Read the facilities table of one save.
pub fn read_table(container: &Container, info: &SaveInfo) -> Result<FacilityTable> {
    read_from(&ReadSession::with_rules(container, info, false))
}

pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<FacilityTable> {
    let layout = facility_layout_for(session.info)?;
    let chains = finances::finance_chain_layout_for(session.info)?;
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
    let (lowest_value, highest_value) = layout.value_range;
    let mut facilities = Vec::new();
    let mut clubs_with_series = 0u32;
    let mut in_range = 0u32;
    let mut unset = 0u32;
    for club in &club_read.index.clubs {
        let Some(span) = span_by_club_uid.get(&club.uid).copied() else {
            continue;
        };
        if !searched_record(&span, chains) {
            continue;
        }
        let Some(chain) = locate_finance_chain(game_db, span, chains) else {
            continue;
        };
        clubs_with_series += 1;
        let rating_offset =
            chain.head + chains.row_bytes * i64::from(chain.row_count) + layout.offset_after_chain;
        let record_end = span.record_end.min(game_db.len() as i64);
        if rating_offset >= record_end {
            continue;
        }
        let rating = game_db[rating_offset as usize];
        let code = i64::from(rating);
        if (lowest_value..=highest_value).contains(&code) {
            in_range += 1;
        } else if rating == 0
            && unset_block(game_db, rating_offset, layout.unset_margin, record_end)
        {
            unset += 1;
        }
        facilities.push(ClubFacilities {
            club_uid: club.uid,
            club_name: club.name.clone(),
            rating,
        });
    }
    let search_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(FacilityTable {
        facilities,
        clubs_with_series,
        in_range,
        unset,
        section_ms,
        clubs_ms,
        search_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_up_to_the_last_named_one_carries_its_word() {
        let words: Vec<&str> = (0..=21).map(rating_label).collect();
        assert_eq!(
            words,
            [
                "none",
                "basic",
                "basic",
                "fairly_basic",
                "fairly_basic",
                "fairly_basic",
                "adequate",
                "adequate",
                "adequate",
                "adequate",
                "average",
                "average",
                "average",
                "good",
                "good",
                "good",
                "excellent",
                "excellent",
                "excellent",
                "excellent",
                "excellent",
                "unknown",
            ]
        );
        // A code above the range keeps its raw number rather than taking a word.
        assert_eq!(rating_label(255), "unknown");
    }

    #[test]
    fn a_zero_inside_a_zero_block_is_an_unset_rating() {
        let layout = facility_layout(27).expect("FM27 registers a facility layout");
        let mut record = vec![0u8; 256];
        let rating_offset = 100;
        let record_end = record.len() as i64;
        assert!(unset_block(
            &record,
            rating_offset,
            layout.unset_margin,
            record_end
        ));
        // One byte either side that the club filled makes the zero a rating instead.
        record[rating_offset as usize - layout.unset_margin as usize] = 3;
        assert!(!unset_block(
            &record,
            rating_offset,
            layout.unset_margin,
            record_end
        ));
        // A block that runs past the end of the record says nothing either.
        record[rating_offset as usize - layout.unset_margin as usize] = 0;
        assert!(!unset_block(
            &record,
            rating_offset,
            layout.unset_margin,
            rating_offset + 1
        ));
    }

    #[test]
    fn a_row_exports_the_word_and_the_stored_code() {
        let row = ClubFacilities {
            club_uid: 77,
            club_name: "Argentinos Juniors".to_owned(),
            rating: 9,
        };
        assert_eq!(
            row.json_line(),
            "{\"club_uid\":77,\"club_name\":\"Argentinos Juniors\",\
             \"corporate_facilities\":\"adequate\",\"corporate_facilities_code\":9}"
        );
    }
}
