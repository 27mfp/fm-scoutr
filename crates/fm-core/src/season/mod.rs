//! Season statistics retained as current lines and as historical archive units.

use crate::container::{Container, Error, RegionBounds, Result};
use crate::fixtures::SPAN_REGION;
use crate::info::SaveInfo;
use crate::layouts::{SeasonHistoryLayout, SeasonStatsLayout, fm26, fm27};

mod current;
mod history;
mod lines;
mod rates;

pub use current::read_table as read_current;
pub(crate) use current::{read_from as read_current_from, visit_rows as visit_current_rows};
pub use history::read_table as read_history;
pub(crate) use history::{read_from as read_history_from, visit_rows as visit_history_rows};

fn layouts(info: &SaveInfo) -> Result<(&'static SeasonStatsLayout, &'static SeasonHistoryLayout)> {
    match info.game.as_str() {
        "FM26" => Ok((&fm26::SEASON_STATS, &fm26::SEASON_HISTORY)),
        "FM27" => Ok((&fm27::SEASON_STATS, &fm27::SEASON_HISTORY)),
        game => Err(Error::Corrupt(format!(
            "{game} has no season statistics layout"
        ))),
    }
}

fn find_frame<T>(
    container: &Container,
    header: &[u8],
    label: &str,
    walk: impl Fn(&[u8]) -> Result<T>,
) -> Result<(Vec<u8>, T)> {
    let mut found = None;
    let mut first_error = None;
    for frame in container.region_frames(SPAN_REGION, RegionBounds::default())? {
        let frame = frame?;
        if !frame.starts_with(header) {
            continue;
        }
        match walk(&frame) {
            Ok(walked) => {
                if found.is_some() {
                    return Err(Error::Corrupt(format!(
                        "{label}: several frames walk as the same structure"
                    )));
                }
                found = Some((frame, walked));
            }
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    found.ok_or_else(|| {
        first_error.unwrap_or_else(|| Error::Corrupt(format!("{label}: no matching frame found")))
    })
}
