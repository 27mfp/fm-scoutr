//! The `transfer_windows` table: when each transfer window opens and closes in a season.
//!
//! Ported from `fmsave`'s `readers/rules.py` and `rules.py`'s `TransferWindow`, quirks included.
//! A window is database content rather than career state, so every save made from one installed
//! database holds the same windows whatever has happened in the career. The dates are
//! season-relative, so each row carries an offset from the season's start year rather than a
//! calendar date, and **a window has no name of its own**: the description strings near some
//! records belong to other things, so none of them is attached here.
//!
//! A window is found by its start-date sub-list, whose own stored bytes are the layout's marker.
//! From each hit the reader walks tagged values forward for at most the layout's window bytes and
//! collects the start and end sub-lists, each carrying a day, a month and a year, and then the
//! closing time that ends the record. A sub-list holds more members than its three dates (an id
//! and a day-of-week among them, and the day-of-week is sometimes the nil type), so nothing is
//! counted down: the date tags seen while a sub-list is open belong to it, and the next sub-list
//! or the closing time closes it.
//!
//! **The closing time is what makes a window a window.** The date tags alone are shared by many
//! kinds of record in this stream: on the saves measured over a thousand start-date sub-lists
//! carry a complete date pair and only 54 of them also carry a closing time. A candidate without
//! one is not a window and is not counted as a failure; one that has a closing time but no
//! complete date pair is counted as incomplete and dropped whole, because a half-read window
//! would look exactly like a good one.
//!
//! **A save holds more rows than it has distinct windows**: on the saves measured 54 rows hold 22
//! distinct windows, and the repeats are equal in every field this reader carries. Nothing
//! inside a window record tells one copy from another, so the repeats are kept as stored rather
//! than collapsed here.

use std::time::Instant;

use crate::ReadSession;
use crate::container::{Container, Error, Result};
use crate::info::SaveInfo;
use crate::json;
use crate::layouts::{TaggedStreamLayout, TransferWindowLayout, fm26, fm27};
use crate::scan::for_each_match;
use crate::tagged::for_each_tagged;

/// One transfer window, as the rules database stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferWindow {
    pub start_day: u32,
    pub start_month: u32,
    /// The stored start year less the layout's season base: 0 for the season's own start year.
    pub start_season_year_offset: i64,
    pub end_day: u32,
    pub end_month: u32,
    pub end_season_year_offset: i64,
    /// The closing time, whose meaning has not been established.
    pub close_time: u32,
    /// The window's type code, when its record carries one.
    pub window_type: Option<u32>,
}

impl TransferWindow {
    /// One JSON object, the shape `fmsave.export.record_to_dict` gives a `TransferWindow`.
    pub fn json_line(&self) -> String {
        let mut out = String::with_capacity(192);
        json::object(&mut out, |out| {
            out.number("start_day", u64::from(self.start_day));
            out.number("start_month", u64::from(self.start_month));
            out.signed("start_season_year_offset", self.start_season_year_offset);
            out.number("end_day", u64::from(self.end_day));
            out.number("end_month", u64::from(self.end_month));
            out.signed("end_season_year_offset", self.end_season_year_offset);
            out.object("unknown", |unknown| {
                unknown.number("close_time", u64::from(self.close_time));
                // The reference ships every key its record declares, so a window whose record
                // carries no type still holds the key, as null.
                unknown.optional_number("window_type", self.window_type.map(u64::from));
            });
        });
        out
    }
}

/// The transfer windows of one save.
pub struct TransferWindowTable {
    pub windows: Vec<TransferWindow>,
    /// How many start-date sub-lists the section held, whether or not they were windows.
    pub markers: u32,
    /// How many of those carried a closing time but no complete date pair.
    pub incomplete: u32,
    pub section_ms: f64,
    pub scan_ms: f64,
}

impl TransferWindowTable {
    pub fn json_lines(&self) -> Vec<String> {
        self.windows.iter().map(TransferWindow::json_line).collect()
    }

    /// The one-line report `fm` prints to stderr.
    pub fn summary(&self) -> String {
        format!(
            "{} transfer windows from {} start-date markers ({} incomplete) in {:.1} ms: scan \
             {:.1} ms (game_db section {:.1} ms)",
            self.windows.len(),
            self.markers,
            self.incomplete,
            self.section_ms + self.scan_ms,
            self.scan_ms,
            self.section_ms,
        )
    }
}

/// The two layouts a window read needs, for one game edition.
#[derive(Debug, Clone, Copy)]
pub struct WindowLayouts {
    pub windows: &'static TransferWindowLayout,
    pub tagged: &'static TaggedStreamLayout,
}

/// The layouts of a game edition, or None for an edition this reader does not carry.
pub fn window_layouts(major: u16) -> Option<WindowLayouts> {
    match major {
        26 => Some(WindowLayouts {
            windows: &fm26::TRANSFER_WINDOWS,
            tagged: &fm26::TAGGED_STREAM,
        }),
        27 => Some(WindowLayouts {
            windows: &fm27::TRANSFER_WINDOWS,
            tagged: &fm27::TAGGED_STREAM,
        }),
        _ => None,
    }
}

/// The layouts of the save's game, or the error `fm` reports when it carries none.
pub fn window_layouts_for(info: &SaveInfo) -> Result<WindowLayouts> {
    info.game
        .strip_prefix("FM")
        .and_then(|major| major.parse::<u16>().ok())
        .and_then(window_layouts)
        .ok_or_else(|| {
            Error::Corrupt(format!(
                "{} is a game this reader carries no transfer-window layout for",
                info.game
            ))
        })
}
/// One candidate sub-list's three dates, as they are decoded.
#[derive(Debug, Clone, Copy, Default)]
struct Dates {
    day: Option<u32>,
    month: Option<u32>,
    year: Option<u32>,
}

impl Dates {
    /// The day, month and season-relative year, or None when a date is missing or out of range.
    fn season_dates(&self, layout: &TransferWindowLayout) -> Option<(u32, u32, i64)> {
        let (day, month, year) = (self.day?, self.month?, self.year?);
        let (lowest_day, highest_day) = layout.day_range;
        let (lowest_month, highest_month) = layout.month_range;
        let (lowest_year, highest_year) = layout.year_range;
        if !(lowest_day..=highest_day).contains(&i64::from(day))
            || !(lowest_month..=highest_month).contains(&i64::from(month))
            || !(lowest_year..=highest_year).contains(&i64::from(year))
        {
            return None;
        }
        Some((day, month, i64::from(year) - layout.season_year_base))
    }
}

/// Which sub-list a date tag is being read into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenGroup {
    Start,
    End,
}

/// One candidate: the window it decodes to, and whether it carried a closing time.
fn decode_window(
    game_db: &[u8],
    marker_offset: usize,
    layouts: &WindowLayouts,
) -> (Option<TransferWindow>, bool) {
    let layout = layouts.windows;
    let scan_end = (marker_offset as i64 + layout.window_scan_bytes).min(game_db.len() as i64);
    let mut start_group: Option<Dates> = None;
    let mut end_group: Option<Dates> = None;
    let mut open: Option<OpenGroup> = None;
    let mut close_time: Option<u32> = None;
    let mut window_type: Option<u32> = None;
    for_each_tagged(
        game_db,
        marker_offset as i64,
        scan_end,
        layouts.tagged,
        &mut |tagged| {
            if i64::from(tagged.kind) == layouts.tagged.list_type
                && (tagged.is(layout.start_tag) || tagged.is(layout.end_tag))
            {
                if tagged.is(layout.start_tag) {
                    start_group = Some(Dates::default());
                    open = Some(OpenGroup::Start);
                } else {
                    end_group = Some(Dates::default());
                    open = Some(OpenGroup::End);
                }
                return true;
            }
            let Some(value) = tagged.number() else {
                return true;
            };
            if tagged.is(layout.window_type_tag) {
                window_type = Some(value);
            } else if tagged.is(layout.close_time_tag) {
                close_time = Some(value);
                return false;
            } else if let Some(which) = open {
                let group = match which {
                    OpenGroup::Start => start_group.as_mut(),
                    OpenGroup::End => end_group.as_mut(),
                };
                if let Some(group) = group {
                    if tagged.is(layout.day_tag) {
                        group.day = Some(value);
                    } else if tagged.is(layout.month_tag) {
                        group.month = Some(value);
                    } else if tagged.is(layout.year_tag) {
                        group.year = Some(value);
                    }
                }
            }
            true
        },
    );
    let Some(close_time) = close_time else {
        return (None, false);
    };
    let (Some(start), Some(end)) = (start_group, end_group) else {
        return (None, true);
    };
    let (Some(opens), Some(closes)) = (start.season_dates(layout), end.season_dates(layout)) else {
        return (None, true);
    };
    (
        Some(TransferWindow {
            start_day: opens.0,
            start_month: opens.1,
            start_season_year_offset: opens.2,
            end_day: closes.0,
            end_month: closes.1,
            end_season_year_offset: closes.2,
            close_time,
            window_type,
        }),
        true,
    )
}

/// Read every transfer window one save's rules database holds, in stored order.
pub(crate) fn read_from(session: &ReadSession<'_>) -> Result<TransferWindowTable> {
    let layouts = window_layouts_for(session.info)?;
    let database = session.game_db()?;
    let section_ms = database.elapsed_ms;
    let game_db = database.bytes.as_slice();
    let started = Instant::now();
    let mut windows = Vec::new();
    let mut markers = 0u32;
    let mut incomplete = 0u32;
    for_each_match(
        game_db,
        layouts.windows.marker,
        0,
        game_db.len(),
        &mut |offset| {
            markers += 1;
            match decode_window(game_db, offset, &layouts) {
                (Some(window), _) => windows.push(window),
                (None, true) => incomplete += 1,
                (None, false) => {}
            }
            true
        },
    );
    Ok(TransferWindowTable {
        windows,
        markers,
        incomplete,
        section_ms,
        scan_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

/// Read the transfer windows of a save from its container, without a shared session.
pub fn read(container: &Container, info: &SaveInfo) -> Result<TransferWindowTable> {
    read_from(&ReadSession::with_rules(container, info, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layouts() -> WindowLayouts {
        window_layouts(27).unwrap()
    }

    /// One tagged record: the tag stored reversed, the separator, the type, then the value.
    fn record(buf: &mut Vec<u8>, tag: &str, kind: u8, value: &[u8]) {
        buf.extend(tag.as_bytes().iter().rev());
        buf.push(1);
        buf.push(kind);
        buf.extend_from_slice(value);
    }

    fn date_records(buf: &mut Vec<u8>, day: u8, month: u8, year: u16) {
        // The u8 and u16 type bytes come from the layout, so the fixture uses the same encoding
        // the walk reads.
        let tagged = &fm27::TAGGED_STREAM;
        record(buf, "dyom", tagged.u8_types[0] as u8, &[day]);
        record(buf, "mont", tagged.u8_types[0] as u8, &[month]);
        record(buf, "year", tagged.u16_types[0] as u8, &year.to_le_bytes());
    }

    fn list_header(buf: &mut Vec<u8>, tag: &str, members: u32) {
        let tagged = &fm27::TAGGED_STREAM;
        record(buf, tag, tagged.list_type as u8, &members.to_le_bytes());
    }

    /// A window record: the start sub-list, its dates, the end sub-list, its dates, then the
    /// closing time and an optional type.
    fn window_record(close_time: Option<u16>, window_type: Option<u8>) -> Vec<u8> {
        let mut buf = Vec::new();
        list_header(&mut buf, "stdt", 4);
        date_records(&mut buf, 26, 1, 2000);
        list_header(&mut buf, "endt", 4);
        date_records(&mut buf, 26, 3, 2000);
        // The type precedes the closing time in a stored record, and the closing time ends the
        // walk, so a type written after it is never read.
        if let Some(window_type) = window_type {
            record(
                &mut buf,
                "wnty",
                fm27::TAGGED_STREAM.u8_types[0] as u8,
                &[window_type],
            );
        }
        if let Some(close_time) = close_time {
            record(
                &mut buf,
                "wnCT",
                fm27::TAGGED_STREAM.u16_types[0] as u8,
                &close_time.to_le_bytes(),
            );
        }
        buf
    }

    #[test]
    fn a_window_needs_its_closing_time() {
        let buf = window_record(Some(2400), Some(1));
        let (window, carried) = decode_window(&buf, 0, &layouts());
        let window = window.expect("a window");
        assert!(carried);
        assert_eq!(window.start_day, 26);
        assert_eq!(window.start_month, 1);
        assert_eq!(window.start_season_year_offset, 0);
        assert_eq!(window.end_month, 3);
        assert_eq!(window.close_time, 2400);
        assert_eq!(window.window_type, Some(1));

        // The dates alone are shared with many other records, so no closing time is no window,
        // and it is not counted as an incomplete one either.
        let open = window_record(None, None);
        assert_eq!(decode_window(&open, 0, &layouts()), (None, false));
    }

    #[test]
    fn a_window_with_no_type_ships_the_key_as_null() {
        let buf = window_record(Some(1800), None);
        let (window, _) = decode_window(&buf, 0, &layouts());
        assert_eq!(
            window.unwrap().json_line(),
            r#"{"start_day":26,"start_month":1,"start_season_year_offset":0,"end_day":26,"end_month":3,"end_season_year_offset":0,"unknown":{"close_time":1800,"window_type":null}}"#
        );
    }

    #[test]
    fn a_closing_time_without_a_complete_date_pair_is_incomplete() {
        // A closing time after only the start sub-list: a window the reader cannot date.
        let mut buf = Vec::new();
        list_header(&mut buf, "stdt", 4);
        date_records(&mut buf, 26, 1, 2000);
        record(
            &mut buf,
            "wnCT",
            fm27::TAGGED_STREAM.u16_types[0] as u8,
            &2400u16.to_le_bytes(),
        );
        assert_eq!(decode_window(&buf, 0, &layouts()), (None, true));

        // A day outside the layout's range is the same: dropped whole, counted incomplete.
        let mut out_of_range = Vec::new();
        list_header(&mut out_of_range, "stdt", 4);
        date_records(&mut out_of_range, 32, 1, 2000);
        list_header(&mut out_of_range, "endt", 4);
        date_records(&mut out_of_range, 26, 3, 2000);
        record(
            &mut out_of_range,
            "wnCT",
            fm27::TAGGED_STREAM.u16_types[0] as u8,
            &2400u16.to_le_bytes(),
        );
        assert_eq!(decode_window(&out_of_range, 0, &layouts()), (None, true));
    }

    #[test]
    fn a_date_tag_after_the_next_list_belongs_to_the_next_list() {
        // A start sub-list holding a day, then the end sub-list: the start has no month or year,
        // so nothing is completed from the end sub-list's dates.
        let mut buf = Vec::new();
        list_header(&mut buf, "stdt", 4);
        record(
            &mut buf,
            "dyom",
            fm27::TAGGED_STREAM.u8_types[0] as u8,
            &[26],
        );
        list_header(&mut buf, "endt", 4);
        date_records(&mut buf, 26, 3, 2000);
        record(
            &mut buf,
            "wnCT",
            fm27::TAGGED_STREAM.u16_types[0] as u8,
            &2400u16.to_le_bytes(),
        );
        assert_eq!(decode_window(&buf, 0, &layouts()), (None, true));
    }
}
