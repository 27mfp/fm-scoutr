//! Table projections and indexes for the SQLite catalog.

use std::fmt::Write;

use rusqlite::{Connection, TransactionBehavior};

use crate::{Error, Result};

const APPLICATION_ID: i64 = 0x464D5343;
const VERSION: i64 = 5;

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
    indexed: bool,
}

const fn integer(name: &'static str, path: &'static str, indexed: bool) -> Column {
    Column {
        name,
        sql_type: "INTEGER",
        path,
        indexed,
    }
}

const fn text(name: &'static str, path: &'static str, indexed: bool) -> Column {
    Column {
        name,
        sql_type: "TEXT",
        path,
        indexed,
    }
}

pub(super) const TABLES: &[Table] = &[
    Table {
        name: "affiliates",
        sql: "affiliates",
        search: None,
        columns: &[integer("group_index", "$.group_index", true)],
    },
    Table {
        name: "clubs",
        sql: "clubs",
        search: Some(("uid", "name")),
        columns: &[
            integer("uid", "$.uid", true),
            text("name", "$.name", false),
            text("short_name", "$.short_name", false),
            integer("nation_id", "$.nation_id", true),
            integer("reputation", "$.reputation", false),
        ],
    },
    Table {
        name: "competition-rules",
        sql: "competition_rules",
        search: None,
        columns: &[integer("competition_id", "$.competition_id", true)],
    },
    Table {
        name: "competitions",
        sql: "competitions",
        search: None,
        columns: &[
            integer("id", "$.id", true),
            integer("database_id", "$.database_id", true),
            text("name", "$.name", false),
        ],
    },
    Table {
        name: "contracts",
        sql: "contracts",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid", true),
            integer("club_uid", "$.club_uid", true),
            integer("wage", "$.wage", false),
            text("end_date", "$.end", true),
        ],
    },
    Table {
        name: "facilities",
        sql: "facilities",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid", true),
            integer(
                "corporate_facilities_code",
                "$.corporate_facilities_code",
                false,
            ),
        ],
    },
    Table {
        name: "finances",
        sql: "finances",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid", true),
            text("month", "$.month", true),
            integer("balance", "$.balance", false),
            integer("net", "$.net", false),
        ],
    },
    Table {
        name: "fixtures",
        sql: "fixtures",
        search: None,
        columns: &[
            text("date", "$.date", true),
            integer("stage_id", "$.stage_id", true),
            integer("competition_id", "$.competition_id", true),
            integer("home_team_id", "$.home_team_id", true),
            integer("away_team_id", "$.away_team_id", true),
        ],
    },
    Table {
        name: "injuries",
        sql: "injuries",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid", true),
            integer("club_uid", "$.club_uid", true),
            integer("type_id", "$.type_id", false),
            text("date", "$.date", true),
            text("kind", "$.kind", false),
        ],
    },
    Table {
        name: "injury-types",
        sql: "injury_types",
        search: None,
        columns: &[integer("id", "$.id", true), text("name", "$.name", false)],
    },
    Table {
        name: "job-vacancies",
        sql: "job_vacancies",
        search: None,
        columns: &[
            integer("team_id", "$.team_id", true),
            integer("club_uid", "$.club_uid", true),
            text("advertised_date", "$.advertised_date", true),
            integer("competition_id", "$.competition_id", true),
        ],
    },
    Table {
        name: "league-tables",
        sql: "league_tables",
        search: None,
        columns: &[integer("competition_id", "$.competition_id", true)],
    },
    Table {
        name: "managed-clubs",
        sql: "managed_clubs",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid", true),
            text("club_name", "$.club_name", false),
            integer("manager_staff_uid", "$.manager_staff_uid", true),
        ],
    },
    Table {
        name: "mentoring",
        sql: "mentoring",
        search: None,
        columns: &[
            integer("team_id", "$.team_id", true),
            integer("club_uid", "$.club_uid", true),
            integer("group_number", "$.group_number", false),
        ],
    },
    Table {
        name: "nations",
        sql: "nations",
        search: None,
        columns: &[
            integer("nation_id", "$.nation_id", true),
            integer("database_id", "$.database_id", true),
        ],
    },
    Table {
        name: "officials",
        sql: "officials",
        search: None,
        columns: &[
            integer("referee_id", "$.referee_id", true),
            integer("person_uid", "$.person_uid", true),
            text("name", "$.name", false),
        ],
    },
    Table {
        name: "player-match-stats",
        sql: "player_match_stats",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid", true),
            text("date", "$.date", false),
            integer("competition_id", "$.competition_id", true),
        ],
    },
    Table {
        name: "player-season-history",
        sql: "player_season_history",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid", true),
            integer("club_uid", "$.club_uid", true),
            integer("season_year", "$.season_year", true),
            text("kind", "$.kind", false),
        ],
    },
    Table {
        name: "player-season-stats",
        sql: "player_season_stats",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid", true),
            integer("club_uid", "$.club_uid", true),
            text("kind", "$.kind", false),
            integer("minutes", "$.minutes", false),
        ],
    },
    Table {
        name: "players",
        sql: "players",
        search: Some(("uid", "name")),
        columns: &[
            integer("uid", "$.uid", true),
            text("name", "$.name", false),
            integer("club_uid", "$.club_uid", true),
            integer("nation_id", "$.nation_id", true),
            integer("age", "$.age", false),
            integer("current_ability", "$.ability.current", true),
            integer("potential_ability", "$.ability.potential", false),
            integer("transfer_value", "$.transfer_value", false),
        ],
    },
    Table {
        name: "selections",
        sql: "selections",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid", true),
            integer("team_id", "$.team_id", true),
            integer("player_uid", "$.player_uid", true),
            integer("substitute", "$.substitute", false),
            integer("slot", "$.slot", false),
        ],
    },
    Table {
        name: "set-pieces",
        sql: "set_pieces",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid", true),
            integer("team_id", "$.team_id", true),
            integer("slot", "$.slot", false),
            text("name", "$.name", false),
        ],
    },
    Table {
        name: "staff",
        sql: "staff",
        search: Some(("uid", "name")),
        columns: &[
            integer("uid", "$.uid", true),
            text("name", "$.name", false),
            integer("club_uid", "$.club_uid", true),
            text("job", "$.job", false),
            integer("age", "$.age", false),
            integer("current_ability", "$.ability.current", false),
            integer("potential_ability", "$.ability.potential", false),
        ],
    },
    Table {
        name: "staff-lists",
        sql: "staff_lists",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid", true),
            integer("list_index", "$.list_index", false),
        ],
    },
    Table {
        name: "stages",
        sql: "stages",
        search: None,
        columns: &[
            integer("id", "$.id", true),
            integer("competition_id", "$.competition_id", true),
            integer("previous_stage_id", "$.previous_stage_id", false),
        ],
    },
    Table {
        name: "sponsorships",
        sql: "sponsorships",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid", true),
            integer("kind_code", "$.kind_code", false),
            text("start", "$.start", true),
            text("end", "$.end", true),
            integer("total_value", "$.total_value", false),
        ],
    },
    Table {
        name: "squad-planner",
        sql: "squad_planner",
        search: None,
        columns: &[
            integer("season_offset", "$.season_offset", true),
            integer("slot", "$.slot", true),
        ],
    },
    Table {
        name: "stadiums",
        sql: "stadiums",
        search: Some(("uid", "name")),
        columns: &[
            integer("uid", "$.uid", true),
            text("name", "$.name", false),
            integer("owner_club_uid", "$.owner_club_uid", true),
        ],
    },
    Table {
        name: "suspensions",
        sql: "suspensions",
        search: None,
        columns: &[
            integer("player_uid", "$.player_uid", true),
            integer("competition_id", "$.competition_id", true),
            text("issued_date", "$.issued_date", false),
        ],
    },
    Table {
        name: "tactics",
        sql: "tactics",
        search: None,
        columns: &[
            integer("club_uid", "$.club_uid", true),
            text("club_name", "$.club_name", false),
            integer("team_id", "$.team_id", true),
            integer("tactic_index", "$.index", false),
            text("name", "$.name", false),
            text("mentality", "$.mentality", false),
        ],
    },
    Table {
        name: "training",
        sql: "training",
        search: None,
        columns: &[
            integer("team_id", "$.team_id", true),
            integer("club_uid", "$.club_uid", true),
            integer("team_slot", "$.team_slot", false),
        ],
    },
    Table {
        name: "transfer-windows",
        sql: "transfer_windows",
        search: None,
        columns: &[
            integer("start_day", "$.start_day", false),
            integer("start_month", "$.start_month", true),
            integer("end_day", "$.end_day", false),
            integer("end_month", "$.end_month", true),
        ],
    },
];

pub(super) fn table(name: &str) -> Result<&'static Table> {
    TABLES
        .iter()
        .find(|table| table.name == name)
        .ok_or_else(|| Error::UnknownTable(name.to_owned()))
}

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
        transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
        transaction.pragma_update(None, "user_version", VERSION)?;
    } else {
        // Every step only adds objects, so a catalog written by an older build keeps every
        // snapshot it committed and gains what the newer one reads.
        let version = check(&transaction)?;
        // A port adds a table without a version bump of its own: the declared schema is
        // applied idempotently, so a catalog written before that port existed gains the table
        // the next time it is opened for write. Without this an import into an older catalog
        // fails on the first table it has never seen.
        for table in TABLES {
            transaction.execute_batch(&table.schema())?;
        }
        // A column is added only where the table lacks it: a table this build created already
        // declares the ones the migrations would add, and SQLite refuses a second column of
        // the same name.
        //
        // `row_hash` is added the way a table is, without spending a catalog version: a
        // snapshot imported before it existed has the column empty, and `fm compare` reports
        // such a snapshot as not comparable rather than pretending its rows match.
        for table in TABLES {
            add_column(&transaction, table.sql, "row_hash", "INTEGER")?;
        }
        add_column(&transaction, "competitions", "name", "TEXT")?;
        // The columns the window's club and staff views read.
        add_column(&transaction, "clubs", "short_name", "TEXT")?;
        add_column(&transaction, "staff", "age", "INTEGER")?;
        add_column(&transaction, "staff", "current_ability", "INTEGER")?;
        add_column(&transaction, "staff", "potential_ability", "INTEGER")?;
        if version < VERSION {
            transaction.pragma_update(None, "user_version", VERSION)?;
        }
    }
    transaction.commit()?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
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
        transaction.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {sql_type};"))?;
    }
    Ok(())
}

pub(super) fn check(connection: &Connection) -> Result<i64> {
    if application_id(connection)? != APPLICATION_ID {
        return Err(Error::WrongCatalog(
            "the database is not an fm-scout catalog".into(),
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
        for column in self.columns.iter().filter(|column| column.indexed) {
            let name = column.name;
            write!(
                sql,
                "CREATE INDEX IF NOT EXISTS {table}_{name} ON {table}(save_id, {name});"
            )
            .expect("writing to a String");
        }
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
