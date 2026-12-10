use super::*;
use crate::ingest::insert_table;
use fm_core::{ColumnValue, RowBatch};

#[test]
fn the_catalog_exposes_every_native_table() {
    let table_names: Vec<_> = schema::TABLES.iter().map(|table| table.name).collect();
    assert_eq!(table_names, fm_core::tables::IMPLEMENTED);
}

#[test]
fn table_rows_and_search_rolled_back_together() {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    let mut catalog = Catalog { connection };
    let players = schema::table("players").unwrap();

    let transaction = catalog.connection.transaction().unwrap();
    let save = snapshot(&transaction);
    let rows = [String::from(
        r#"{"uid":153,"name":"José Sá","ability":{"current":150}}"#,
    )];
    insert_table(&transaction, players, save, &rows).unwrap();
    transaction.commit().unwrap();

    let transaction = catalog.connection.transaction().unwrap();
    let uncommitted = snapshot(&transaction);
    let staff = schema::table("staff").unwrap();
    let names = [String::from(r#"{"uid":191,"name":"João Silva"}"#)];
    insert_table(&transaction, staff, uncommitted, &names).unwrap();
    let invalid = [
        String::from(r#"{"uid":191,"name":"João Silva"}"#),
        String::from("invalid JSON"),
    ];
    assert!(insert_table(&transaction, players, uncommitted, &invalid).is_err());
    drop(transaction);

    assert_eq!(catalog.snapshots().unwrap().len(), 1);
    assert_eq!(catalog.table_counts(save).unwrap(), [("players".into(), 1)]);
    assert_eq!(catalog.table_rows(save, "players", 0, 1).unwrap(), rows);
    assert!(
        catalog
            .table_rows(save, "players", 1, 1)
            .unwrap()
            .is_empty()
    );
    let hits = catalog.search(save, "jose sa", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "José Sá");
    assert_eq!(hits[0].uid, 153);
    assert!(matches!(
        catalog.search(uncommitted, "joao", 10),
        Err(Error::MissingSnapshot(_))
    ));
    let orphaned: i64 = catalog
        .connection
        .query_row(
            "SELECT count(*) FROM search_names WHERE save_id = ?1",
            [uncommitted],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(orphaned, 0);
}

#[test]
fn initialization_rejects_an_unrelated_database() {
    let mut connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch("CREATE TABLE unrelated (value INT); INSERT INTO unrelated VALUES (7);")
        .unwrap();
    assert!(matches!(
        schema::initialize(&mut connection),
        Err(Error::WrongCatalog(_))
    ));
    let value: i64 = connection
        .query_row("SELECT value FROM unrelated", [], |row| row.get(0))
        .unwrap();
    assert_eq!(value, 7);
}

#[test]
fn version_one_snapshots_read_before_and_after_additive_migration() {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    // A catalog as the first schema version left it: only the tables it knew about.
    for name in ["competitions", "stages", "affiliates", "transfer-windows"] {
        let sql = schema::table(name).unwrap().sql;
        connection
            .execute_batch(&format!("DROP TABLE {sql};"))
            .unwrap();
    }
    connection
        .execute_batch("PRAGMA user_version = 1;")
        .unwrap();
    let mut catalog = Catalog { connection };
    let transaction = catalog.connection.transaction().unwrap();
    let save = snapshot(&transaction);
    let rows = [String::from(r#"{"uid":153,"name":"José Sá"}"#)];
    insert_table(&transaction, schema::table("players").unwrap(), save, &rows).unwrap();
    transaction.commit().unwrap();

    assert_eq!(schema::check(&catalog.connection).unwrap(), 1);
    assert_eq!(catalog.table_rows(save, "players", 0, 1).unwrap(), rows);
    schema::initialize(&mut catalog.connection).unwrap();
    assert_eq!(schema::check(&catalog.connection).unwrap(), 6);
    assert_eq!(catalog.table_counts(save).unwrap(), [("players".into(), 1)]);
    assert_eq!(catalog.table_rows(save, "players", 0, 1).unwrap(), rows);

    let transaction = catalog.connection.transaction().unwrap();
    let next = snapshot(&transaction);
    let stages = [String::from(r#"{"id":25,"competition_id":42}"#)];
    insert_table(
        &transaction,
        schema::table("stages").unwrap(),
        next,
        &stages,
    )
    .unwrap();
    transaction.commit().unwrap();
    assert_eq!(catalog.table_rows(next, "stages", 0, 1).unwrap(), stages);

    // The tables each migration added are writable in the migrated catalog, not just present.
    let transaction = catalog.connection.transaction().unwrap();
    let third = snapshot(&transaction);
    let affiliates = [String::from(
        r#"{"group_index":0,"club_uids":[1],"club_names":["A"]}"#,
    )];
    insert_table(
        &transaction,
        schema::table("affiliates").unwrap(),
        third,
        &affiliates,
    )
    .unwrap();
    let windows = [String::from(
        r#"{"start_day":26,"start_month":1,"start_season_year_offset":0,"end_day":26,"end_month":3,"end_season_year_offset":0,"unknown":{"close_time":2400,"window_type":1}}"#,
    )];
    insert_table(
        &transaction,
        schema::table("transfer-windows").unwrap(),
        third,
        &windows,
    )
    .unwrap();
    transaction.commit().unwrap();
    assert_eq!(
        catalog.table_rows(third, "affiliates", 0, 1).unwrap(),
        affiliates
    );
    assert_eq!(
        catalog.table_rows(third, "transfer-windows", 0, 1).unwrap(),
        windows
    );
}

#[test]
fn a_catalog_written_before_a_table_existed_gains_it_on_the_next_open() {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    // A catalog written before `job-vacancies` and `managed-clubs` were ported: the version is
    // the current one, because a port adds a table without a number of its own.
    connection
        .execute_batch("DROP TABLE job_vacancies; DROP TABLE managed_clubs;")
        .unwrap();
    let mut catalog = Catalog { connection };
    let transaction = catalog.connection.transaction().unwrap();
    let save = snapshot(&transaction);
    transaction.commit().unwrap();

    schema::initialize(&mut catalog.connection).unwrap();
    assert_eq!(schema::check(&catalog.connection).unwrap(), 6);

    // The tables an import would write now exist, and a row lands in each.
    let transaction = catalog.connection.transaction().unwrap();
    let jobs = [String::from(
        r#"{"team_id":40908,"club_uid":339,"advertised_date":"2026-07-06"}"#,
    )];
    insert_table(
        &transaction,
        schema::table("job-vacancies").unwrap(),
        save,
        &jobs,
    )
    .unwrap();
    let managed = [String::from(
        r#"{"club_uid":1487,"club_name":"SL Benfica"}"#,
    )];
    insert_table(
        &transaction,
        schema::table("managed-clubs").unwrap(),
        save,
        &managed,
    )
    .unwrap();
    transaction.commit().unwrap();
    assert_eq!(
        catalog.table_rows(save, "job-vacancies", 0, 1).unwrap(),
        jobs
    );
    assert_eq!(
        catalog.table_rows(save, "managed-clubs", 0, 1).unwrap(),
        managed
    );
}

#[test]
fn version_two_catalogs_gain_the_competition_name_column() {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    // A catalog written before competitions carried a name: the table is there, the column is
    // not, and the version is the one that created it.
    connection
        .execute_batch(
            "ALTER TABLE competitions DROP COLUMN name;
             DROP TABLE affiliates;
             DROP TABLE transfer_windows;
             PRAGMA user_version = 2;",
        )
        .unwrap();
    let mut catalog = Catalog { connection };
    let transaction = catalog.connection.transaction().unwrap();
    let save = snapshot(&transaction);
    let rows = [String::from(r#"{"uid":153,"name":"José Sá"}"#)];
    insert_table(&transaction, schema::table("players").unwrap(), save, &rows).unwrap();
    transaction.commit().unwrap();

    assert_eq!(schema::check(&catalog.connection).unwrap(), 2);
    schema::initialize(&mut catalog.connection).unwrap();
    assert_eq!(schema::check(&catalog.connection).unwrap(), 6);
    assert_eq!(catalog.table_rows(save, "players", 0, 1).unwrap(), rows);

    let transaction = catalog.connection.transaction().unwrap();
    let next = snapshot(&transaction);
    let competitions = [String::from(
        r#"{"id":0,"database_id":57,"name":"Premier League","stage_ids":[196]}"#,
    )];
    insert_table(
        &transaction,
        schema::table("competitions").unwrap(),
        next,
        &competitions,
    )
    .unwrap();
    transaction.commit().unwrap();
    let name: String = catalog
        .connection
        .query_row(
            "SELECT name FROM competitions WHERE save_id = ?1",
            [next],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(name, "Premier League");
}

#[test]
fn older_catalogs_gain_every_declared_projected_column() {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    connection
        .execute_batch("ALTER TABLE staff DROP COLUMN unique_id;")
        .unwrap();

    schema::initialize(&mut connection).unwrap();

    let mut catalog = Catalog { connection };
    let transaction = catalog.connection.transaction().unwrap();
    let save = snapshot(&transaction);
    let staff = [String::from(
        r#"{"uid":10,"unique_id":200,"name":"Rui Costa","club_uid":1}"#,
    )];
    insert_table(&transaction, schema::table("staff").unwrap(), save, &staff).unwrap();
    transaction.commit().unwrap();

    let unique_id: Option<i64> = catalog
        .connection
        .query_row(
            "SELECT unique_id FROM staff WHERE save_id = ?1 AND uid = 10",
            [save],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(unique_id, Some(200));
}

#[test]
fn a_table_declares_no_index_beyond_its_primary_key() {
    let catalog = catalog();
    for table in schema::TABLES {
        let indexes: i64 = catalog
            .connection
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE type = 'index' AND tbl_name = ?1
                 AND name NOT LIKE 'sqlite_%'",
                [table.sql],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(indexes, 0, "{} declares an index", table.sql);
    }
}

#[test]
fn batches_keep_the_original_row_order_and_dictionary() {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    let mut catalog = Catalog { connection };
    let transaction = catalog.connection.transaction().unwrap();
    let save = snapshot(&transaction);
    let table = schema::table("player-season-stats").unwrap();
    let rows: Vec<_> = (0..80)
        .map(|id| {
            format!(
                r#"{{"player_uid":{id},"player_name":"{}"}}"#,
                "a".repeat(960)
            )
        })
        .collect();

    let mut writer = crate::table_writer::TableWriter::new(&transaction, table, save).unwrap();
    for batch in rows.chunks(11) {
        writer
            .write(fm_core::RowBatch {
                json: batch,
                width: 0,
                columns: &[],
            })
            .unwrap();
    }
    assert_eq!(writer.finish(&transaction, table).unwrap(), rows.len());
    transaction.commit().unwrap();

    let dictionary: Vec<u8> = catalog
        .connection
        .query_row(
            "SELECT dictionary FROM imported_tables WHERE save_id = ?1 AND name = ?2",
            params![save, table.name],
            |row| row.get(0),
        )
        .unwrap();
    let joined = rows.concat();
    assert_eq!(dictionary, &joined.as_bytes()[..DICTIONARY_BYTES]);
    assert_eq!(catalog.table_rows(save, table.name, 0, 100).unwrap(), rows);
}

#[test]
fn bound_columns_write_what_json_projection_writes() {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    let mut catalog = Catalog { connection };
    let transaction = catalog.connection.transaction().unwrap();
    let table = schema::table("player-season-history").unwrap();
    let rows = [
        String::from(r#"{"player_uid":7,"club_uid":null,"season_year":2024,"kind":"league"}"#),
        String::from(r#"{"player_uid":8,"club_uid":153,"season_year":2025,"kind":"cup"}"#),
    ];
    let columns = [
        ColumnValue::Integer(7),
        ColumnValue::Null,
        ColumnValue::Integer(2024),
        ColumnValue::Text("league"),
        ColumnValue::Integer(8),
        ColumnValue::Integer(153),
        ColumnValue::Integer(2025),
        ColumnValue::Text("cup"),
    ];

    let projected_in_sql = snapshot(&transaction);
    insert_table(&transaction, table, projected_in_sql, &rows).unwrap();
    let bound = snapshot(&transaction);
    let mut writer = crate::table_writer::TableWriter::new(&transaction, table, bound).unwrap();
    writer
        .write(RowBatch {
            json: &rows,
            width: 4,
            columns: &columns,
        })
        .unwrap();
    writer.finish(&transaction, table).unwrap();
    transaction.commit().unwrap();

    let differing: i64 = catalog
        .connection
        .query_row(
            "SELECT count(*) FROM player_season_history projected
             JOIN player_season_history bound USING(ordinal)
             WHERE projected.save_id = ?1 AND bound.save_id = ?2
               AND (projected.player_uid IS NOT bound.player_uid
                 OR projected.club_uid IS NOT bound.club_uid
                 OR projected.season_year IS NOT bound.season_year
                 OR projected.kind IS NOT bound.kind)",
            params![projected_in_sql, bound],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(differing, 0);

    let written: Vec<(i64, Option<i64>, i64, String)> = catalog
        .connection
        .prepare(
            "SELECT player_uid, club_uid, season_year, kind FROM player_season_history
             WHERE save_id = ?1 ORDER BY ordinal",
        )
        .unwrap()
        .query_map([bound], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        written,
        [
            (7, None, 2024, "league".to_string()),
            (8, Some(153), 2025, "cup".to_string()),
        ]
    );
}

#[test]
fn the_tactics_tables_project_the_json_they_archive() {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    let mut catalog = Catalog { connection };
    let transaction = catalog.connection.transaction().unwrap();
    let save = snapshot(&transaction);
    let rows = [
        (
            "tactics",
            r#"{"club_uid":1487,"club_name":"SL Benfica","team_id":1206,"team_slot":0,"index":1,"name":"Positive","style_name":"","mentality":"positive","mentality_code":5,"slots":[],"unknown":{}}"#,
        ),
        (
            "set-pieces",
            r#"{"club_uid":1487,"club_name":"SL Benfica","team_id":1206,"team_slot":0,"slot":2,"name":null}"#,
        ),
        (
            "selections",
            r#"{"club_uid":1487,"club_name":"SL Benfica","team_id":1206,"team_slot":0,"substitute":true,"slot":0,"player_uid":71101331,"player_name":"Anatolii Trubin"}"#,
        ),
    ];
    for (name, row) in rows {
        let table = schema::table(name).unwrap();
        insert_table(&transaction, table, save, &[row.to_string()]).unwrap();
    }
    transaction.commit().unwrap();

    let tactic: (i64, String, i64, i64, String, String) = catalog
        .connection
        .query_row(
            "SELECT club_uid, club_name, team_id, tactic_index, name, mentality FROM tactics \
             WHERE save_id = ?1",
            [save],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        tactic,
        (
            1487,
            "SL Benfica".to_string(),
            1206,
            1,
            "Positive".to_string(),
            "positive".to_string()
        )
    );
    let routine: (i64, i64, Option<String>) = catalog
        .connection
        .query_row(
            "SELECT team_id, slot, name FROM set_pieces WHERE save_id = ?1",
            [save],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(routine, (1206, 2, None));
    let selection: (i64, i64, i64, Option<i64>) = catalog
        .connection
        .query_row(
            "SELECT team_id, substitute, slot, player_uid FROM selections WHERE save_id = ?1",
            [save],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    // A JSON boolean projects as the integer 1 the column declares.
    assert_eq!(selection, (1206, 1, 0, Some(71101331)));
}

fn snapshot(transaction: &rusqlite::Transaction<'_>) -> i64 {
    transaction
        .execute(
            "INSERT INTO snapshots(source, save_name, game, build, size_bytes)
         VALUES ('synthetic.fm', 'Sample', 'FM27', 'test', 1)",
            [],
        )
        .unwrap();
    transaction.last_insert_rowid()
}

/// A catalog in memory, ready to take snapshots.
fn catalog() -> Catalog {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    Catalog { connection }
}

/// One committed snapshot holding one table's rows.
fn imported(catalog: &mut Catalog, table: &'static str, rows: &[String]) -> i64 {
    let transaction = catalog.connection.transaction().unwrap();
    let save = snapshot(&transaction);
    insert_table(&transaction, schema::table(table).unwrap(), save, rows).unwrap();
    transaction.commit().unwrap();
    save
}

fn player(uid: u64, name: &str, ability: u64) -> String {
    format!(r#"{{"uid":{uid},"name":"{name}","ability":{{"current":{ability}}}}}"#)
}

fn table_diff<'a>(diff: &'a SnapshotDiff, name: &str) -> &'a TableDiff {
    diff.tables
        .iter()
        .find(|table| table.table == name)
        .unwrap_or_else(|| panic!("{name} is not in the diff"))
}

#[test]
fn every_row_key_is_a_projected_column() {
    for table in schema::TABLES {
        for key in table.key() {
            assert!(
                table.projects(key),
                "{} declares the row key column {key}, which it does not project",
                table.name
            );
        }
    }
}

#[test]
fn comparing_a_snapshot_with_itself_finds_no_change() {
    let mut catalog = catalog();
    let rows = [player(1, "A", 100), player(2, "B", 120)];
    let first = imported(&mut catalog, "players", &rows);
    let second = imported(&mut catalog, "players", &rows);

    let diff = catalog.compare(first, second).unwrap();
    let players = table_diff(&diff, "players");
    assert_eq!(players.key, ["uid"]);
    assert!(players.comparable && players.old_imported && players.new_imported);
    assert_eq!((players.old_rows, players.new_rows), (2, 2));
    assert_eq!(players.unchanged, 2);
    assert_eq!((players.added, players.removed), (0, 0));
    assert_eq!(
        (
            players.keys_added,
            players.keys_removed,
            players.keys_changed
        ),
        (0, 0, 0)
    );
    // A table neither snapshot imported is not the same as one imported and empty.
    let clubs = table_diff(&diff, "clubs");
    assert!(!clubs.old_imported && !clubs.new_imported);
    assert!(clubs.comparable);
    assert!(
        catalog
            .compare_rows(first, second, "players", 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_changed_row_is_one_changed_key() {
    let mut catalog = catalog();
    let first = imported(
        &mut catalog,
        "players",
        &[player(1, "A", 100), player(2, "B", 120)],
    );
    let second = imported(
        &mut catalog,
        "players",
        &[player(1, "A", 130), player(2, "B", 120)],
    );

    let diff = catalog.compare(first, second).unwrap();
    let players = table_diff(&diff, "players");
    assert_eq!(players.unchanged, 1);
    assert_eq!((players.added, players.removed), (1, 1));
    assert_eq!(
        (
            players.keys_added,
            players.keys_removed,
            players.keys_changed
        ),
        (0, 0, 1)
    );

    // The row is named from the newer snapshot, which is the one a reader looks at, and the
    // field that moved is named with both values rather than only the row.
    assert_eq!(
        catalog.compare_rows(first, second, "players", 10).unwrap(),
        [RowDiff {
            key: vec!["1".into()],
            name: Some("A".into()),
            change: Change::Changed,
            fields: vec![FieldChange {
                path: "ability.current".into(),
                old: "100".into(),
                new: "130".into(),
            }],
        }]
    );
}

#[test]
fn a_changed_row_whose_key_is_null_still_names_its_fields() {
    let mut catalog = catalog();
    // A contract whose club is not set: the player is between clubs, so club_uid is NULL. A key
    // column that holds NULL is still a key.
    let first = imported(
        &mut catalog,
        "contracts",
        &[String::from(
            r#"{"player_uid":7,"club_uid":null,"wage":1000,"end":"2029-06-30"}"#,
        )],
    );
    let second = imported(
        &mut catalog,
        "contracts",
        &[String::from(
            r#"{"player_uid":7,"club_uid":null,"wage":2000,"end":"2029-06-30"}"#,
        )],
    );

    let rows = catalog
        .compare_rows(first, second, "contracts", 10)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].change, Change::Changed);
    // The row is listed either way; the field that moved is what the command exists to show.
    assert_eq!(
        rows[0].fields,
        [FieldChange {
            path: "wage".into(),
            old: "1000".into(),
            new: "2000".into(),
        }]
    );
}

#[test]
fn a_key_that_came_or_went_is_named_with_its_row() {
    let mut catalog = catalog();
    let first = imported(
        &mut catalog,
        "players",
        &[player(1, "Old", 100), player(2, "Kept", 100)],
    );
    let second = imported(
        &mut catalog,
        "players",
        &[player(2, "Kept", 100), player(3, "New", 100)],
    );

    let diff = catalog.compare(first, second).unwrap();
    let players = table_diff(&diff, "players");
    assert_eq!(players.unchanged, 1);
    assert_eq!((players.added, players.removed), (1, 1));
    assert_eq!(
        (
            players.keys_added,
            players.keys_removed,
            players.keys_changed
        ),
        (1, 1, 0)
    );

    let rows = catalog.compare_rows(first, second, "players", 10).unwrap();
    assert_eq!(
        rows,
        [
            RowDiff {
                key: vec!["3".into()],
                name: Some("New".into()),
                change: Change::Added,
                fields: Vec::new(),
            },
            RowDiff {
                key: vec!["1".into()],
                name: Some("Old".into()),
                change: Change::Removed,
                fields: Vec::new(),
            },
        ]
    );
    // A limit is spent on changed keys first, then added, then removed.
    let limited = catalog.compare_rows(first, second, "players", 1).unwrap();
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].change, Change::Added);
}

#[test]
fn identical_rows_are_counted_rather_than_collapsed() {
    let mut catalog = catalog();
    let contract = String::from(r#"{"player_uid":7,"club_uid":9,"end_date":"2029-06-30"}"#);
    let first = imported(
        &mut catalog,
        "contracts",
        &[contract.clone(), contract.clone()],
    );
    let second = imported(
        &mut catalog,
        "contracts",
        &[contract.clone(), contract.clone()],
    );
    let diff = catalog.compare(first, second).unwrap();
    let contracts = table_diff(&diff, "contracts");
    assert_eq!(contracts.unchanged, 2);
    assert_eq!((contracts.added, contracts.removed), (0, 0));

    // One more copy of the same row is a change to its group, not an untouched row.
    let third = imported(
        &mut catalog,
        "contracts",
        &[contract.clone(), contract.clone(), contract],
    );
    let diff = catalog.compare(second, third).unwrap();
    let contracts = table_diff(&diff, "contracts");
    assert_eq!(contracts.unchanged, 0);
    assert_eq!((contracts.added, contracts.removed), (3, 2));
    assert_eq!(contracts.keys_changed, 1);
}

#[test]
fn a_table_without_a_key_is_compared_by_content() {
    let mut catalog = catalog();
    let group = String::from(r#"{"group_index":0,"club_uids":[1]}"#);
    let other = String::from(r#"{"group_index":1,"club_uids":[2]}"#);
    let first = imported(&mut catalog, "affiliates", std::slice::from_ref(&group));
    let second = imported(&mut catalog, "affiliates", &[group, other]);

    let diff = catalog.compare(first, second).unwrap();
    let affiliates = table_diff(&diff, "affiliates");
    assert!(affiliates.key.is_empty());
    assert_eq!(affiliates.unchanged, 1);
    assert_eq!(affiliates.added, 1);
    assert_eq!(
        (
            affiliates.keys_added,
            affiliates.keys_removed,
            affiliates.keys_changed
        ),
        (0, 0, 0)
    );
    assert!(matches!(
        catalog.compare_rows(first, second, "affiliates", 10),
        Err(Error::NoRowKey(name)) if name == "affiliates"
    ));
}

#[test]
fn rows_imported_before_hashing_are_not_comparable() {
    let mut catalog = catalog();
    let rows = [player(1, "A", 100)];
    let first = imported(&mut catalog, "players", &rows);
    let second = imported(&mut catalog, "players", &rows);
    catalog
        .connection
        .execute(
            "UPDATE players SET row_hash = NULL WHERE save_id = ?1",
            [first],
        )
        .unwrap();

    let diff = catalog.compare(first, second).unwrap();
    let players = table_diff(&diff, "players");
    assert!(!players.comparable);
    // The counts are still what the snapshot says it imported.
    assert_eq!(players.old_rows, 1);
    assert_eq!(
        (players.unchanged, players.added, players.removed),
        (0, 0, 0)
    );
    assert!(matches!(
        catalog.compare_rows(first, second, "players", 10),
        Err(Error::NotComparable(name)) if name == "players"
    ));
}

#[test]
fn a_catalog_written_before_row_hashes_gains_the_column() {
    let mut connection = Connection::open_in_memory().unwrap();
    schema::initialize(&mut connection).unwrap();
    connection
        .execute_batch("ALTER TABLE players DROP COLUMN row_hash;")
        .unwrap();
    let mut catalog = Catalog { connection };

    schema::initialize(&mut catalog.connection).unwrap();
    let save = imported(&mut catalog, "players", &[player(1, "A", 100)]);
    let hash: Option<i64> = catalog
        .connection
        .query_row(
            "SELECT row_hash FROM players WHERE save_id = ?1",
            [save],
            |row| row.get(0),
        )
        .unwrap();
    assert!(hash.is_some());
}

#[test]
fn comparing_a_snapshot_that_is_not_there_is_an_error() {
    let mut catalog = catalog();
    let first = imported(&mut catalog, "players", &[player(1, "A", 100)]);
    assert!(matches!(
        catalog.compare(first, 99),
        Err(Error::MissingSnapshot(99))
    ));
}

#[test]
fn a_key_that_only_gained_a_row_is_changed_rather_than_untouched() {
    let mut catalog = catalog();
    let first = imported(
        &mut catalog,
        "facilities",
        &[String::from(
            r#"{"club_uid":7,"corporate_facilities_code":1}"#,
        )],
    );
    let second = imported(
        &mut catalog,
        "facilities",
        &[
            String::from(r#"{"club_uid":7,"corporate_facilities_code":1}"#),
            String::from(r#"{"club_uid":7,"corporate_facilities_code":2}"#),
        ],
    );

    let diff = catalog.compare(first, second).unwrap();
    let facilities = table_diff(&diff, "facilities");
    assert_eq!((facilities.added, facilities.removed), (1, 0));
    // The key was in both snapshots, so it is neither added nor removed: it changed.
    assert_eq!(
        (
            facilities.keys_added,
            facilities.keys_removed,
            facilities.keys_changed
        ),
        (0, 0, 1)
    );
    assert_eq!(
        catalog
            .compare_rows(first, second, "facilities", 10)
            .unwrap(),
        [RowDiff {
            key: vec!["7".into()],
            name: None,
            change: Change::Changed,
            // The row that pairs up is untouched; the extra one is in the table's counts.
            fields: Vec::new(),
        }]
    );
}

#[test]
fn a_field_that_only_one_side_holds_is_named_against_an_absent_value() {
    let mut catalog = catalog();
    let first = imported(
        &mut catalog,
        "players",
        &[String::from(
            r#"{"uid":1,"name":"A","ability":{"current":100}}"#,
        )],
    );
    let second = imported(
        &mut catalog,
        "players",
        &[String::from(
            r#"{"uid":1,"name":"A","common_name":"A.","ability":{"current":100,"potential":150}}"#,
        )],
    );

    let rows = catalog.compare_rows(first, second, "players", 10).unwrap();
    assert_eq!(
        rows[0].fields,
        [
            FieldChange {
                path: "ability.potential".into(),
                old: ABSENT.into(),
                new: "150".into(),
            },
            FieldChange {
                path: "common_name".into(),
                old: ABSENT.into(),
                new: "A.".into(),
            },
        ]
    );
}

#[test]
fn a_nested_value_that_moved_whole_is_one_field() {
    let mut catalog = catalog();
    let first = imported(
        &mut catalog,
        "players",
        &[String::from(
            r#"{"uid":1,"name":"A","positions":["dc","dm"]}"#,
        )],
    );
    let second = imported(
        &mut catalog,
        "players",
        &[String::from(
            r#"{"uid":1,"name":"A","positions":["dc","dm","mc"]}"#,
        )],
    );

    let rows = catalog.compare_rows(first, second, "players", 10).unwrap();
    // An array is compared as one value: a field list is not a tree, and no path descends into
    // one.
    assert_eq!(
        rows[0].fields,
        [FieldChange {
            path: "positions".into(),
            old: r#"["dc","dm"]"#.into(),
            new: r#"["dc","dm","mc"]"#.into(),
        }]
    );
}

#[test]
fn an_unchanged_row_asks_for_no_payload() {
    let mut catalog = catalog();
    let rows = [player(1, "A", 100), player(2, "B", 120)];
    let first = imported(&mut catalog, "players", &rows);
    let second = imported(&mut catalog, "players", &rows);

    // Nothing changed, so nothing is decompressed and no key is listed.
    assert!(
        catalog
            .compare_rows(first, second, "players", 10)
            .unwrap()
            .is_empty()
    );
}

/// A snapshot of a named source, so retention has sources to group by.
fn source_snapshot(transaction: &rusqlite::Transaction<'_>, source: &str) -> i64 {
    transaction
        .execute(
            "INSERT INTO snapshots(source, save_name, game, build, size_bytes)
             VALUES (?1, 'Sample', 'FM27', 'test', 1)",
            [source],
        )
        .unwrap();
    transaction.last_insert_rowid()
}

#[test]
fn pruning_keeps_the_newest_snapshots_of_each_save() {
    let mut catalog = catalog();
    let mut ids = Vec::new();
    for at in 0..3 {
        let transaction = catalog.connection.transaction().unwrap();
        let save = source_snapshot(&transaction, "/saves/one.fm");
        let rows = [player(at, "A", 100)];
        insert_table(&transaction, schema::table("players").unwrap(), save, &rows).unwrap();
        transaction.commit().unwrap();
        ids.push(save);
    }
    let other = {
        let transaction = catalog.connection.transaction().unwrap();
        let save = source_snapshot(&transaction, "/saves/two.fm");
        insert_table(
            &transaction,
            schema::table("players").unwrap(),
            save,
            &[player(9, "B", 100)],
        )
        .unwrap();
        transaction.commit().unwrap();
        save
    };

    let pruned = catalog.prune(2).unwrap();
    assert_eq!(
        pruned
            .iter()
            .map(|snapshot| snapshot.id)
            .collect::<Vec<_>>(),
        [ids[0]]
    );
    // The newest two of the first save and the only one of the second survive.
    let survivors: Vec<i64> = catalog
        .snapshots()
        .unwrap()
        .iter()
        .map(|snapshot| snapshot.id)
        .collect();
    assert_eq!(survivors, [other, ids[2], ids[1]]);
}

#[test]
fn a_pruned_snapshot_takes_its_rows_and_its_names_with_it() {
    let mut catalog = catalog();
    let transaction = catalog.connection.transaction().unwrap();
    let old = source_snapshot(&transaction, "/saves/one.fm");
    insert_table(
        &transaction,
        schema::table("players").unwrap(),
        old,
        &[player(1, "José Sá", 150)],
    )
    .unwrap();
    let new = source_snapshot(&transaction, "/saves/one.fm");
    insert_table(
        &transaction,
        schema::table("players").unwrap(),
        new,
        &[player(1, "José Sá", 151)],
    )
    .unwrap();
    transaction.commit().unwrap();
    assert_eq!(catalog.search(old, "jose", 10).unwrap().len(), 1);

    assert_eq!(catalog.prune(1).unwrap().len(), 1);
    // The snapshot is gone, so reading it is an error rather than an empty table.
    assert!(matches!(
        catalog.table_counts(old),
        Err(Error::MissingSnapshot(id)) if id == old
    ));
    // Its rows, its imported-table ledger and its name-search entries went with it.
    for table in ["players", "imported_tables", "search_names"] {
        let left: i64 = catalog
            .connection
            .query_row(
                &format!("SELECT count(*) FROM {table} WHERE save_id = ?1"),
                [old],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "{table} kept rows for a snapshot that was pruned");
    }
    assert!(matches!(
        catalog.search(old, "jose", 10),
        Err(Error::MissingSnapshot(id)) if id == old
    ));
    assert_eq!(catalog.table_counts(new).unwrap(), [("players".into(), 1)]);
    assert_eq!(catalog.search(new, "jose", 10).unwrap().len(), 1);
}

#[test]
fn pruning_one_save_leaves_the_others_alone() {
    let mut catalog = catalog();
    for source in ["/saves/one.fm", "/saves/two.fm"] {
        for _ in 0..2 {
            let transaction = catalog.connection.transaction().unwrap();
            let save = source_snapshot(&transaction, source);
            insert_table(
                &transaction,
                schema::table("players").unwrap(),
                save,
                &[player(1, "A", 100)],
            )
            .unwrap();
            transaction.commit().unwrap();
        }
    }

    let pruned = catalog.prune_source("/saves/two.fm", 1).unwrap();
    assert_eq!(pruned.len(), 1);
    assert_eq!(pruned[0].source, "/saves/two.fm");
    // Three of the four remain: the first save kept both, the second kept its newest.
    assert_eq!(catalog.snapshots().unwrap().len(), 3);
}

#[test]
fn pruning_to_nothing_is_refused() {
    let mut catalog = catalog();
    let transaction = catalog.connection.transaction().unwrap();
    let save = source_snapshot(&transaction, "/saves/one.fm");
    transaction.commit().unwrap();

    assert!(matches!(catalog.prune(0), Err(Error::PruneEverything)));
    assert_eq!(catalog.snapshots().unwrap().len(), 1);
    assert_eq!(catalog.snapshots().unwrap()[0].id, save);
}

#[test]
fn what_pruning_would_delete_is_answerable_without_deleting_it() {
    let mut catalog = catalog();
    let mut ids = Vec::new();
    for at in 0..3 {
        let transaction = catalog.connection.transaction().unwrap();
        let save = source_snapshot(&transaction, "/saves/one.fm");
        insert_table(
            &transaction,
            schema::table("players").unwrap(),
            save,
            &[player(at, "A", 100)],
        )
        .unwrap();
        transaction.commit().unwrap();
        ids.push(save);
    }

    let doomed = catalog.prunable(1, None).unwrap();
    assert_eq!(
        doomed
            .iter()
            .map(|snapshot| snapshot.id)
            .collect::<Vec<_>>(),
        [ids[1], ids[0]]
    );
    // Nothing went: the preview is a read.
    assert_eq!(catalog.snapshots().unwrap().len(), 3);
    assert!(matches!(
        catalog.prunable(0, None),
        Err(Error::PruneEverything)
    ));
}

#[test]
fn pruning_a_source_the_catalog_does_not_hold_is_an_error() {
    let mut catalog = catalog();
    let transaction = catalog.connection.transaction().unwrap();
    source_snapshot(&transaction, "/saves/one.fm");
    transaction.commit().unwrap();

    assert!(matches!(
        catalog.prune_source("/saves/typo.fm", 2),
        Err(Error::UnknownSource(source)) if source == "/saves/typo.fm"
    ));
    // A prune that recognised nothing deleted nothing.
    assert_eq!(catalog.snapshots().unwrap().len(), 1);
}

#[test]
fn a_source_is_matched_by_its_path_rather_than_its_spelling() {
    let folder = std::env::temp_dir().join(format!("fm-scoutr-prune-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let save = folder.join("one.fm");
    std::fs::write(&save, b"").unwrap();
    let canonical = save.canonicalize().unwrap().to_string_lossy().into_owned();

    let mut catalog = catalog();
    for _ in 0..2 {
        let transaction = catalog.connection.transaction().unwrap();
        source_snapshot(&transaction, &canonical);
        transaction.commit().unwrap();
    }

    // The same file spelled through `.`, which is how a shell passes `./one.fm`.
    let spelled = folder.join(".").join("one.fm");
    let doomed = catalog
        .prune_source(&spelled.to_string_lossy(), 1)
        .expect("the file is the one the snapshots record");
    assert_eq!(doomed.len(), 1);
    assert_eq!(doomed[0].source, canonical);

    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_player_profile_is_found_by_uid_alone() {
    let mut catalog = catalog();
    let save = imported(
        &mut catalog,
        "players",
        &[player(11, "First", 100), player(22, "Second", 120)],
    );
    let profile = catalog
        .player_profile_by_uid(save, 22)
        .unwrap()
        .expect("uid 22 is the second row");
    assert!(profile.contains("\"name\":\"Second\""));
    assert_eq!(catalog.player_profile_by_uid(save, 33).unwrap(), None);
    assert!(matches!(
        catalog.player_profile_by_uid(save + 1, 22),
        Err(Error::MissingSnapshot(_))
    ));
}

#[test]
fn the_managed_club_is_the_first_one_recorded() {
    let mut catalog = catalog();
    let save = imported(
        &mut catalog,
        "managed-clubs",
        &[
            r#"{"club_uid":1487,"club_name":"SL Benfica","manager_staff_uid":9}"#.to_owned(),
            r#"{"club_uid":7,"club_name":"Other","manager_staff_uid":10}"#.to_owned(),
        ],
    );
    assert_eq!(
        catalog.managed_club(save).unwrap(),
        Some((1487, "SL Benfica".to_owned()))
    );
    let empty = imported(&mut catalog, "players", &[player(1, "A", 50)]);
    assert_eq!(catalog.managed_club(empty).unwrap(), None);
}

#[test]
fn chunked_player_import_has_identical_archive_and_name_index() {
    use ColumnValue::{Integer, Null, Text};
    let mut catalog = catalog();
    let tx = catalog.connection.transaction().unwrap();
    let table = schema::table("players").unwrap();
    let rows: Vec<_> = (0..513)
        .map(|id| format!(r#"{{"uid":{id},"name":"Rui","note":"{}"}}"#, "x".repeat(90)))
        .collect();
    let columns: Vec<_> = (0..513)
        .flat_map(|id| {
            [
                Integer(id),
                Null,
                Text("Rui"),
                Null,
                Null,
                Null,
                Null,
                Null,
                Null,
            ]
        })
        .collect();
    let mut save_ids = Vec::new();
    for size in [rows.len(), 256] {
        let save = snapshot(&tx);
        let mut writer = crate::table_writer::TableWriter::new(&tx, table, save).unwrap();
        for (json, cols) in rows.chunks(size).zip(columns.chunks(size * table.width())) {
            writer
                .write(RowBatch {
                    json,
                    width: table.width(),
                    columns: cols,
                })
                .unwrap();
        }
        assert_eq!(writer.finish(&tx, table).unwrap(), rows.len());
        save_ids.push(save);
    }
    for (source, fields) in [
        (
            "players",
            "ordinal, uid, unique_id, name, club_uid, nation_id, age, current_ability, potential_ability, transfer_value, payload, payload_bytes, row_hash",
        ),
        ("imported_tables", "name, row_count, dictionary"),
        ("search_names", "name, kind, uid"),
    ] {
        let query = format!(
            "SELECT count(*) FROM (SELECT {fields} FROM {source} WHERE save_id=?1 EXCEPT SELECT {fields} FROM {source} WHERE save_id=?2)"
        );
        for ids in [[save_ids[0], save_ids[1]], [save_ids[1], save_ids[0]]] {
            assert_eq!(
                tx.query_row::<i64, _, _>(&query, ids, |r| r.get(0))
                    .unwrap(),
                0,
                "{source}"
            );
        }
    }
}
