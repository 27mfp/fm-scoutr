//! The height a virtualized table gets, measured from the layout rather than guessed.
//!
//! The table widget needs a pixel height, and everything above it — the identity, a warning
//! banner, an import panel, the tabs, the filter bar with its ability and "more" rows, an error
//! line, all of it wrapping at a narrow width or a large interface scale — changes how much room
//! is left. Subtracting a constant for that was always wrong somewhere. Instead the pane that
//! holds a table is laid out in a region of known height, the region and its content are
//! measured as they paint, and the difference corrects the height the next frame asks for: the
//! content minus the table is the chrome, and the table gets the region minus the chrome.

use std::cell::Cell;

/// The shortest a table is made, so a window with very little room still shows a few rows and
/// its scrollbar rather than collapsing to nothing.
pub(crate) const MIN_TABLE_HEIGHT: f32 = 140.;

/// One frame's measurement of the pane and the table height it was drawn with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fitted {
    /// The view the measurement belongs to, so Clubs does not borrow the Players height.
    pub view: super::View,
    /// The height the table should have, measured at `viewport` window height.
    pub height: f32,
    pub viewport: f32,
}

/// Shared between the render that hands out a height and the paint that measures the result.
#[derive(Default)]
pub(crate) struct TableFit {
    /// The height a table was given during this frame's render, if a table was drawn at all.
    requested: Cell<Option<f32>>,
    /// The pane region's height, measured as it painted.
    region: Cell<Option<f32>>,
    fitted: Cell<Option<Fitted>>,
}

impl TableFit {
    /// Forget what the previous frame handed out; called before a pane renders.
    pub(crate) fn begin(&self) {
        self.requested.set(None);
    }

    /// The height to give the table of `view` at a window `viewport` pixels tall, or `None`
    /// before the first measurement. A window resized since the measurement moves the table by
    /// the same amount, so a resize is right on its first frame for everything that does not
    /// wrap.
    pub(crate) fn height(&self, view: super::View, viewport: f32) -> Option<f32> {
        let fitted = self.fitted.get().filter(|fitted| fitted.view == view)?;
        Some((fitted.height + viewport - fitted.viewport).max(MIN_TABLE_HEIGHT))
    }

    /// Record the height this frame's table was drawn with.
    pub(crate) fn requested(&self, height: f32) {
        self.requested.set(Some(height));
    }

    /// Record the pane region's height.
    pub(crate) fn region(&self, height: f32) {
        self.region.set(Some(height));
    }

    /// Take the pane content's natural height, painted after the region's. Returns whether the
    /// table height moved, in which case the window draws once more with the corrected height.
    pub(crate) fn content(&self, view: super::View, viewport: f32, content: f32) -> bool {
        let (Some(used), Some(region)) = (self.requested.get(), self.region.get()) else {
            return false;
        };
        let height = next_height(region, content, used);
        let previous = self.height(view, viewport).unwrap_or(used);
        self.fitted.set(Some(Fitted {
            view,
            height,
            viewport,
        }));
        (height - previous).abs() > 0.5 || (height - used).abs() > 0.5
    }
}

/// The table height that makes a pane's content exactly fill its region: the content drawn with
/// a `used`-tall table is `content` tall, so everything but the table is `content - used`.
pub(crate) fn next_height(region: f32, content: f32, used: f32) -> f32 {
    (region - (content - used)).max(MIN_TABLE_HEIGHT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::View;

    #[test]
    fn the_table_takes_what_the_chrome_leaves() {
        // A 700 px region; filters and tabs are 260 px; the table was drawn 500 px tall, so the
        // content ran 60 px past the region's bottom.
        assert_eq!(next_height(700., 760., 500.), 440.);
        // A shorter table left room: it grows into it.
        assert_eq!(next_height(700., 560., 300.), 440.);
    }

    #[test]
    fn a_crowded_pane_keeps_a_minimum_table() {
        assert_eq!(next_height(200., 600., 300.), MIN_TABLE_HEIGHT);
    }

    #[test]
    fn opening_more_filters_shrinks_the_table_by_their_height() {
        let fit = TableFit::default();
        fit.begin();
        fit.requested(500.);
        fit.region(700.);
        // The first measurement, with a 200 px chrome.
        assert!(!fit.content(View::Players, 900., 700.));
        assert_eq!(fit.height(View::Players, 900.), Some(500.));
        // The More filters row adds 90 px above the table.
        fit.begin();
        fit.requested(500.);
        assert!(fit.content(View::Players, 900., 790.));
        assert_eq!(fit.height(View::Players, 900.), Some(410.));
        // The next frame draws with that and fits.
        fit.begin();
        fit.requested(410.);
        assert!(!fit.content(View::Players, 900., 700.));
    }

    #[test]
    fn a_resize_moves_the_table_before_it_is_measured_again() {
        let fit = TableFit::default();
        fit.begin();
        fit.requested(500.);
        fit.region(700.);
        fit.content(View::Players, 900., 700.);
        assert_eq!(fit.height(View::Players, 760.), Some(360.));
        assert_eq!(fit.height(View::Players, 400.), Some(MIN_TABLE_HEIGHT));
    }

    #[test]
    fn a_measurement_belongs_to_its_view() {
        let fit = TableFit::default();
        fit.begin();
        fit.requested(500.);
        fit.region(700.);
        fit.content(View::Players, 900., 700.);
        assert_eq!(fit.height(View::Catalog(fm_store::View::Clubs), 900.), None);
    }

    #[test]
    fn a_frame_without_a_table_measures_nothing() {
        let fit = TableFit::default();
        fit.begin();
        fit.region(700.);
        assert!(!fit.content(View::Players, 900., 100.));
        assert_eq!(fit.height(View::Players, 900.), None);
    }
}
