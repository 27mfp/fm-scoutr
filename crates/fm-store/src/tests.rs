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
    assert_eq!(schema::check(&catalog.connection).unwrap(), 5);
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
    let affiliates = [String::from(r#"{"group_index":0,"club_uids":[1],"club_names":["A"]}"#)];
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
    assert_eq!(schema::check(&catalog.connection).unwrap(), 5);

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
    let managed = [String::from(r#"{"club_uid":1487,"club_name":"SL Benfica"}"#)];
    insert_table(
        &transaction,
        schema::table("managed-clubs").unwrap(),
        save,
        &managed,
    )
    .unwrap();
    transaction.commit().unwrap();
    assert_eq!(catalog.table_rows(save, "job-vacancies", 0, 1).unwrap(), jobs);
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
    assert_eq!(schema::check(&catalog.connection).unwrap(), 5);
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
        (1487, "SL Benfica".to_string(), 1206, 1, "Positive".to_string(), "positive".to_string())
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
