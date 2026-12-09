//! Content-aware initial widths for GPUI's virtualized tables.
//!
//! GPUI's table has explicit pixel widths, not automatic content sizing. A cheap approximate
//! glyph-width pass over data already in memory gives useful initial sizes without rendering
//! tens of thousands of cells. Users can still drag a header boundary to fine-tune a column.

/// Conservative estimates for the application's normal ~14px UI text. Real glyph widths depend
/// on the font; the cell padding below leaves breathing room for those differences.
pub fn text_width(text: &str) -> f32 {
    text.chars()
        .map(|ch| match ch {
            ' ' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 4.6,
            'i' | 'l' | 'j' | 'I' | 't' | 'f' | '(' | ')' => 5.6,
            'W' | 'M' | '@' | '%' => 12.,
            'w' | 'm' | 'O' | 'Q' => 10.,
            _ if ch.is_uppercase() => 9.5,
            _ if ch.is_ascii() => 8.,
            _ => 10.,
        })
        .sum()
}

/// A column fills its heading and observed content, plus pixel room for sort arrows, images and
/// normal cell padding. Keep extreme outliers bounded; column dividers remain user-draggable.
/// Non-finite inputs and inverted bounds are sanitized so clamping never panics.
pub fn fit(observed: f32, heading: &str, decoration: f32, min: f32, max: f32) -> f32 {
    let lo = if min.is_finite() { min } else { 0. };
    let hi = if max.is_finite() { max.max(lo) } else { lo };
    let obs = if observed.is_finite() { observed } else { 0. };
    let dec = if decoration.is_finite() {
        decoration
    } else {
        0.
    };
    let label = text_width(heading) + 38.;
    (obs + dec + 24.).max(label).clamp(lo, hi)
}

/// The room a table keeps beyond its last column for the component's own trailing gutter and the
/// vertical scrollbar.
pub const TRAILING_GUTTER: f32 = 16.;

/// Widths that end at the table's right edge: the room left over after every column widens the
/// first (name) column up to [`NAME_ROOM`], then goes to column `grow`, so no empty strip after the last column reads as a column of its own. A table
/// wider than `available` keeps its widths and scrolls.
pub fn fill(natural: &[f32], grow: usize, available: f32) -> Vec<f32> {
    let mut widths = natural.to_vec();
    let mut gap = available - TRAILING_GUTTER - natural.iter().sum::<f32>();
    // The first column is the name, cut to fit while room remained: it takes that room back first.
    if gap > 0.
        && grow != 0
        && let Some(name) = widths.first_mut()
    {
        let more = (NAME_ROOM - *name).clamp(0., gap);
        (*name, gap) = (*name + more, gap - more);
    }
    if gap > 0.
        && let Some(width) = widths.get_mut(grow)
    {
        *width += gap;
    }
    widths
}

/// How wide the first (name) column grows from leftover room before the rest goes to `grow`.
pub const NAME_ROOM: f32 = 300.;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_display_names_require_wider_columns() {
        assert!(text_width("Manchester United") > text_width("FC Utd"));
        assert!(text_width("WWW") > text_width("iii"));
        assert!(fit(text_width("Southampton"), "Club", 34., 140., 600.) > 140.);
    }

    #[test]
    fn leftover_room_widens_the_name_then_one_column_and_an_overflowing_table_keeps_its_widths() {
        let filled = fill(&[200., 150., 80.], 1, 600.);
        let rest = 600. - TRAILING_GUTTER - 430. - (NAME_ROOM - 200.);
        assert_eq!(filled, vec![NAME_ROOM, 150. + rest, 80.]);
        let tight = fill(&[200., 150., 80.], 1, 480.);
        assert_eq!(tight, vec![200. + 480. - TRAILING_GUTTER - 430., 150., 80.]);
        assert_eq!(filled.iter().sum::<f32>(), 600. - TRAILING_GUTTER);
        assert_eq!(fill(&[400., 300.], 1, 500.), vec![400., 300.]);
    }

    #[test]
    fn a_rare_outlier_does_not_swallow_the_whole_window() {
        assert_eq!(fit(8000., "Name", 58., 180., 410.), 410.);
        assert_eq!(fit(0., "Name", 58., 180., 410.), 180.);
    }
}
