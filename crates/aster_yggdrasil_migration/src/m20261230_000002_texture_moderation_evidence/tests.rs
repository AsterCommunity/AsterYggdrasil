//! SQLite sequence preservation across the moderation evidence rebuild.

use aster_forge_test::database::TestDatabase;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, Statement};

use super::{restore_sqlite_sequence, sqlite_sequence_value};

#[tokio::test]
async fn rebuilding_sqlite_tables_preserves_the_auto_increment_high_water_mark() {
    let database = TestDatabase::sqlite("ygg_moderation_sequence");
    let db = database.connect().await;
    let backend = db.get_database_backend();
    for sql in [
        "CREATE TABLE seq_probe (id INTEGER PRIMARY KEY AUTOINCREMENT, v TEXT)",
        "INSERT INTO seq_probe (id, v) VALUES (1, 'a')",
        "INSERT INTO seq_probe (id, v) VALUES (2, 'b')",
        "DELETE FROM seq_probe WHERE id = 2",
    ] {
        db.execute_raw(Statement::from_string(backend, sql.to_owned()))
            .await
            .unwrap();
    }
    let manager = SchemaManager::new(&db);
    let previous = sqlite_sequence_value(&manager, "seq_probe").await.unwrap();
    assert_eq!(previous, Some(2));

    for sql in [
        "CREATE TABLE seq_probe_new (id INTEGER PRIMARY KEY AUTOINCREMENT, v TEXT)",
        "INSERT INTO seq_probe_new (id, v) SELECT id, v FROM seq_probe",
        "DROP TABLE seq_probe",
        "ALTER TABLE seq_probe_new RENAME TO seq_probe",
    ] {
        db.execute_raw(Statement::from_string(backend, sql.to_owned()))
            .await
            .unwrap();
    }
    restore_sqlite_sequence(&manager, "seq_probe", previous)
        .await
        .unwrap();
    db.execute_raw(Statement::from_string(
        backend,
        "INSERT INTO seq_probe (v) VALUES ('c')".to_owned(),
    ))
    .await
    .unwrap();
    let row = db
        .query_one_raw(Statement::from_string(
            backend,
            "SELECT id FROM seq_probe WHERE v = 'c'".to_owned(),
        ))
        .await
        .unwrap()
        .unwrap();
    let id: i64 = row.try_get_by_index(0).unwrap();
    assert_eq!(
        id, 3,
        "a deleted high id must not be reused after the rebuild"
    );

    db.close().await.unwrap();
    database.cleanup().await;
}
