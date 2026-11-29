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
pub fn fit(observed: f32, heading: &str, decoration: f32, min: f32, max: f32) -> f32 {
    let label = text_width(heading) + 38.;
    (observed + decoration + 24.).max(label).clamp(min, max)
}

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
    fn a_rare_outlier_does_not_swallow_the_whole_window() {
        assert_eq!(fit(8000., "Name", 58., 180., 410.), 410.);
        assert_eq!(fit(0., "Name", 58., 180., 410.), 180.);
    }
}
