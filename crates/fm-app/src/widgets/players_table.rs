//! The virtualized players table.
//!
//! `gpui-component`'s table asks its delegate for a cell only when that cell is on screen, so
//! the 77,205 rows cost a scroll-sized slice of work. The delegate keeps the row set and the
//! filtered indices, which the window replaces whenever a filter changes.
//!
//! A click on a column header orders the rows by that column. The order is kept beside the
//! filtered indices rather than over them, so a filter change reorders what it keeps and a new
//! row set — which rebuilds this delegate — starts from the table's own order.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{App, ClickEvent, Context, IntoElement, SharedString, Window, div, prelude::*, px};
use gpui_component::ActiveTheme as _;
use gpui_component::table::{Column, TableDelegate, TableState};

use crate::app::player_profile_data;
use crate::filters::PlayerView;
use crate::graphics::{self, Graphics};
use crate::panes::Sort;
use crate::panes::sort::{self, SortKey};
use crate::preferences::{self, Preferences};
use crate::table_width;

/// A row's height in rems: 40 px at the default scale, matching `Table::large()`.
const ROW_HEIGHT: gpui::Rems = gpui::Rems(2.5);

/// The star's click target in the name cell; the name column grows by it and its gap.
const STAR_WIDTH: f32 = 20.;

/// Crisp portrait and club crest size inside a 40 px table row.
const ROW_ARTWORK_SIZE: f32 = 30.;

/// The managed club's row tint: faint, and a hue the selection does not use.
fn my_club_tint(cx: &App) -> gpui::Hsla {
    cx.theme().success.opacity(0.08)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayerColumn {
    Name,
    Club,
    Position,
    Age,
    Ca,
    Pa,
    Nationality,
    Wage,
    Value,
    EstValue,
    ContractEnd,
    BestRole,
}

impl PlayerColumn {
    const BASE: [Self; 6] = [
        Self::Name,
        Self::Club,
        Self::Position,
        Self::Age,
        Self::Ca,
        Self::Pa,
    ];

    fn from_optional_key(key: &str) -> Option<Self> {
        match key {
            "nationality" => Some(Self::Nationality),
            "wage" => Some(Self::Wage),
            "value" => Some(Self::Value),
            "est_value" => Some(Self::EstValue),
            "contract_end" => Some(Self::ContractEnd),
            "best_role" => Some(Self::BestRole),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Club => "club",
            Self::Position => "positions",
            Self::Age => "age",
            Self::Ca => "ca",
            Self::Pa => "pa",
            Self::Nationality => "nationality",
            Self::Wage => "wage",
            Self::Value => "value",
            Self::EstValue => "est_value",
            Self::ContractEnd => "contract_end",
            Self::BestRole => "best_role",
        }
    }

    fn header(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Club => "Club",
            Self::Position => "Position",
            Self::Age => "Age",
            Self::Ca => "CA",
            Self::Pa => "PA",
            Self::Nationality => "Nationality",
            Self::Wage => "Wage",
            Self::Value => "Value",
            Self::EstValue => "Est. Value",
            Self::ContractEnd => "Contract",
            Self::BestRole => "Best Role",
        }
    }

    fn right_aligned(self) -> bool {
        matches!(
            self,
            Self::Age
                | Self::Ca
                | Self::Pa
                | Self::Wage
                | Self::Value
                | Self::EstValue
                | Self::ContractEnd
        )
    }
}

/// Human-readable label for an optional Players table column key.
pub fn optional_column_label(key: &str) -> &'static str {
    PlayerColumn::from_optional_key(key).map_or("Column", PlayerColumn::header)
}

fn compact_unit(scaled: f64, suffix: &str) -> String {
    let rounded = (scaled * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 0.05 {
        format!("{}{suffix}", rounded.round() as i64)
    } else {
        format!("{rounded:.1}{suffix}")
    }
}

fn compact_number(value: f64) -> String {
    if value >= 1_000_000_000.0 {
        compact_unit(value / 1_000_000_000.0, "B")
    } else if value >= 1_000_000.0 {
        compact_unit(value / 1_000_000.0, "M")
    } else if value >= 1_000.0 {
        compact_unit(value / 1_000.0, "K")
    } else {
        format!("{}", value.round() as i64)
    }
}

/// Compact display range for estimated market values, respecting currency symbol/code and scale.
fn compact_money_range(preferences: &Preferences, low: i64, high: i64) -> String {
    let code = preferences.currency_code.trim();
    let has_currency =
        !code.is_empty() && preferences.money_scale.is_finite() && preferences.money_scale > 0.0;
    let scale = if has_currency {
        preferences.money_scale
    } else {
        1.0
    };
    let low_text = compact_number((low.max(0) as f64) * scale);
    let high_text = compact_number((high.max(0) as f64) * scale);
    if !has_currency {
        format!("{low_text}–{high_text} raw")
    } else if code.chars().count() == 1 {
        format!("{code}{low_text}–{code}{high_text}")
    } else {
        format!("{low_text}–{high_text} {code}")
    }
}

/// Best natural position / role hint derived from `position_ratings` and `positions`.
fn best_role(row: &fm_store::PlayerRow) -> Option<String> {
    let top_code = row
        .position_ratings
        .iter()
        .max_by(|a, b| a.1.cmp(&b.1))
        .map(|(code, _)| code.as_str())
        .or_else(|| row.positions.first().map(String::as_str))?;
    let trimmed = top_code.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized: String = trimmed
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    let label = match normalized.as_str() {
        "GK" => "Goalkeeper",
        "SW" => "Sweeper",
        "DC" => "Central Defender",
        "DL" => "Left Back",
        "DR" => "Right Back",
        "WBL" => "Left Wing-Back",
        "WBR" => "Right Wing-Back",
        "DM" => "Defensive Midfielder",
        "MC" => "Central Midfielder",
        "ML" => "Left Midfielder",
        "MR" => "Right Midfielder",
        "AMC" => "Attacking Midfielder",
        "AML" => "Left Winger",
        "AMR" => "Right Winger",
        "ST" | "STC" => "Striker",
        _ => return Some(trimmed.to_owned()),
    };
    Some(label.to_owned())
}

pub struct PlayerTable {
    players: Rc<Vec<PlayerView>>,
    /// The rows the filter keeps, in the table's own order: what a sort is applied to.
    filtered: Rc<Vec<u32>>,
    /// The same rows in the order the table shows them.
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    /// Only the selected save's human-managed club, matched by its numeric FM UID.
    highlight_club_uid: Option<u32>,
    nations: Rc<HashMap<i64, String>>,
    preferences: Preferences,
    save_year: Option<i32>,
    column_kinds: Vec<PlayerColumn>,
    columns: Vec<Column>,
    /// Natural content widths before leftover horizontal room is handed to `grow`.
    natural: Vec<f32>,
    /// Non-pinned text column (`Club`) that absorbs extra width in wide viewports.
    grow: usize,
    fitted_to: f32,
    resized: bool,
    sort: Sort,
    /// The player the reader last clicked, by row uid. A row position names a different player
    /// after every filter or sort, so the selection is kept by uid and found again.
    selected_uid: Option<i64>,
    /// Whether the table's own row highlight was cleared by a reorder, so the delegate draws
    /// the selection itself on whichever row now holds that player.
    draws_selection: bool,
    /// The uids the reader starred in this career, drawn as a filled star in the name cell.
    shortlisted: Rc<HashSet<i64>>,
    /// What a click on a row's star does; the window owns the shortlist and its file.
    on_star: Option<StarHandler>,
}

/// Called with the uid of the player whose star was clicked.
pub type StarHandler = Rc<dyn Fn(i64, &mut Window, &mut App)>;

impl PlayerTable {
    pub fn new(
        players: Rc<Vec<PlayerView>>,
        visible: Rc<Vec<u32>>,
        graphics: Rc<Graphics>,
        available: f32,
        highlight_club_uid: Option<u32>,
    ) -> Self {
        let mut table = Self {
            players,
            graphics,
            highlight_club_uid,
            filtered: visible.clone(),
            visible,
            nations: Rc::new(HashMap::new()),
            preferences: Preferences::default(),
            save_year: None,
            column_kinds: PlayerColumn::BASE.to_vec(),
            columns: Vec::new(),
            natural: Vec::new(),
            grow: 1,
            fitted_to: available,
            resized: false,
            sort: Sort::default(),
            selected_uid: None,
            draws_selection: false,
            shortlisted: Rc::new(HashSet::new()),
            on_star: None,
        };
        table.rebuild_columns(available);
        table
    }

    /// Configure optional columns, nation resolution, money/date preferences and save year.
    pub fn with_columns(
        mut self,
        enabled_optional: &[String],
        nations: Rc<HashMap<i64, String>>,
        preferences: Preferences,
        save_year: Option<i32>,
    ) -> Self {
        self.nations = nations;
        self.preferences = preferences;
        self.save_year = save_year;
        self.apply_columns(enabled_optional);
        self
    }

    /// Update active optional columns and display preferences in place while preserving sort
    /// identity when the sorted column remains enabled.
    #[allow(dead_code)]
    pub fn sync_preferences(
        &mut self,
        preferences: Preferences,
        nations: Rc<HashMap<i64, String>>,
        save_year: Option<i32>,
    ) {
        let enabled_optional = preferences.player_columns.clone();
        self.nations = nations;
        self.preferences = preferences;
        self.save_year = save_year;
        self.apply_columns(&enabled_optional);
    }

    fn apply_columns(&mut self, enabled_optional: &[String]) {
        let prev_sort_kind = self
            .sort
            .column()
            .and_then(|ix| self.column_kinds.get(ix).copied());
        let prev_desc = self.sort.is_descending();

        let mut kinds = PlayerColumn::BASE.to_vec();
        for &key in preferences::OPTIONAL_PLAYER_COLUMNS {
            if enabled_optional.iter().any(|enabled| enabled == key)
                && let Some(kind) = PlayerColumn::from_optional_key(key)
            {
                kinds.push(kind);
            }
        }
        let changed = kinds != self.column_kinds;
        self.column_kinds = kinds;
        if changed {
            self.resized = false;
        }
        self.sort = match prev_sort_kind
            .and_then(|kind| self.column_kinds.iter().position(|k| *k == kind))
        {
            Some(col_ix) => {
                let asc = Sort::default().cycle(col_ix);
                if prev_desc { asc.cycle(col_ix) } else { asc }
            }
            None => Sort::default(),
        };
        self.rebuild_columns(self.fitted_to);
        self.visible = self.sorted();
    }

    fn rebuild_columns(&mut self, available: f32) {
        // Measure actual values rather than splitting the viewport by percentage. The name is
        // pinned, so cap it according to the viewport to leave room to scroll other columns.
        // Club and position can be wider: they scroll sideways when the window is narrow.
        let mut observed_name = 0_f32;
        let mut observed_club = 0_f32;
        let mut observed_positions = 0_f32;
        for index in self.filtered.iter().copied() {
            let Some(player) = self.players.get(index as usize) else {
                continue;
            };
            let row = &player.row;
            observed_name = observed_name.max(table_width::text_width(&row.name));
            observed_club = observed_club.max(table_width::text_width(
                row.club.as_deref().unwrap_or("no club"),
            ));
            // Avoid allocating joined position strings for every player in a large save.
            let positions = row
                .positions
                .iter()
                .map(|position| table_width::text_width(position))
                .sum::<f32>()
                + row.positions.len().saturating_sub(1) as f32 * 12.;
            observed_positions = observed_positions.max(positions);
        }

        let mut observed_opt = [0_f32; 6];
        let has_optional = self.column_kinds.len() > PlayerColumn::BASE.len();
        if has_optional {
            for index in self.filtered.iter().copied().take(2_000) {
                let Some(player) = self.players.get(index as usize) else {
                    continue;
                };
                let row = &player.row;
                for &kind in &self.column_kinds[PlayerColumn::BASE.len()..] {
                    match kind {
                        PlayerColumn::Nationality => {
                            if let Some(id) = row.nation_id {
                                let w = table_width::text_width(&self.nation_text(id));
                                observed_opt[0] = observed_opt[0].max(w);
                            }
                        }
                        PlayerColumn::Wage => {
                            if let Some(w) = row.wage.filter(|&w| w >= 0) {
                                let width = table_width::text_width(&self.preferences.wage(w));
                                observed_opt[1] = observed_opt[1].max(width);
                            }
                        }
                        PlayerColumn::Value => {
                            if let Some(v) = row.transfer_value.filter(|&v| v > 0) {
                                let width = table_width::text_width(&self.preferences.money(v));
                                observed_opt[2] = observed_opt[2].max(width);
                            }
                        }
                        PlayerColumn::EstValue => {
                            if let Some((low, high)) = player_profile_data::estimate_market_value(
                                row.age,
                                Some(row.current_ability),
                                row.potential_ability,
                                row.wage,
                                row.contract_end.as_deref(),
                                self.save_year,
                            ) {
                                let width = table_width::text_width(&compact_money_range(
                                    &self.preferences,
                                    low,
                                    high,
                                ));
                                observed_opt[3] = observed_opt[3].max(width);
                            }
                        }
                        PlayerColumn::ContractEnd => {
                            if let Some(end) = row
                                .contract_end
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                let width =
                                    table_width::text_width(&self.preferences.game_date_text(end));
                                observed_opt[4] = observed_opt[4].max(width);
                            }
                        }
                        PlayerColumn::BestRole => {
                            if let Some(role) = best_role(row) {
                                let width = table_width::text_width(&role);
                                observed_opt[5] = observed_opt[5].max(width);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        let natural: Vec<f32> = self
            .column_kinds
            .iter()
            .map(|&kind| match kind {
                PlayerColumn::Name => table_width::fit(
                    observed_name,
                    "Name",
                    ROW_ARTWORK_SIZE + 8. + STAR_WIDTH + 8.,
                    160.,
                    (available - 150.).clamp(160., 220.),
                ),
                PlayerColumn::Club => {
                    table_width::fit(observed_club, "Club", ROW_ARTWORK_SIZE + 8., 140., 200.)
                }
                PlayerColumn::Position => {
                    table_width::fit(observed_positions, "Position", 0., 76., 96.)
                }
                PlayerColumn::Age | PlayerColumn::Ca | PlayerColumn::Pa => 64.,
                PlayerColumn::Nationality => {
                    table_width::fit(observed_opt[0], "Nationality", 0., 96., 130.)
                }
                PlayerColumn::Wage => table_width::fit(observed_opt[1], "Wage", 0., 105., 180.),
                PlayerColumn::Value => table_width::fit(observed_opt[2], "Value", 0., 110., 180.),
                PlayerColumn::EstValue => {
                    table_width::fit(observed_opt[3], "Est. Value", 0., 120., 170.)
                }
                PlayerColumn::ContractEnd => {
                    table_width::fit(observed_opt[4], "Contract", 0., 105., 150.)
                }
                PlayerColumn::BestRole => {
                    table_width::fit(observed_opt[5], "Best Role", 0., 96., 110.)
                }
            })
            .collect();

        // Give leftover room on wide viewports to Club so numeric columns stay compact together.
        let grow = 1;
        let widths = table_width::fill(&natural, grow, available);
        let columns = self
            .column_kinds
            .iter()
            .zip(&widths)
            .map(|(&kind, &width)| {
                let mut col = Column::new(kind.key(), kind.header()).width(px(width));
                if kind == PlayerColumn::Name {
                    col = col.fixed_left();
                }
                if kind.right_aligned() {
                    col = col.text_right();
                }
                col
            })
            .collect();

        self.natural = natural;
        self.grow = grow;
        self.fitted_to = available;
        self.columns = columns;
    }

    /// Fit columns to a new viewport width unless the reader has resized one by hand.
    /// Returns whether any column width changed and the table state needs a refresh.
    pub fn fit_to(&mut self, available: f32) -> bool {
        if self.resized || (available - self.fitted_to).abs() < 1. {
            return false;
        }
        self.fitted_to = available;
        let widths = table_width::fill(&self.natural, self.grow, available);
        for (column, width) in self.columns.iter_mut().zip(widths) {
            column.width = px(width);
        }
        true
    }

    /// A column was dragged: its widths belong to the reader from now on.
    pub fn resized_by_hand(&mut self) {
        self.resized = true;
    }

    /// Current visible row indices in the active sorted order (used by CSV export).
    #[allow(dead_code)]
    pub fn visible_order(&self) -> &[u32] {
        &self.visible
    }

    /// Remember the clicked player; the table's own highlight is on his row until a reorder.
    pub fn select_uid(&mut self, uid: i64) {
        self.selected_uid = Some(uid);
        self.draws_selection = false;
    }

    /// The selected player's uid, wherever the current filter and sort put him.
    #[cfg(test)]
    pub fn selected_uid(&self) -> Option<i64> {
        self.selected_uid
    }

    /// The row the selected player is shown on now, if the filter still keeps him.
    #[cfg(test)]
    pub fn selected_row(&self) -> Option<usize> {
        let uid = self.selected_uid?;
        self.visible.iter().position(|&index| {
            self.players
                .get(index as usize)
                .is_some_and(|player| player.row.uid == uid)
        })
    }

    fn is_selected(&self, row: usize) -> bool {
        self.draws_selection
            && self.selected_uid.is_some_and(|uid| {
                self.visible
                    .get(row)
                    .and_then(|&index| self.players.get(index as usize))
                    .is_some_and(|player| player.row.uid == uid)
            })
    }

    /// The rows a filter keeps, in the order the current sort asks for. Every filter change
    /// comes through here, which is why the order outlives it.
    pub fn show(&mut self, visible: Rc<Vec<u32>>) {
        self.filtered = visible;
        self.visible = self.sorted();
    }

    pub fn set_graphics(&mut self, graphics: Rc<Graphics>) {
        self.graphics = graphics;
    }

    /// Whether the row's player is drawn starred.
    #[cfg(test)]
    pub fn is_starred_row(&self, row: usize) -> bool {
        self.row_at(row)
            .is_some_and(|(_, player)| self.shortlisted.contains(&player.uid))
    }

    pub fn set_shortlisted(&mut self, shortlisted: Rc<HashSet<i64>>) {
        self.shortlisted = shortlisted;
    }

    pub fn set_on_star(&mut self, on_star: StarHandler) {
        self.on_star = Some(on_star);
    }

    pub fn set_highlight_club(&mut self, uid: Option<u32>) {
        self.highlight_club_uid = uid;
    }

    /// Resolve an event's visible row through the current filter and sort before launching
    /// a profile read. The on-disk key is UID, never the row's changing visual index.
    pub fn row_at(&self, row: usize) -> Option<(usize, &fm_store::PlayerRow)> {
        let index = *self.visible.get(row)? as usize;
        self.players.get(index).map(|player| (index, &player.row))
    }

    fn is_my_club(&self, row: usize) -> bool {
        self.highlight_club_uid.is_some_and(|club_uid| {
            self.visible
                .get(row)
                .and_then(|&index| self.players.get(index as usize))
                .is_some_and(|player| player.row.club_uid == Some(i64::from(club_uid)))
        })
    }

    pub fn overflows(&self, available: f32) -> bool {
        self.columns
            .iter()
            .map(|column| f32::from(column.width))
            .sum::<f32>()
            > available - table_width::TRAILING_GUTTER + 0.5
    }

    /// Order the rows by one column, as a click on its header asks: the same column again
    /// reverses the order, and a third click gives the table its own order back.
    fn sort_by(&mut self, column: usize) {
        self.sort = self.sort.cycle(column);
        self.visible = self.sorted();
    }

    /// The filtered rows in the order the sort asks for, always computed from the filter's own
    /// list so that a sort is never applied to its own result.
    fn sorted(&self) -> Rc<Vec<u32>> {
        Rc::new(sort::order_by_keys(
            self.filtered.as_slice(),
            Some(self.sort),
            |index, column| self.sort_key(index as u32, column),
        ))
    }

    fn nation_text(&self, nation_id: i64) -> String {
        self.nations
            .get(&nation_id)
            .cloned()
            .unwrap_or_else(|| nation_id.to_string())
    }

    /// Typed sort key for one player and column. Missing and blank values always sort last.
    fn sort_key(&self, index: u32, column: usize) -> SortKey {
        let Some(row) = self.players.get(index as usize).map(|p| &p.row) else {
            return SortKey::Missing;
        };
        let Some(&kind) = self.column_kinds.get(column) else {
            return SortKey::Missing;
        };
        match kind {
            PlayerColumn::Name => {
                if row.name.trim().is_empty() {
                    SortKey::Missing
                } else {
                    SortKey::Text(row.name.clone())
                }
            }
            PlayerColumn::Club => row
                .club
                .as_deref()
                .map(str::trim)
                .filter(|club| !club.is_empty())
                .map(|club| SortKey::Text(club.to_owned()))
                .unwrap_or(SortKey::Missing),
            PlayerColumn::Position => {
                if row.positions.is_empty() {
                    SortKey::Missing
                } else {
                    SortKey::Text(row.positions.join(", "))
                }
            }
            PlayerColumn::Age => row
                .age
                .map(|age| SortKey::Number(age as f64))
                .unwrap_or(SortKey::Missing),
            PlayerColumn::Ca => SortKey::Number(row.current_ability as f64),
            PlayerColumn::Pa => row
                .potential_ability
                .map(|pa| SortKey::Number(pa as f64))
                .unwrap_or(SortKey::Missing),
            PlayerColumn::Nationality => row
                .nation_id
                .map(|id| SortKey::Text(self.nation_text(id)))
                .unwrap_or(SortKey::Missing),
            PlayerColumn::Wage => row
                .wage
                .filter(|&wage| wage >= 0)
                .map(|wage| SortKey::Number(wage as f64))
                .unwrap_or(SortKey::Missing),
            PlayerColumn::Value => row
                .transfer_value
                .filter(|&value| value > 0)
                .map(|value| SortKey::Number(value as f64))
                .unwrap_or(SortKey::Missing),
            PlayerColumn::EstValue => player_profile_data::estimate_market_value_midpoint(
                row.age,
                Some(row.current_ability),
                row.potential_ability,
                row.wage,
                row.contract_end.as_deref(),
                self.save_year,
            )
            .map(|mid| SortKey::Number(mid as f64))
            .unwrap_or(SortKey::Missing),
            PlayerColumn::ContractEnd => row
                .contract_end
                .as_deref()
                .map(str::trim)
                .filter(|end| !end.is_empty())
                .map(|end| SortKey::Text(end.to_owned()))
                .unwrap_or(SortKey::Missing),
            PlayerColumn::BestRole => best_role(row).map_or(SortKey::Missing, SortKey::Text),
        }
    }

    fn cell(&self, row: usize, column: usize) -> (SharedString, bool) {
        let Some(player_row) = self
            .visible
            .get(row)
            .and_then(|&index| self.players.get(index as usize))
            .map(|player| &player.row)
        else {
            return (SharedString::default(), true);
        };
        let Some(&kind) = self.column_kinds.get(column) else {
            return (SharedString::default(), true);
        };
        match kind {
            PlayerColumn::Name => {
                if player_row.name.trim().is_empty() {
                    (SharedString::from("—"), true)
                } else {
                    (SharedString::from(player_row.name.clone()), false)
                }
            }
            PlayerColumn::Club => match player_row
                .club
                .as_deref()
                .map(str::trim)
                .filter(|club| !club.is_empty())
            {
                Some(club) => (SharedString::from(club.to_owned()), false),
                None => (SharedString::from("no club"), true),
            },
            PlayerColumn::Position => {
                if player_row.positions.is_empty() {
                    (SharedString::from("—"), true)
                } else {
                    (SharedString::from(player_row.positions.join(", ")), false)
                }
            }
            PlayerColumn::Age => match player_row.age {
                Some(age) => (SharedString::from(age.to_string()), false),
                None => (SharedString::from("—"), true),
            },
            PlayerColumn::Ca => (
                SharedString::from(player_row.current_ability.to_string()),
                false,
            ),
            PlayerColumn::Pa => match player_row.potential_ability {
                Some(pa) => (SharedString::from(pa.to_string()), false),
                None => (SharedString::from("—"), true),
            },
            PlayerColumn::Nationality => match player_row.nation_id {
                Some(id) => (SharedString::from(self.nation_text(id)), false),
                None => (SharedString::from("—"), true),
            },
            PlayerColumn::Wage => match player_row.wage.filter(|&w| w >= 0) {
                Some(wage) => (SharedString::from(self.preferences.wage(wage)), false),
                None => (SharedString::from("—"), true),
            },
            PlayerColumn::Value => match player_row.transfer_value.filter(|&v| v > 0) {
                Some(value) => (SharedString::from(self.preferences.money(value)), false),
                None => (SharedString::from("—"), true),
            },
            PlayerColumn::EstValue => match player_profile_data::estimate_market_value(
                player_row.age,
                Some(player_row.current_ability),
                player_row.potential_ability,
                player_row.wage,
                player_row.contract_end.as_deref(),
                self.save_year,
            ) {
                Some((low, high)) => (
                    SharedString::from(compact_money_range(&self.preferences, low, high)),
                    false,
                ),
                None => (SharedString::from("—"), true),
            },
            PlayerColumn::ContractEnd => match player_row
                .contract_end
                .as_deref()
                .map(str::trim)
                .filter(|end| !end.is_empty())
            {
                Some(end) => (
                    SharedString::from(self.preferences.game_date_text(end)),
                    false,
                ),
                None => (SharedString::from("—"), true),
            },
            PlayerColumn::BestRole => match best_role(player_row) {
                Some(role) => (SharedString::from(role), false),
                None => (SharedString::from("—"), true),
            },
        }
    }
}

impl TableDelegate for PlayerTable {
    fn columns_count(&self, _: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.visible.len()
    }

    fn column(&self, column: usize, _: &App) -> &Column {
        &self.columns[column]
    }

    fn render_tr(
        &mut self,
        row: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(("row", row))
            .debug_selector(move || format!("player-row-{row}"))
            .relative()
            // The component sizes rows in pixels; a rem height grows with the interface scale,
            // so text at 125% does not spill over the row below or the header.
            .h(ROW_HEIGHT)
            .cursor_pointer()
            // Only rows that hold a player are striped: no blank filler rows below a short list.
            .when(row % 2 == 1, |line| line.bg(cx.theme().table_even))
            .when(self.is_my_club(row), |row| {
                // A tint of its own and a drawn rule rather than a left border: a border colour
                // would also paint the row's bottom border, and the selection's colour would
                // make a club row look selected.
                row.bg(my_club_tint(cx)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(3.))
                        .bg(cx.theme().success.opacity(0.7)),
                )
            })
            .when(self.is_selected(row), |row| row.bg(cx.theme().table_active))
    }

    fn render_header(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> gpui::Stateful<gpui::Div> {
        div().id("header").h(ROW_HEIGHT)
    }

    /// The column's name and the arrow saying where it stands, as one click target: the header
    /// is the only place the sort can be asked for, so the whole cell takes the click.
    fn render_th(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let heading = self.sort.heading(col_ix, &self.columns[col_ix].name);
        let key = self.columns[col_ix].key.clone();
        div()
            .id(("player-sort", col_ix))
            .debug_selector(move || format!("sort-{key}"))
            .size_full()
            .truncate()
            .cursor_pointer()
            .on_click(cx.listener(move |state, _: &ClickEvent, _window, cx| {
                state.delegate_mut().sort_by(col_ix);
                reordered(state, cx);
                // The header cell would otherwise take the click as a column selection.
                cx.stop_propagation();
                cx.notify();
            }))
            .child(heading)
    }

    fn render_td(
        &mut self,
        row: usize,
        column: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let (text, muted) = self.cell(row, column);
        let Some(player) = self
            .visible
            .get(row)
            .and_then(|&index| self.players.get(index as usize))
        else {
            return div().child(text).into_any_element();
        };
        let kind = self.column_kinds.get(column).copied();
        let portrait = match kind {
            Some(PlayerColumn::Name) => Some(graphics::picture(
                player.row.unique_id.and_then(|uid| self.graphics.face(uid)),
                &player.row.name,
                ROW_ARTWORK_SIZE,
                cx.theme().muted,
                cx.theme().muted_foreground,
            )),
            Some(PlayerColumn::Club)
                if player.row.club_uid.is_some() && player.row.club.is_some() =>
            {
                Some(graphics::crest(
                    player
                        .row
                        .club_uid
                        .and_then(|uid| self.graphics.club_icon(uid)),
                    player.row.club.as_deref().unwrap_or_default(),
                    ROW_ARTWORK_SIZE,
                    cx.theme().muted,
                    cx.theme().muted_foreground,
                ))
            }
            _ => None,
        };
        let star = (kind == Some(PlayerColumn::Name)).then(|| {
            let uid = player.row.uid;
            let starred = self.shortlisted.contains(&uid);
            let on_star = self.on_star.clone();
            div()
                .id(("player-star", row))
                .debug_selector(move || format!("player-star-{row}"))
                .w(px(STAR_WIDTH))
                .flex_shrink_0()
                .text_center()
                .cursor_pointer()
                .text_color(if starred {
                    cx.theme().warning
                } else {
                    cx.theme().muted_foreground.opacity(0.6)
                })
                .hover(|star| star.text_color(cx.theme().warning))
                .child(if starred { "★" } else { "☆" })
                // The star is not a row click: it must not open the profile.
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if let Some(on_star) = &on_star {
                        on_star(uid, window, cx);
                    }
                })
        });
        match portrait {
            Some(portrait) => div()
                .w_full()
                .min_w(px(0.))
                .flex()
                .items_center()
                .gap_2()
                .children(star)
                .child(portrait)
                .when(
                    kind == Some(PlayerColumn::Name) && self.is_my_club(row),
                    |cell| {
                        cell.child(
                            div()
                                .size(px(6.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(cx.theme().success),
                        )
                    },
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .when(muted, |cell| cell.text_color(cx.theme().muted_foreground))
                        .child(text),
                )
                .into_any_element(),
            None => div()
                .truncate()
                .when(muted, |cell| cell.text_color(cx.theme().muted_foreground))
                .child(text)
                .into_any_element(),
        }
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let message = if self.players.is_empty() {
            "The snapshot holds no player rows."
        } else {
            "No players match these filters."
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(message)
            .into_any_element()
    }
}

/// The table state for a fresh row set, in the table's own order.
///
/// `gpui-component`'s own sorting stays off: it reorders nothing itself, it only reports the
/// click, and its arrow would compete with the one the delegate writes. The delegate does the
/// ordering, because only it knows which rows the filter kept.
#[cfg_attr(not(test), allow(dead_code))]
pub fn state(
    players: Rc<Vec<PlayerView>>,
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    sidebar_collapsed: bool,
    highlight_club_uid: Option<u32>,
    window: &mut Window,
    cx: &mut Context<TableState<PlayerTable>>,
) -> TableState<PlayerTable> {
    let available = crate::app::table_available_width(window, sidebar_collapsed);
    TableState::new(
        PlayerTable::new(players, visible, graphics, available, highlight_club_uid),
        window,
        cx,
    )
    .sortable(false)
    .col_movable(false)
}

/// Build a player table state configured with optional columns, nation names and display prefs.
#[allow(clippy::too_many_arguments)]
pub fn state_with_columns(
    players: Rc<Vec<PlayerView>>,
    visible: Rc<Vec<u32>>,
    graphics: Rc<Graphics>,
    sidebar_collapsed: bool,
    highlight_club_uid: Option<u32>,
    enabled_optional: &[String],
    nations: Rc<HashMap<i64, String>>,
    preferences: Preferences,
    save_year: Option<i32>,
    window: &mut Window,
    cx: &mut Context<TableState<PlayerTable>>,
) -> TableState<PlayerTable> {
    let available = crate::app::table_available_width(window, sidebar_collapsed);
    TableState::new(
        PlayerTable::new(players, visible, graphics, available, highlight_club_uid).with_columns(
            enabled_optional,
            nations,
            preferences,
            save_year,
        ),
        window,
        cx,
    )
    .sortable(false)
    .col_movable(false)
}

/// Show the rows a filter keeps. When they differ from the rows shown, the table goes back to
/// its first row — the best matches of a sort are at the top — and the selection follows the
/// player rather than the row position.
pub fn show_rows(
    state: &mut PlayerTableState,
    visible: Rc<Vec<u32>>,
    cx: &mut Context<PlayerTableState>,
) {
    let unchanged = state.delegate().filtered == visible;
    state.delegate_mut().show(visible);
    if !unchanged {
        reordered(state, cx);
    }
    cx.notify();
}

/// After a sort or a new filter: the table's own selection names a row position, which now
/// holds someone else, so it is dropped and the delegate highlights the selected player's new
/// row; the view returns to the top so the first results are not hidden above the fold.
fn reordered(state: &mut PlayerTableState, cx: &mut Context<PlayerTableState>) {
    if state.selected_row().is_some() {
        state.clear_selection(cx);
    }
    let delegate = state.delegate_mut();
    delegate.draws_selection = delegate.selected_uid.is_some();
    state.scroll_to_row(0, cx);
}

/// A row count for the section header.
pub fn count_label(visible: usize, total: usize) -> String {
    if visible == total {
        format!("{total} players")
    } else {
        format!("{visible} of {total} players")
    }
}

/// The table's element type appears in `AnyElement` positions; keeping the alias here means
/// the window code does not name the component's generics.
pub type PlayerTableState = TableState<PlayerTable>;

#[cfg(test)]
mod tests {
    use super::*;
    use fm_store::PlayerRow;

    fn player(name: &str, age: Option<i64>, club: Option<&str>) -> PlayerView {
        PlayerView::new(PlayerRow {
            uid: 1,
            unique_id: None,
            name: String::from(name),
            club_uid: None,
            club: club.map(String::from),
            club_gender: None,
            nation_id: None,
            age,
            current_ability: 100,
            potential_ability: None,
            wage: None,
            contract_end: None,
            transfer_value: None,
            positions: Vec::new(),
            position_ratings: Vec::new(),
        })
    }

    /// Rows 0, 1 and 2 in the order the catalog emitted them.
    fn roster() -> PlayerTable {
        let players = vec![
            player("Ada", Some(30), Some("Zeta FC")),
            player("Bo", None, None),
            player("Cy", Some(9), Some("alpha United")),
        ];
        PlayerTable::new(
            Rc::new(players),
            Rc::new(vec![0, 1, 2]),
            Rc::new(Graphics::default()),
            1200.,
            None,
        )
    }

    fn names(table: &PlayerTable) -> Vec<String> {
        (0..table.visible.len())
            .map(|row| table.cell(row, 0).0.to_string())
            .collect()
    }

    #[test]
    fn the_age_column_orders_as_numbers_and_an_absent_age_comes_last() {
        let mut table = roster();
        table.sort_by(3);
        assert_eq!(names(&table), ["Cy", "Ada", "Bo"]);
        table.sort_by(3);
        assert_eq!(names(&table), ["Ada", "Cy", "Bo"]);
        table.sort_by(3);
        assert_eq!(names(&table), ["Ada", "Bo", "Cy"], "the table's own order");
    }

    #[test]
    fn the_club_column_orders_by_name_and_the_clubless_rows_come_last() {
        let mut table = roster();
        table.sort_by(1);
        assert_eq!(names(&table), ["Cy", "Ada", "Bo"]);
        assert_eq!(
            table.cell(2, 1).0.to_string(),
            "no club",
            "the clubless row lost the words its cell writes"
        );
    }

    #[test]
    fn my_club_highlight_matches_uid_and_follows_filtered_sorted_rows() {
        let mut home = player("Ada", Some(28), Some("SL Benfica"));
        home.row.club_uid = Some(1487);
        let mut other = player("Bo", Some(23), Some("SL Benfica"));
        // Deliberately the same display name: membership must not come from strings.
        other.row.club_uid = Some(9000);
        let mut youth = player("Cy", Some(18), Some("Benfica B"));
        youth.row.club_uid = Some(1487);
        let mut table = PlayerTable::new(
            Rc::new(vec![home, other, youth]),
            Rc::new(vec![0, 1, 2]),
            Rc::new(Graphics::default()),
            1000.,
            None,
        );
        assert!(!(0..3).any(|row| table.is_my_club(row)));
        table.set_highlight_club(Some(1487));
        assert!(table.is_my_club(0));
        assert!(!table.is_my_club(1));
        assert!(
            table.is_my_club(2),
            "the youth team belongs to the same club"
        );

        // A filter retains rows 2 and 1 in a new order; the highlight follows the
        // underlying player, not the row index or its text.
        table.show(Rc::new(vec![2, 1]));
        assert!(table.is_my_club(0));
        assert!(!table.is_my_club(1));
        table.sort_by(0);
        assert!(!table.is_my_club(0));
        assert!(table.is_my_club(1));
        table.set_highlight_club(None);
        assert!(!(0..2).any(|row| table.is_my_club(row)));
    }

    #[test]
    fn text_columns_auto_fit_names_clubs_and_positions_but_leave_numbers_readable() {
        let mut long = player(
            "Alexandre Maximiliano Constantinou",
            Some(25),
            Some("Atlético Football Club International de Portugal"),
        );
        long.row.positions = vec!["AM (L)".into(), "AM (R)".into(), "ST (C)".into()];
        let table = PlayerTable::new(
            Rc::new(vec![long]),
            Rc::new(vec![0]),
            Rc::new(Graphics::default()),
            620.,
            None,
        );
        let name_width = f32::from(table.columns[0].width);
        let club_width = f32::from(table.columns[1].width);
        let pos_width = f32::from(table.columns[2].width);
        assert!(
            (180.0..=220.0).contains(&name_width),
            "name width {name_width} should be capped so numeric columns stay visible"
        );
        assert!(
            (150.0..=200.0).contains(&club_width),
            "club width {club_width} should be capped so numeric columns stay visible"
        );
        assert!(
            (76.0..=96.0).contains(&pos_width),
            "position width {pos_width} should stay compact"
        );
        assert!(
            table
                .columns
                .iter()
                .map(|column| f32::from(column.width))
                .sum::<f32>()
                > 620.,
            "columns should still overflow horizontally on narrow windows instead of crushing numbers",
        );
        assert_eq!(f32::from(table.columns[3].width), 64.);
        assert!(table.columns.iter().all(|column| column.resizable));
    }

    #[test]
    fn compact_money_range_formats_raw_symbol_and_code_currencies() {
        let raw_prefs = Preferences::default();
        assert_eq!(
            compact_money_range(&raw_prefs, 12_000, 17_000),
            "12K–17K raw"
        );

        let euro_sym = Preferences {
            currency_code: String::from("€"),
            ..Preferences::default()
        };
        assert_eq!(compact_money_range(&euro_sym, 12_000, 17_000), "€12K–€17K");

        let euro_code = Preferences {
            currency_code: String::from("EUR"),
            ..Preferences::default()
        };
        assert_eq!(
            compact_money_range(&euro_code, 12_000, 17_000),
            "12K–17K EUR"
        );
    }

    /// One click on a header, in a headless window: the mounting, the layout and the click are
    /// the ones the real window gives the table, so this covers the path from the arrow a reader
    /// sees back to the order the delegate holds.
    #[gpui::test]
    fn a_click_on_the_age_header_orders_the_rows_by_age(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (table, cx) = cx.add_window_view(|window, cx| {
            let players = vec![
                player("Ada", Some(30), Some("Zeta FC")),
                player("Bo", None, None),
                player("Cy", Some(9), Some("alpha United")),
            ];
            state(
                Rc::new(players),
                Rc::new(vec![0, 1, 2]),
                Rc::new(Graphics::default()),
                false,
                None,
                window,
                cx,
            )
        });
        cx.run_until_parked();
        let age = cx
            .debug_bounds("sort-age")
            .expect("the age header was not laid out");

        cx.simulate_click(age.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let ordered = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, app| names(table.read(app).delegate()))
        };
        assert_eq!(ordered(cx), ["Cy", "Ada", "Bo"]);

        cx.simulate_click(age.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(ordered(cx), ["Ada", "Cy", "Bo"]);

        cx.simulate_click(age.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(ordered(cx), ["Ada", "Bo", "Cy"]);
    }

    #[test]
    fn a_new_filter_keeps_the_order_and_a_new_row_set_starts_unsorted() {
        let mut table = roster();
        table.sort_by(3);
        // The filter keeps Ada and Cy, in the catalog's own order.
        table.show(Rc::new(vec![0, 2]));
        assert_eq!(
            names(&table),
            ["Cy", "Ada"],
            "the sort was lost with the filter"
        );
        assert_eq!(table.row_at(0).unwrap().0, 2);
        assert_eq!(table.row_at(0).unwrap().1.name, "Cy");
        assert_eq!(table.row_at(1).unwrap().1.name, "Ada");
        assert!(table.row_at(2).is_none());

        // A new row set rebuilds the delegate, and a rebuilt table is in its own order.
        let fresh = roster();
        assert_eq!(fresh.sort.column(), None);
        assert_eq!(names(&fresh), ["Ada", "Bo", "Cy"]);
    }

    #[test]
    fn optional_columns_follow_canonical_order_and_format_values() {
        let mut p1 = player("Diogo", Some(24), Some("SL Benfica"));
        p1.row.nation_id = Some(162);
        p1.row.current_ability = 155;
        p1.row.potential_ability = Some(170);
        p1.row.transfer_value = Some(18_500_000);
        p1.row.wage = Some(45_000);
        p1.row.contract_end = Some(String::from("2029-06-30"));
        p1.row.positions = vec![String::from("ST")];
        p1.row.position_ratings = vec![(String::from("AMC"), 15), (String::from("STC"), 20)];

        let mut p2 = player("Mystery", Some(19), None);
        p2.row.nation_id = Some(999);
        p2.row.current_ability = 0;
        p2.row.transfer_value = Some(0);
        p2.row.wage = None;
        p2.row.contract_end = None;

        let mut nations = HashMap::new();
        nations.insert(162, String::from("Portugal"));
        let prefs = Preferences {
            currency_code: String::from("€"),
            wage_period: preferences::WagePeriod::Weekly,
            date_style: preferences::DateStyle::European,
            ..Preferences::default()
        };

        // Pass keys out of order; table must normalize to OPTIONAL_PLAYER_COLUMNS order.
        let enabled = vec![
            String::from("best_role"),
            String::from("value"),
            String::from("nationality"),
            String::from("contract_end"),
            String::from("est_value"),
            String::from("wage"),
        ];
        let table = PlayerTable::new(
            Rc::new(vec![p1, p2]),
            Rc::new(vec![0, 1]),
            Rc::new(Graphics::default()),
            1400.,
            None,
        )
        .with_columns(&enabled, Rc::new(nations), prefs, Some(2026));

        let headers: Vec<&str> = table.columns.iter().map(|c| c.name.as_ref()).collect();
        assert_eq!(
            headers,
            [
                "Name",
                "Club",
                "Position",
                "Age",
                "CA",
                "PA",
                "Nationality",
                "Wage",
                "Value",
                "Est. Value",
                "Contract",
                "Best Role",
            ]
        );
        assert_eq!(table.cell(0, 6).0.as_ref(), "Portugal");
        assert_eq!(table.cell(1, 6).0.as_ref(), "999");
        assert_eq!(table.cell(0, 7).0.as_ref(), "€45,000/wk");
        assert_eq!(table.cell(1, 7), (SharedString::from("—"), true));
        assert_eq!(table.cell(0, 8).0.as_ref(), "€18,500,000");
        assert_eq!(table.cell(1, 8), (SharedString::from("—"), true));
        assert!(table.cell(0, 9).0.starts_with('€'));
        assert!(table.cell(0, 9).0.contains('–'));
        assert_eq!(table.cell(1, 9), (SharedString::from("—"), true));
        assert_eq!(table.cell(0, 10).0.as_ref(), "30/06/2029");
        assert_eq!(table.cell(1, 10), (SharedString::from("—"), true));
        assert_eq!(table.cell(0, 11).0.as_ref(), "Striker");
        assert_eq!(table.cell(1, 11), (SharedString::from("—"), true));
    }

    #[test]
    fn value_est_value_and_wage_sort_numerically_with_missing_last() {
        let mut high = player("High", Some(25), Some("Club A"));
        high.row.current_ability = 175;
        high.row.potential_ability = Some(180);
        high.row.transfer_value = Some(1_500_000);
        high.row.wage = Some(100_000);

        let mut low = player("Low", Some(25), Some("Club B"));
        low.row.current_ability = 110;
        low.row.potential_ability = Some(115);
        low.row.transfer_value = Some(9_000);
        low.row.wage = Some(9_000);

        let mut mid = player("Mid", Some(25), Some("Club C"));
        mid.row.current_ability = 145;
        mid.row.potential_ability = Some(150);
        mid.row.transfer_value = Some(100_000);
        mid.row.wage = Some(25_000);

        let mut missing = player("Missing", Some(25), Some("Club D"));
        missing.row.current_ability = 0;
        missing.row.transfer_value = None;
        missing.row.wage = None;

        let prefs = Preferences {
            currency_code: String::from("€"),
            ..Preferences::default()
        };
        let enabled = vec![
            String::from("wage"),
            String::from("value"),
            String::from("est_value"),
        ];
        let mut table = PlayerTable::new(
            Rc::new(vec![high, low, mid, missing]),
            Rc::new(vec![0, 1, 2, 3]),
            Rc::new(Graphics::default()),
            1400.,
            None,
        )
        .with_columns(&enabled, Rc::new(HashMap::new()), prefs, Some(2026));

        // Wage is column 6: 9k < 25k < 100k, Missing last in both directions.
        table.sort_by(6);
        assert_eq!(names(&table), ["Low", "Mid", "High", "Missing"]);
        assert_eq!(table.visible_order(), &[1, 2, 0, 3]);
        table.sort_by(6);
        assert_eq!(names(&table), ["High", "Mid", "Low", "Missing"]);

        // Value is column 7: 9k < 100k < 1.5M, Missing last in both directions.
        table.sort_by(7);
        assert_eq!(names(&table), ["Low", "Mid", "High", "Missing"]);
        table.sort_by(7);
        assert_eq!(names(&table), ["High", "Mid", "Low", "Missing"]);

        // Est. Value is column 8: CA 110 < CA 145 < CA 175, CA 0 (Missing) last.
        table.sort_by(8);
        assert_eq!(names(&table), ["Low", "Mid", "High", "Missing"]);
        table.sort_by(8);
        assert_eq!(names(&table), ["High", "Mid", "Low", "Missing"]);
    }

    #[test]
    fn empty_names_and_positions_display_dash_and_sort_last() {
        let mut blank_name = player("   ", Some(22), Some("Club A"));
        blank_name.row.positions = vec![String::from("DC")];
        let mut no_pos = player("Zara", Some(22), Some("Club B"));
        no_pos.row.positions = Vec::new();
        let mut normal = player("Alex", Some(22), Some("Club C"));
        normal.row.positions = vec![String::from("ST")];

        let mut table = PlayerTable::new(
            Rc::new(vec![blank_name, no_pos, normal]),
            Rc::new(vec![0, 1, 2]),
            Rc::new(Graphics::default()),
            1200.,
            None,
        );

        assert_eq!(table.cell(0, 0), (SharedString::from("—"), true));
        assert_eq!(table.cell(1, 2), (SharedString::from("—"), true));

        // Sort Name ascending & descending: blank name stays last both ways.
        table.sort_by(0);
        assert_eq!(names(&table), ["Alex", "Zara", "—"]);
        table.sort_by(0);
        assert_eq!(names(&table), ["Zara", "Alex", "—"]);

        // Sort Position ascending & descending: empty position stays last both ways.
        table.sort_by(2);
        assert_eq!(names(&table), ["—", "Alex", "Zara"]);
        table.sort_by(2);
        assert_eq!(names(&table), ["Alex", "—", "Zara"]);
    }

    #[test]
    fn fit_to_fills_wide_viewports_without_stretching_numeric_columns() {
        let mut table = roster();
        let edge = 1200. - table_width::TRAILING_GUTTER;
        let sum: f32 = table.columns.iter().map(|c| f32::from(c.width)).sum();
        assert!((sum - edge).abs() < 0.01);
        assert!(!table.overflows(1200.));
        assert_eq!(f32::from(table.columns[3].width), 64.);

        assert!(table.fit_to(1600.));
        let expanded: f32 = table.columns.iter().map(|c| f32::from(c.width)).sum();
        assert!((expanded - (1600. - table_width::TRAILING_GUTTER)).abs() < 0.01);
        assert_eq!(f32::from(table.columns[3].width), 64.);
        assert!(!table.fit_to(1600.));

        table.resized_by_hand();
        assert!(!table.fit_to(1300.));
    }
}
