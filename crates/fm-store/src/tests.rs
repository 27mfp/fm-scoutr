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
