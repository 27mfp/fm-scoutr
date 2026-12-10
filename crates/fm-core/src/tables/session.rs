//! Reuse decoded sections and indexes across the tables of one open save.

use std::cell::OnceCell;
use std::time::Instant;

use crate::clubs::{self, IndexRead};
use crate::container::{Container, Error, Result};
use crate::fixtures::{self, CalendarRead};
use crate::info::SaveInfo;
use crate::layouts::{fm26, fm27};
use crate::managed_clubs::{self, ManagedClubTable};
use crate::names::CompetitionNames;
use crate::players::{self, Player, PlayerBatch, PlayerIndex, PlayerWindow};
use crate::scan::{self, NamePools};
use crate::stadiums::{self, GroundIndex};
use crate::staff::{self, StaffTable};
use crate::stages::{self, StageIndex};
use crate::tables::{Projection, TableId, TableRead};
use crate::tactics::TacticsTables;
use crate::training::{self, TrainingTables};

/// The catalog's projection of one row, column by column.
///
/// A reader that decodes a table already holds these values before it writes the row's JSON,
/// so it projects them directly instead of making the store parse the JSON it just encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnValue<'a> {
    /// The row has no value here; its JSON holds `null` or omits the key.
    Null,
    Integer(i64),
    Text(&'a str),
}

impl ColumnValue<'_> {
    /// An integer column, `Null` where the row has no value.
    pub fn integer(value: Option<impl Into<i64>>) -> Self {
        match value {
            Some(value) => Self::Integer(value.into()),
            None => Self::Null,
        }
    }
}

/// One batch of rows as the store receives them.
///
/// `json` is the archive copy of each row and does not change with the projection. `columns`
/// holds the projected values row-major, `width` per row, in the order the catalog schema
/// declares them; a `width` of zero means this table's reader projects nothing yet, and the
/// store keeps projecting that table's columns in SQL.
pub struct RowBatch<'a> {
    pub json: &'a [String],
    pub width: usize,
    pub columns: &'a [ColumnValue<'a>],
}

/// The columns each season table projects from one decoded line.
pub(crate) const SEASON_COLUMNS: usize = 4;

/// One season row: its JSON line and the catalog values projected from the same decode.
pub(crate) struct SeasonRow {
    pub json: String,
    pub columns: [ColumnValue<'static>; SEASON_COLUMNS],
}

pub struct ReadSession<'a> {
    pub(crate) container: &'a Container,
    pub(crate) info: &'a SaveInfo,
    include_rules: bool,
    competition_names: Option<&'a CompetitionNames>,
    game_db: OnceCell<GameDatabase>,
    clubs: OnceCell<IndexRead>,
    name_pools: OnceCell<NamePools>,
    players: OnceCell<PlayerIndex>,
    player_table: OnceCell<PlayerBatch>,
    grounds: OnceCell<GroundIndex>,
    stages: OnceCell<StageIndex>,
    calendar: OnceCell<CalendarRead>,
    staff: OnceCell<StaffTable>,
    managed_clubs: OnceCell<ManagedClubTable>,
    tactics: OnceCell<TacticsTables>,
    training: OnceCell<TrainingTables>,
}

pub(crate) struct GameDatabase {
    pub bytes: Vec<u8>,
    pub elapsed_ms: f64,
}

impl<'a> ReadSession<'a> {
    /// Start a lazy read of an open save. Each index is built on its first use.
    pub fn new(container: &'a Container, info: &'a SaveInfo) -> Self {
        Self::with_rules(container, info, true)
    }

    pub(crate) fn with_rules(
        container: &'a Container,
        info: &'a SaveInfo,
        include_rules: bool,
    ) -> Self {
        Self {
            container,
            info,
            include_rules,
            competition_names: None,
            game_db: OnceCell::new(),
            clubs: OnceCell::new(),
            name_pools: OnceCell::new(),
            players: OnceCell::new(),
            player_table: OnceCell::new(),
            grounds: OnceCell::new(),
            stages: OnceCell::new(),
            calendar: OnceCell::new(),
            staff: OnceCell::new(),
            managed_clubs: OnceCell::new(),
            tactics: OnceCell::new(),
            training: OnceCell::new(),
        }
    }

    /// Name competitions from `names` while reading, as the reference does with a name map.
    pub fn with_competition_names(mut self, names: &'a CompetitionNames) -> Self {
        self.competition_names = Some(names);
        self
    }

    /// The supplied competition names, if any.
    pub(crate) fn competition_names(&self) -> Option<&CompetitionNames> {
        self.competition_names
    }

    /// Decode a registered table without repeating any shared work from an earlier call.
    pub fn read(&self, name: &str) -> Result<Option<TableRead>> {
        crate::tables::read_from(self, name)
    }

    /// Send rows in table order, with the columns the reader projects from them. Large season
    /// tables are encoded in bounded batches. Returns false when the table has no native reader.
    pub fn read_batches<E: From<Error>>(
        &self,
        name: &str,
        write: impl FnMut(RowBatch<'_>) -> std::result::Result<(), E>,
    ) -> std::result::Result<bool, E> {
        self.read_batches_season(name, None, None, write)
    }

    /// Deliver catalog import batches without materializing the entire players JSON table.
    /// The snapshot writer consumes each batch immediately; row order and columns are unchanged.
    pub fn read_import_batches<E: From<Error>>(
        &self,
        name: &str,
        write: impl FnMut(RowBatch<'_>) -> std::result::Result<(), E>,
    ) -> std::result::Result<bool, E> {
        self.read_batches_inner(name, None, None, 256, write)
    }

    /// The same, keeping only the rows of `season` for the table that carries a season, and
    /// building at most `limit` rows of it.
    ///
    /// Both narrowings run on the decoded row and before its JSON is written, because writing the
    /// line is what a whole-table read spends its time on: the history table holds 351,589 rows
    /// and one season of it is 15,389. `limit` stops the walk once enough rows are built, so a
    /// two-hundred-row read costs two hundred rows rather than the whole table's JSON.
    pub fn read_batches_season<E: From<Error>>(
        &self,
        name: &str,
        season: Option<u16>,
        limit: Option<usize>,
        write: impl FnMut(RowBatch<'_>) -> std::result::Result<(), E>,
    ) -> std::result::Result<bool, E> {
        self.read_batches_inner(name, season, limit, usize::MAX, write)
    }

    fn read_batches_inner<E: From<Error>>(
        &self,
        name: &str,
        season: Option<u16>,
        limit: Option<usize>,
        player_batch_size: usize,
        mut write: impl FnMut(RowBatch<'_>) -> std::result::Result<(), E>,
    ) -> std::result::Result<bool, E> {
        let projection = TableId::from_name(name)
            .map(TableId::projection)
            .unwrap_or(Projection::Rows);
        match projection {
            Projection::SeasonHistory | Projection::SeasonStats => {
                let mut rows = SeasonBatch::new(&mut write);
                if projection == Projection::SeasonHistory {
                    crate::season::visit_history_rows(self, season, limit, |row| rows.push(row))?;
                } else {
                    crate::season::visit_current_rows(self, limit, |row| rows.push(row))?;
                }
                rows.finish()?;
            }
            Projection::Players => {
                let table = &self.players()?.table;
                players::write_projected_batches(
                    &table.players,
                    table.layout,
                    player_batch_size,
                    &mut write,
                )?;
            }
            Projection::Rows => {
                let Some(table) = self.read(name)? else {
                    return Ok(false);
                };
                write(RowBatch {
                    json: &table.rows,
                    width: 0,
                    columns: &[],
                })?;
            }
        }
        Ok(true)
    }

    pub(crate) fn game_db(&self) -> Result<&GameDatabase> {
        get_or_load(&self.game_db, || {
            let started = Instant::now();
            let bytes = self.container.section("game_db")?;
            Ok(GameDatabase {
                bytes,
                elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
            })
        })
    }

    pub(crate) fn clubs(&self) -> Result<&IndexRead> {
        get_or_load(&self.clubs, || {
            let layout = clubs::club_layouts_for(self.info)?;
            clubs::read_index(&self.game_db()?.bytes, &layout)
        })
    }

    /// The three name pools, located but not decoded: a person field needs only these, so a
    /// reader that names people without reading player records never pays for the records.
    pub(crate) fn name_pools(&self) -> Result<&NamePools> {
        get_or_load(&self.name_pools, || {
            let layout = self
                .info
                .game
                .strip_prefix("FM")
                .and_then(|major| major.parse::<u16>().ok())
                .and_then(scan::player_layouts)
                .map(|(_, _, pools)| pools)
                .ok_or_else(|| {
                    Error::Corrupt(format!(
                        "{} is a game this reader carries no name pools for",
                        self.info.game
                    ))
                })?;
            scan::locate_name_pools(&self.game_db()?.bytes, layout)
        })
    }

    pub(crate) fn player_index(&self) -> Result<&PlayerIndex> {
        get_or_load(&self.players, || {
            PlayerIndex::load(&self.game_db()?.bytes, self.info)
        })
    }

    pub(crate) fn players(&self) -> Result<&PlayerBatch> {
        get_or_load(&self.player_table, || players::read_from(self))
    }

    pub(crate) fn visit_players(
        &self,
        mut visit: impl FnMut(usize, &Player, PlayerWindow) -> Result<()>,
    ) -> Result<()> {
        if let Some(batch) = self.player_table.get() {
            for (position, (player, window)) in batch.rows().enumerate() {
                visit(position, player, window)?;
            }
        } else {
            let index = self.player_index()?;
            let bytes = &self.game_db()?.bytes;
            let clubs = &self.clubs()?.index;
            for (position, row) in index.rows(bytes, clubs).enumerate() {
                let (player, window) = row?;
                visit(position, &player, window)?;
            }
        }
        Ok(())
    }

    pub(crate) fn grounds(&self) -> Result<&GroundIndex> {
        get_or_load(&self.grounds, || {
            let layout = stadiums::stadium_layouts_for(self.info)?;
            stadiums::read_index(&self.game_db()?.bytes, layout)
        })
    }

    pub(crate) fn stages(&self) -> Result<&StageIndex> {
        get_or_load(&self.stages, || {
            let layouts = fixtures::fixture_layouts_for(self.info)?;
            stages::read_stage_index(&self.game_db()?.bytes, layouts.stages)
        })
    }

    /// The staff decode, shared by the `staff` table and the `staff-lists` table it also
    /// builds: one save needs one pass over the staff objects, not one per table.
    pub(crate) fn staff(&self) -> Result<&StaffTable> {
        get_or_load(&self.staff, || staff::read_from(self))
    }

    /// The managed clubs decode, shared by the `managed-clubs` table and every table that needs
    /// the club the save's manager runs: one import resolves that club once rather than once per
    /// table that asks for it.
    pub(crate) fn managed_clubs(&self) -> Result<&ManagedClubTable> {
        get_or_load(&self.managed_clubs, || managed_clubs::read_from(self))
    }

    /// The `tactics`, `set-pieces` and `selections` tables, which are one walk over
    /// `tactics_man`: whichever of the three is asked for first pays for the walk, and the three
    /// share its result.
    pub(crate) fn tactics_tables(&self) -> Result<&TacticsTables> {
        get_or_load(&self.tactics, || crate::tactics::read_tables(self))
    }

    /// The training walk, shared by the `training` table and the `mentoring` table it also
    /// builds: the section holds both, so one import walks it once, not once per table.
    pub(crate) fn training(&self) -> Result<&TrainingTables> {
        get_or_load(&self.training, || training::read_from(self))
    }

    pub(crate) fn calendar(&self) -> Result<&CalendarRead> {
        get_or_load(&self.calendar, || {
            let rule_layout = self.include_rules.then_some(match self.info.game.as_str() {
                "FM26" => &fm26::RULES_PREAMBLES,
                _ => &fm27::RULES_PREAMBLES,
            });
            fixtures::read_from(self, rule_layout)
        })
    }
}

fn get_or_load<T>(slot: &OnceCell<T>, build: impl FnOnce() -> Result<T>) -> Result<&T> {
    if let Some(value) = slot.get() {
        return Ok(value);
    }
    let value = build()?;
    Ok(slot.get_or_init(|| value))
}

struct SeasonBatch<'a, F> {
    write: &'a mut F,
    json: Vec<String>,
    columns: Vec<ColumnValue<'static>>,
}

impl<F, E> SeasonBatch<'_, F>
where
    F: FnMut(RowBatch<'_>) -> std::result::Result<(), E>,
{
    const CAPACITY: usize = 256;

    fn new(write: &mut F) -> SeasonBatch<'_, F> {
        SeasonBatch {
            write,
            json: Vec::with_capacity(Self::CAPACITY),
            columns: Vec::with_capacity(Self::CAPACITY * SEASON_COLUMNS),
        }
    }

    fn push(&mut self, row: SeasonRow) -> std::result::Result<(), E> {
        self.json.push(row.json);
        self.columns.extend(row.columns);
        if self.json.len() == Self::CAPACITY {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> std::result::Result<(), E> {
        if self.json.is_empty() {
            return Ok(());
        }
        (self.write)(RowBatch {
            json: &self.json,
            width: SEASON_COLUMNS,
            columns: &self.columns,
        })?;
        self.json.clear();
        self.columns.clear();
        Ok(())
    }

    fn finish(mut self) -> std::result::Result<(), E> {
        self.flush()
    }
}
