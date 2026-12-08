//! Table projections and indexes for the SQLite catalog.

use std::fmt::Write;

use rusqlite::{Connection, TransactionBehavior};

use crate::{Error, Result};

const APPLICATION_ID: i64 = 0x464D5343;
const VERSION: i64 = 6;

const CATALOG: &str = "
CREATE TABLE snapshots (
    id INTEGER PRIMARY KEY,
    source TEXT NOT NULL,
    save_name TEXT NOT NULL,
    game TEXT NOT NULL,
    build TEXT NOT NULL,
    game_date TEXT,
    size_bytes INTEGER NOT NULL,
    imported_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;
CREATE TABLE imported_tables (
    save_id INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    row_count INTEGER NOT NULL,
    dictionary BLOB NOT NULL,
    PRIMARY KEY (save_id, name)
) STRICT, WITHOUT ROWID;
CREATE VIRTUAL TABLE search_names USING fts5(
    name, save_id UNINDEXED, kind UNINDEXED, uid UNINDEXED,
    tokenize='unicode61 remove_diacritics 2'
);
";

pub(super) struct Table {
    pub name: &'static str,
    pub sql: &'static str,
    columns: &'static [Column],
    pub search: Option<(&'static str, &'static str)>,
}

struct Column {
    name: &'static str,
    sql_type: &'static str,
    path: &'static str,
}

const fn integer(name: &'static str, path: &'static str) -> Column {
    Column {
        name,
        sql_type: "INTEGER",
        path,
    }
}

const fn text(name: &'static str, path: &'static str) -> Column {
    Column {
        name,
        sql_type: "TEXT",
        path,
    }
}

pub(super) const TABLES: &[Table] = &[
    Table {
        name: "affiliates",
        sql: "affiliates",
        search: None,
        columns: &[integer("group_index", "$.group_index")],
    },
    Table {
        name: "clubs",
        sql: "clubs",
        search: Some(("uid", "name")),
        columns: &[
            integer("uid", "$.uid"),
            text("name", "$.name"),
            text("short_name", "$.short_name"),
            integer("nation_id", "$.nation_id"),
            integer("reputation", "$.reputation"),
            integer("gender_code", "$.gender_code"),
        ],
    },
    Table {
        name: "competition-rules",
        sql: "competition_rules",
        search: None,
        columns: &[integer("competition_id", "$.competition_id")],
    },
    Table {
        name: "competitions",
        sql: "competitions",
        search: None,
        columns: &[
            integer("id", "$.id"),
            integer("database_id", "$.database_id"),
            text("name", "$.name"),
        ],
    },
    Table {
        name: "contracts",
        sql: "contracts",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid"),
            integer("club_uid", "$.club_uid"),
            integer("wage", "$.wage"),
            text("end_date", "$.end"),
        ],
    },
    Table {
        name: "facilities",
        sql: "facilities",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid"),
            integer("corporate_facilities_code", "$.corporate_facilities_code"),
        ],
    },
    Table {
        name: "finances",
        sql: "finances",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid"),
            text("month", "$.month"),
            integer("balance", "$.balance"),
            integer("net", "$.net"),
        ],
    },
    Table {
        name: "fixtures",
        sql: "fixtures",
        search: None,
        columns: &[
            text("date", "$.date"),
            integer("stage_id", "$.stage_id"),
            integer("competition_id", "$.competition_id"),
            integer("home_team_id", "$.home_team_id"),
            integer("away_team_id", "$.away_team_id"),
        ],
    },
    Table {
        name: "injuries",
        sql: "injuries",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid"),
            integer("club_uid", "$.club_uid"),
            integer("type_id", "$.type_id"),
            text("date", "$.date"),
            text("kind", "$.kind"),
        ],
    },
    Table {
        name: "injury-types",
        sql: "injury_types",
        search: None,
        columns: &[integer("id", "$.id"), text("name", "$.name")],
    },
    Table {
        name: "job-vacancies",
        sql: "job_vacancies",
        search: None,
        columns: &[
            integer("team_id", "$.team_id"),
            integer("club_uid", "$.club_uid"),
            text("advertised_date", "$.advertised_date"),
            integer("competition_id", "$.competition_id"),
        ],
    },
    Table {
        name: "league-tables",
        sql: "league_tables",
        search: None,
        columns: &[integer("competition_id", "$.competition_id")],
    },
    Table {
        name: "managed-clubs",
        sql: "managed_clubs",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid"),
            text("club_name", "$.club_name"),
            integer("manager_staff_uid", "$.manager_staff_uid"),
        ],
    },
    Table {
        name: "mentoring",
        sql: "mentoring",
        search: None,
        columns: &[
            integer("team_id", "$.team_id"),
            integer("club_uid", "$.club_uid"),
            integer("group_number", "$.group_number"),
        ],
    },
    Table {
        name: "nations",
        sql: "nations",
        search: None,
        columns: &[
            integer("nation_id", "$.nation_id"),
            integer("database_id", "$.database_id"),
        ],
    },
    Table {
        name: "officials",
        sql: "officials",
        search: None,
        columns: &[
            integer("referee_id", "$.referee_id"),
            integer("person_uid", "$.person_uid"),
            text("name", "$.name"),
        ],
    },
    Table {
        name: "player-match-stats",
        sql: "player_match_stats",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid"),
            text("date", "$.date"),
            integer("competition_id", "$.competition_id"),
        ],
    },
    Table {
        name: "player-season-history",
        sql: "player_season_history",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid"),
            integer("club_uid", "$.club_uid"),
            integer("season_year", "$.season_year"),
            text("kind", "$.kind"),
        ],
    },
    Table {
        name: "player-season-stats",
        sql: "player_season_stats",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid"),
            integer("club_uid", "$.club_uid"),
            text("kind", "$.kind"),
            integer("minutes", "$.minutes"),
        ],
    },
    Table {
        name: "players",
        sql: "players",
        search: Some(("uid", "name")),
        columns: &[
            integer("uid", "$.uid"),
            // The game's person UID, which every portrait pack is keyed by. The player row's
            // own `uid` is a different entity, so `uid` cannot stand in for it.
            integer("unique_id", "$.unique_id"),
            text("name", "$.name"),
            integer("club_uid", "$.club_uid"),
            integer("nation_id", "$.nation_id"),
            integer("age", "$.age"),
            integer("current_ability", "$.ability.current"),
            integer("potential_ability", "$.ability.potential"),
            integer("transfer_value", "$.transfer_value"),
        ],
    },
    Table {
        name: "selections",
        sql: "selections",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid"),
            integer("team_id", "$.team_id"),
            integer("player_uid", "$.player_uid"),
            integer("substitute", "$.substitute"),
            integer("slot", "$.slot"),
        ],
    },
    Table {
        name: "set-pieces",
        sql: "set_pieces",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid"),
            integer("team_id", "$.team_id"),
            integer("slot", "$.slot"),
            text("name", "$.name"),
        ],
    },
    Table {
        name: "staff",
        sql: "staff",
        search: Some(("uid", "name")),
        columns: &[
            integer("uid", "$.uid"),
            // The game's person UID, which every portrait pack is keyed by. The player row's
            // own `uid` is a different entity, so `uid` cannot stand in for it.
            integer("unique_id", "$.unique_id"),
            text("name", "$.name"),
            integer("club_uid", "$.club_uid"),
            text("job", "$.job"),
            integer("age", "$.age"),
            integer("current_ability", "$.ability.current"),
            integer("potential_ability", "$.ability.potential"),
        ],
    },
    Table {
        name: "staff-lists",
        sql: "staff_lists",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid"),
            integer("list_index", "$.list_index"),
        ],
    },
    Table {
        name: "stages",
        sql: "stages",
        search: None,
        columns: &[
            integer("id", "$.id"),
            integer("competition_id", "$.competition_id"),
            integer("previous_stage_id", "$.previous_stage_id"),
        ],
    },
    Table {
        name: "sponsorships",
        sql: "sponsorships",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid"),
            integer("kind_code", "$.kind_code"),
            text("start", "$.start"),
            text("end", "$.end"),
            integer("total_value", "$.total_value"),
        ],
    },
    Table {
        name: "squad-planner",
        sql: "squad_planner",
        search: None,
        columns: &[
            integer("season_offset", "$.season_offset"),
            integer("slot", "$.slot"),
        ],
    },
    Table {
        name: "stadiums",
        sql: "stadiums",
        search: Some(("uid", "name")),
        columns: &[
            integer("uid", "$.uid"),
            text("name", "$.name"),
            integer("owner_club_uid", "$.owner_club_uid"),
        ],
    },
    Table {
        name: "suspensions",
        sql: "suspensions",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid"),
            integer("competition_id", "$.competition_id"),
            text("issued_date", "$.issued_date"),
        ],
    },
    Table {
        name: "tactics",
        sql: "tactics",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid"),
            text("club_name", "$.club_name"),
            integer("team_id", "$.team_id"),
            integer("tactic_index", "$.index"),
            text("name", "$.name"),
            text("mentality", "$.mentality"),
        ],
    },
    Table {
        name: "training",
        sql: "training",
        search: None,
        columns: &[
            integer("team_id", "$.team_id"),
            integer("club_uid", "$.club_uid"),
            integer("team_slot", "$.team_slot"),
        ],
    },
    Table {
        name: "transfer-windows",
        sql: "transfer_windows",
        search: None,
        columns: &[
            integer("start_day", "$.start_day"),
            integer("start_month", "$.start_month"),
            integer("end_day", "$.end_day"),
            integer("end_month", "$.end_month"),
        ],
    },
];

pub(super) fn table(name: &str) -> Result<&'static Table> {
    TABLES
        .iter()
        .find(|table| table.name == name)
        .ok_or_else(|| Error::UnknownTable(name.to_owned()))
}

/// The Chat's conversations. Created with `IF NOT EXISTS` in both branches of [`initialize`] and
/// without a version bump, so a build that predates it still opens the catalog.
const CHAT: &str = "
CREATE TABLE IF NOT EXISTS chat_conversations (
    id INTEGER PRIMARY KEY,
    career TEXT NOT NULL,
    source TEXT,
    agent TEXT NOT NULL,
    session_id TEXT,
    title TEXT NOT NULL DEFAULT '',
    entries TEXT NOT NULL DEFAULT '[]',
    instructions TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;
CREATE INDEX IF NOT EXISTS chat_conversations_career_updated
    ON chat_conversations (career, updated_at);
";

pub(super) fn initialize(connection: &mut Connection) -> Result<()> {
    connection.pragma_update(None, "foreign_keys", true)?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if application_id(&transaction)? == 0 {
        let objects: i64 = transaction.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
            [],
            |row| row.get(0),
        )?;
        if objects != 0 {
            return Err(Error::WrongCatalog(
                "the database already belongs to another application".into(),
            ));
        }
        transaction.execute_batch(CATALOG)?;
        for table in TABLES {
            transaction.execute_batch(&table.schema())?;
        }
        transaction.execute_batch(CHAT)?;
        transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
        transaction.pragma_update(None, "user_version", VERSION)?;
    } else {
        // Every step only adds objects, so a catalog written by an older build keeps every
        // snapshot it committed and gains what the newer one reads.
        let version = check(&transaction)?;
        // A catalog written before the projection indexes were dropped still carries them.
        // Dropping is the one non-additive migration here: it is safe because no query plans to
        // these objects, and it runs once, on the version bump.
        if version < VERSION {
            drop_projection_indexes(&transaction)?;
        }
        // A port adds a table without a version bump of its own: the declared schema is
        // applied idempotently, so a catalog written before that port existed gains the table
        // the next time it is opened for write. Without this an import into an older catalog
        // fails on the first table it has never seen.
        for table in TABLES {
            transaction.execute_batch(&table.schema())?;
        }
        // Every column declared in `TABLES` (plus `row_hash`) is added where an older catalog
        // lacks it, without spending a catalog version: a table this build created already
        // declares them, and SQLite refuses a second column of the same name. Deriving the
        // migrations from `TABLES` keeps new projected columns (like `staff.unique_id`) from
        // being forgotten when migrating catalogs written by older builds.
        for table in TABLES {
            add_column(&transaction, table.sql, "row_hash", "INTEGER")?;
            for column in table.columns {
                add_column(&transaction, table.sql, column.name, column.sql_type)?;
            }
        }
        backfill_player_unique_ids(&transaction)?;
        transaction.execute_batch(CHAT)?;
        add_column(&transaction, "chat_conversations", "instructions", "TEXT")?;
        if version < VERSION {
            transaction.pragma_update(None, "user_version", VERSION)?;
        }
    }
    transaction.commit()?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    Ok(())
}

/// Drop every `{table}_{column}` index an older build created for a projected column.
///
/// The objects are named from the table's SQL name and the column's name, so the list can be
/// rebuilt from the schema this build declares; `IF EXISTS` makes a catalog that never had one
/// a no-op.
fn drop_projection_indexes(transaction: &rusqlite::Transaction<'_>) -> Result<()> {
    for table in TABLES {
        for column in table.columns {
            transaction.execute_batch(&format!(
                "DROP INDEX IF EXISTS {}_{};",
                table.sql, column.name
            ))?;
        }
    }
    Ok(())
}

/// Add one column to a migrated catalog, unless the table already declares it.
fn add_column(
    transaction: &rusqlite::Transaction<'_>,
    table: &str,
    column: &str,
    sql_type: &str,
) -> Result<()> {
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        (table, column),
        |row| row.get(0),
    )?;
    if !exists {
        transaction.execute_batch(&format!(
            "ALTER TABLE {table} ADD COLUMN {column} {sql_type};"
        ))?;
    }
    Ok(())
}

pub(super) fn check(connection: &Connection) -> Result<i64> {
    if application_id(connection)? != APPLICATION_ID {
        return Err(Error::WrongCatalog(
            "the database is not a Scoutr catalog".into(),
        ));
    }
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if !(1..=VERSION).contains(&version) {
        return Err(Error::WrongCatalog(format!(
            "catalog schema version {version} is unsupported"
        )));
    }
    Ok(version)
}

fn application_id(connection: &Connection) -> rusqlite::Result<i64> {
    connection.pragma_query_value(None, "application_id", |row| row.get(0))
}

impl Table {
    /// The columns that name one row's identity, for comparing two snapshots.
    ///
    /// A key is what a diff can say "this player changed" about, so it is declared only where
    /// the row really is one thing: a person, a club, a competition. A table whose rows have no
    /// identity of their own — a group of affiliates, a rules preamble — declares none, and a
    /// diff compares such a table by row content alone rather than inventing a key for it.
    ///
    /// A key need not be unique: two rows under one key are compared as a group, so a table
    /// whose rows repeat a key is compared correctly rather than rejected.
    pub fn key(&self) -> &'static [&'static str] {
        match self.name {
            "clubs" | "players" | "staff" | "stadiums" => &["uid"],
            "competitions" | "injury-types" | "stages" => &["id"],
            "nations" => &["nation_id"],
            "managed-clubs" | "facilities" => &["club_uid"],
            "finances" => &["club_uid", "month"],
            "league-tables" => &["competition_id"],
            "officials" => &["referee_id"],
            "job-vacancies" => &["team_id"],
            "staff-lists" => &["club_uid", "list_index"],
            "squad-planner" => &["season_offset", "slot"],
            "tactics" => &["club_uid", "team_id", "tactic_index"],
            "training" => &["club_uid", "team_id", "team_slot"],
            "mentoring" => &["club_uid", "team_id", "group_number"],
            "set-pieces" => &["club_uid", "team_id", "slot"],
            "selections" => &["club_uid", "team_id", "player_uid"],
            "contracts" => &["player_uid", "club_uid", "end_date"],
            "fixtures" => &["date", "stage_id", "home_team_id", "away_team_id"],
            "injuries" => &["player_uid", "date"],
            "suspensions" => &["player_uid", "competition_id", "issued_date"],
            "player-match-stats" => &["player_uid", "date", "competition_id"],
            "player-season-history" => &["player_uid", "club_uid", "season_year", "kind"],
            "player-season-stats" => &["player_uid", "club_uid", "kind"],
            "sponsorships" => &["club_uid", "kind_code", "start"],
            "transfer-windows" => &["start_month", "end_month", "start_day", "end_day"],
            "affiliates" | "competition-rules" => &[],
            _ => &[],
        }
    }

    /// The table's own DDL, with no secondary index: every reader filters on `save_id` first, and
    /// the primary key `(save_id, ordinal)` already serves that as a range scan. The indexes this
    /// used to declare cost 42.7 MB of a 496 MB catalog and ~1.2 s per import, and no query
    /// planned to them.
    fn schema(&self) -> String {
        let table = self.sql;
        let mut sql = format!(
            "CREATE TABLE IF NOT EXISTS {table} (
                 save_id INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
                 ordinal INTEGER NOT NULL,
                 payload BLOB NOT NULL,
                 payload_bytes INTEGER NOT NULL CHECK(payload_bytes > 0 AND payload_bytes <= {}),
                 row_hash INTEGER,",
            crate::MAX_ROW_BYTES,
        );
        for column in self.columns {
            write!(sql, "{} {},", column.name, column.sql_type).expect("writing to a String");
        }
        sql.push_str("PRIMARY KEY (save_id, ordinal)) STRICT, WITHOUT ROWID;");
        sql
    }

    /// How many columns the catalog projects from each row.
    pub fn width(&self) -> usize {
        self.columns.len()
    }

    /// Whether the table projects a column, which a row key has to be.
    ///
    /// Only the tests ask: a key that names a column the reader does not project would compare
    /// every row under the same `NULL`, which is exactly the silent wrong answer a test is for.
    #[cfg(test)]
    pub fn projects(&self, name: &str) -> bool {
        self.columns.iter().any(|column| column.name == name)
    }

    /// The insert that projects every column out of the row's JSON in SQLite: the fallback for
    /// tables whose reader does not project them yet.
    pub fn insert_sql(&self) -> String {
        self.insert_sql_with(|_, column| format!("json_extract(?6, '{}')", column.path))
    }

    /// The insert that binds every projected column as its own parameter, in schema order
    /// after the row's five positional ones: `save_id`, `ordinal`, `payload`, `payload_bytes`,
    /// `row_hash`.
    pub fn insert_columns_sql(&self) -> String {
        self.insert_sql_with(|index, _| format!("?{}", index + 6))
    }

    fn insert_sql_with(&self, value: impl Fn(usize, &Column) -> String) -> String {
        let mut sql = format!(
            "INSERT INTO {} (save_id, ordinal, payload, payload_bytes, row_hash",
            self.sql
        );
        for column in self.columns {
            write!(sql, ", {}", column.name).expect("writing to a String");
        }
        sql.push_str(") VALUES (?1, ?2, ?3, ?4, ?5");
        for (index, column) in self.columns.iter().enumerate() {
            write!(sql, ", {}", value(index, column)).expect("writing to a String");
        }
        sql.push(')');
        sql
    }
}

/// Fill `players.unique_id` for snapshots imported before the column existed.
///
/// The value is in the archived payload, and the per-table zstd dictionary plus the row's own
/// length make it readable without the source save. A row whose payload has no `unique_id`
/// stays NULL and simply draws no portrait; nothing is guessed.
fn backfill_player_unique_ids(transaction: &rusqlite::Transaction<'_>) -> Result<()> {
    let snapshots: Vec<i64> = {
        let mut statement = transaction.prepare(
            "SELECT DISTINCT save_id FROM players
             WHERE unique_id IS NULL AND payload_bytes > 0",
        )?;
        statement
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    for save_id in snapshots {
        let dictionary: Vec<u8> = match transaction.query_row(
            "SELECT dictionary FROM imported_tables WHERE save_id = ?1 AND name = 'players'",
            [save_id],
            |row| row.get(0),
        ) {
            Ok(dictionary) => dictionary,
            Err(_) => continue,
        };
        let mut decoder = zstd::bulk::Decompressor::with_dictionary(&dictionary)?;
        let rows: Vec<(i64, Vec<u8>, i64)> = {
            let mut statement = transaction.prepare(
                "SELECT ordinal, payload, payload_bytes FROM players
                 WHERE save_id = ?1 AND unique_id IS NULL",
            )?;
            statement
                .query_map([save_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        for (ordinal, payload, size) in rows {
            if !(1..=crate::MAX_ROW_BYTES as i64).contains(&size) {
                continue;
            }
            let Ok(json) = decoder.decompress(&payload, size as usize) else {
                continue;
            };
            let Ok(text) = std::str::from_utf8(&json) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
                continue;
            };
            let Some(unique_id) = value.get("unique_id").and_then(|value| value.as_i64()) else {
                continue;
            };
            transaction.execute(
                "UPDATE players SET unique_id = ?1 WHERE save_id = ?2 AND ordinal = ?3",
                rusqlite::params![unique_id, save_id, ordinal],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod width_tests {
    use super::TABLES;

    #[test]
    fn the_player_projection_matches_the_reader() {
        let players = TABLES.iter().find(|table| table.name == "players").unwrap();
        assert_eq!(
            players.width(),
            fm_core::players::PLAYER_COLUMNS,
            "the players schema and the reader's projected columns must move together"
        );
    }
}
