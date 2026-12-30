//! `up` drops `public_reason` and widens `reason` to 1000 characters; the column guards keep a
//! repeated run a no-op, and `down` refuses because the old values cannot be restored.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};

use aster_forge_db_migration::testing::ProductMigrationStop;

use crate::test_support::{migrate_until, test_database};

use super::{Migration, PUBLIC_REASON, REASON_MAX_CHARS, TABLE};

/// This migration, by name.
const MIGRATION: &str = "m20261230_000003_user_ban_reason_text";

async fn has_column(db: &DatabaseConnection, column: &str) -> bool {
    SchemaManager::new(db)
        .has_column(TABLE, column)
        .await
        .expect("the column probe should run")
}

/// The declared maximum length of `user_bans.reason` on the length-enforcing backends.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "DatabaseBackend is non-exhaustive; every tested backend is matched above"
)]
async fn reason_max_length(db: &DatabaseConnection) -> Option<i64> {
    let backend = db.get_database_backend();
    let sql = match backend {
        DatabaseBackend::Postgres => {
            "SELECT character_maximum_length::bigint FROM information_schema.columns \
             WHERE table_schema = current_schema() AND table_name = 'user_bans' \
             AND column_name = 'reason'"
                .to_owned()
        }
        DatabaseBackend::MySql => {
            "SELECT character_maximum_length FROM information_schema.columns \
             WHERE table_schema = DATABASE() AND table_name = 'user_bans' \
             AND column_name = 'reason'"
                .to_owned()
        }
        other => panic!("{other:?} does not enforce the declared length"),
    };
    db.query_one_raw(Statement::from_string(backend, sql))
        .await
        .expect("the column length should query")
        .expect("the reason column exists")
        .try_get_by_index(0)
        .expect("the length decodes as an integer")
}

#[tokio::test]
async fn up_drops_public_reason_and_widens_reason_once() {
    let database = test_database("ygg_user_ban_reason_text").await;
    let db = database.connect().await;

    migrate_until(&db, ProductMigrationStop::Before(MIGRATION)).await;
    assert!(
        has_column(&db, PUBLIC_REASON).await,
        "the previous schema still has public_reason"
    );

    migrate_until(&db, ProductMigrationStop::Through(MIGRATION)).await;
    assert!(
        !has_column(&db, PUBLIC_REASON).await,
        "up drops public_reason"
    );
    if db.get_database_backend() != DatabaseBackend::Sqlite {
        assert_eq!(
            reason_max_length(&db).await,
            Some(i64::from(REASON_MAX_CHARS)),
            "reason accepts 1000 characters"
        );
    }

    // A second up runs against the migrated shape: the guards keep it a no-op.
    let manager = SchemaManager::new(&db);
    Migration
        .up(&manager)
        .await
        .expect("a repeated up should no-op");
    assert!(!has_column(&db, PUBLIC_REASON).await);
    if db.get_database_backend() != DatabaseBackend::Sqlite {
        assert_eq!(
            reason_max_length(&db).await,
            Some(1000),
            "reason stays wide"
        );
    }

    let error = Migration
        .down(&manager)
        .await
        .expect_err("down must refuse the irreversible removal");
    assert!(
        error.to_string().contains("irreversible"),
        "down explains why it refuses: {error}"
    );

    db.close().await.unwrap();
    database.cleanup().await;
}
