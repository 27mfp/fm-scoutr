use super::*;
use crate::ingest::insert_table;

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
    connection
        .execute_batch("DROP TABLE competitions; DROP TABLE stages; PRAGMA user_version = 1;")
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
    assert_eq!(schema::check(&catalog.connection).unwrap(), 2);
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
        writer.write(batch).unwrap();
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
