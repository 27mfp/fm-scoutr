//! Reuse decoded sections and indexes across the tables of one open save.

use std::cell::OnceCell;
use std::time::Instant;

use crate::clubs::{self, IndexRead};
use crate::container::{Container, Error, Result};
use crate::fixtures::{self, CalendarRead};
use crate::info::SaveInfo;
use crate::layouts::{fm26, fm27};
use crate::players::{self, Player, PlayerBatch, PlayerIndex, PlayerWindow};
use crate::stadiums::{self, GroundIndex};
use crate::stages::{self, StageIndex};
use crate::tables::TableRead;

pub struct ReadSession<'a> {
    pub(crate) container: &'a Container,
    pub(crate) info: &'a SaveInfo,
    include_rules: bool,
    game_db: OnceCell<GameDatabase>,
    clubs: OnceCell<IndexRead>,
    players: OnceCell<PlayerIndex>,
    player_table: OnceCell<PlayerBatch>,
    grounds: OnceCell<GroundIndex>,
    stages: OnceCell<StageIndex>,
    calendar: OnceCell<CalendarRead>,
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
            game_db: OnceCell::new(),
            clubs: OnceCell::new(),
            players: OnceCell::new(),
            player_table: OnceCell::new(),
            grounds: OnceCell::new(),
            stages: OnceCell::new(),
            calendar: OnceCell::new(),
        }
    }

    /// Decode a registered table without repeating any shared work from an earlier call.
    pub fn read(&self, name: &str) -> Result<Option<TableRead>> {
        crate::tables::read_from(self, name)
    }

    /// Send rows in table order. Large season tables are encoded in bounded batches.
    /// Returns false when the table has no native reader.
    pub fn read_batches<E: From<Error>>(
        &self,
        name: &str,
        mut write: impl FnMut(&[String]) -> std::result::Result<(), E>,
    ) -> std::result::Result<bool, E> {
        match name {
            "player-season-history" | "player-season-stats" => {
                let mut rows = BatchRows::new(&mut write);
                if name == "player-season-history" {
                    crate::season::visit_history_rows(self, |row| rows.push(row))?;
                } else {
                    crate::season::visit_current_rows(self, |row| rows.push(row))?;
                }
                rows.finish()?;
            }
            _ => {
                let Some(table) = self.read(name)? else {
                    return Ok(false);
                };
                write(&table.rows)?;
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

struct BatchRows<F> {
    write: F,
    rows: Vec<String>,
}

impl<F, E> BatchRows<F>
where
    F: FnMut(&[String]) -> std::result::Result<(), E>,
{
    const CAPACITY: usize = 256;

    fn new(write: F) -> Self {
        Self {
            write,
            rows: Vec::with_capacity(Self::CAPACITY),
        }
    }

    fn push(&mut self, row: String) -> std::result::Result<(), E> {
        self.rows.push(row);
        if self.rows.len() == Self::CAPACITY {
            (self.write)(&self.rows)?;
            self.rows.clear();
        }
        Ok(())
    }

    fn finish(mut self) -> std::result::Result<(), E> {
        if !self.rows.is_empty() {
            (self.write)(&self.rows)?;
        }
        Ok(())
    }
}
