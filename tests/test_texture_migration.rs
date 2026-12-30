//! Upgrade preservation and restart boundaries for the unreleased texture migration.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

#[macro_use]
mod common;

use aster_forge_db::ExecuteSql as _;
use aster_yggdrasil_migration::{Migrator, MigratorTrait, SchemaManager};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};

const TEXTURE_MIGRATION: &str = "m20261129_000001_texture_assets_and_blobs";
const FINGERPRINT_MIGRATION: &str = "m20261130_000001_wardrobe_item_fingerprints";

/// Position of `name` in the migration list: applying that many steps leaves
/// the schema right before it.
fn migration_index(name: &str) -> usize {
    Migrator::migrations()
        .iter()
        .position(|migration| migration.name() == name)
        .unwrap()
}

/// Runs Forge's migrations and the product's up to, not including, `name`,
/// through the production path (Forge's stepper).
async fn migrate_before(db: &sea_orm::DatabaseConnection, name: &'static str) {
    aster_forge_db_migration::testing::run_product_migrations_until::<Migrator>(
        db,
        aster_yggdrasil_migration::forge_migrations(),
        &aster_yggdrasil_migration::database_migration_lock_options(),
        aster_forge_db_migration::testing::ProductMigrationStop::Before(name),
        aster_yggdrasil::runtime::clock::system_clock(),
    )
    .await
    .unwrap();
}

async fn scalar(db: &DatabaseConnection, sql: &str) -> i64 {
    db.query_one_raw(Statement::from_string(db.get_database_backend(), sql))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

/// The legacy fixture holds two wardrobe textures of one owner with the same
/// type, model, and content: the lower texture id keeps the fingerprint, the
/// later duplicate is grandfathered with NULL, and the unique index exists.
async fn assert_wardrobe_fingerprints(db: &DatabaseConnection) {
    let hash = "a".repeat(64);
    assert_eq!(
        scalar(
            db,
            &format!(
                "SELECT COUNT(*) FROM wardrobe_items \
                 WHERE texture_id = 1 AND fingerprint = 'skin:default:{hash}'"
            )
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            db,
            "SELECT COUNT(*) FROM wardrobe_items WHERE texture_id = 2 AND fingerprint IS NULL"
        )
        .await,
        1
    );
    assert!(
        SchemaManager::new(db)
            .has_index("wardrobe_items", "idx_wardrobe_items_user_fingerprint")
            .await
            .unwrap()
    );
    // The index enforces the invariant for new rows on every backend.
    assert!(
        db.execute_unprepared_sql(
            &format!(
                "UPDATE wardrobe_items SET fingerprint = 'skin:default:{hash}' WHERE texture_id = 2"
            ),
            None
        )
        .await
        .is_err()
    );
}

async fn exercise_upgrade(url: &str) {
    let mut options = sea_orm::ConnectOptions::new(url);
    options
        .max_connections(if url.starts_with("sqlite:") { 1 } else { 4 })
        .min_connections(1);
    let db = sea_orm::Database::connect(options).await.unwrap();
    migrate_before(&db, TEXTURE_MIGRATION).await;
    db.execute_unprepared_sql(
        "INSERT INTO users (id,public_uuid,username,email,password_hash,role,status,must_change_password,session_version,created_at,updated_at) VALUES
         (1,'00000000000040008000000000000001','owner','owner@example.test','hash','user','active',FALSE,1,'2026-11-01 00:00:00','2026-11-01 00:00:00'),
         (2,'00000000000040008000000000000002','reporter','reporter@example.test','hash','user','active',FALSE,1,'2026-11-01 00:00:00','2026-11-01 00:00:00')", None
    ).await.unwrap();
    db.execute_unprepared_sql(
        "INSERT INTO minecraft_profiles (id,user_id,uuid,name,texture_model,uploadable_textures,created_at,updated_at)
         VALUES (1,1,'11111111111111111111111111111111','Migrated','default','skin,cape','2026-11-01 00:00:00','2026-11-01 00:00:00')", None
    ).await.unwrap();
    for (id, status, wardrobe) in [
        (1, "published", "TRUE"),
        (2, "rejected", "TRUE"),
        (3, "private", "FALSE"),
    ] {
        db.execute_unprepared_sql(&format!(
            "INSERT INTO minecraft_textures (id,user_id,texture_type,hash,storage_key,mime_type,file_size,width,height,texture_model,visibility,is_wardrobe_item,library_status,library_submitted_at,library_reviewed_at,created_at,updated_at)
             VALUES ({id},1,'skin','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','aa/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.png','image/png',10,64,64,'default','public',{wardrobe},'{status}','2026-11-01 00:00:00','2026-11-02 00:00:00','2026-11-01 00:00:00','2026-11-02 00:00:00')"
        ), None).await.unwrap();
    }
    db.execute_unprepared_sql(
        "INSERT INTO minecraft_profile_textures (profile_id,texture_id,texture_type,created_at,updated_at)
         VALUES (1,2,'skin','2026-11-01 00:00:00','2026-11-01 00:00:00')", None
    ).await.unwrap();
    db.execute_unprepared_sql(
        "INSERT INTO minecraft_texture_reports (texture_id,reporter_user_id,reason,status,created_at,updated_at)
         VALUES (1,2,'other','pending','2026-11-03 00:00:00','2026-11-03 00:00:00')", None
    ).await.unwrap();

    aster_yggdrasil_migration::Migrator::run(
        &db,
        aster_yggdrasil::runtime::clock::system_clock(),
        &common::secret_keys(),
    )
    .await
    .unwrap_or_else(|error| match &error {
        aster_yggdrasil_migration::MigrateError::Migrations(failed) => {
            panic!("the upgrade should run: {}", failed.operator_detail())
        }
        other => panic!("the upgrade should run: {other:?}"),
    });
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM minecraft_textures").await,
        3
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT COUNT(*) FROM minecraft_profile_textures WHERE texture_id=2"
        )
        .await,
        1
    );
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM wardrobe_items").await, 2);
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM texture_library_rounds").await,
        3
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT COUNT(*) FROM minecraft_texture_blobs WHERE ref_count=3"
        )
        .await,
        1
    );
    // NO ACTION must preserve the live-asset protection on every backend,
    // including the schema used by offline cross-database copies.
    assert!(
        db.execute_unprepared_sql("DELETE FROM minecraft_texture_blobs", None)
            .await
            .is_err()
    );
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM minecraft_texture_blobs").await,
        1
    );
    // Every fixture texture owns a round, so a non-null round_id alone
    // cannot catch a report linked to another texture's round: the report
    // must point at texture 1's published round.
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM minecraft_texture_reports").await,
        1
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT COUNT(*) FROM minecraft_texture_reports rpt
             JOIN texture_library_rounds lr ON lr.id = rpt.round_id
             WHERE rpt.texture_id = 1 AND lr.texture_id = 1 AND lr.status = 'published'"
        )
        .await,
        1
    );
    // Moderation evidence snapshots were backfilled onto rounds and reports.
    assert_eq!(
        scalar(
            &db,
            "SELECT COUNT(*) FROM texture_library_rounds \
             WHERE texture_hash = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' \
               AND texture_owner_user_id = 1 AND texture_type = 'skin' \
               AND texture_model = 'default' AND texture_display_name IS NULL"
        )
        .await,
        3
    );
    assert_eq!(
        scalar(
            &db,
            "SELECT COUNT(*) FROM minecraft_texture_reports \
             WHERE texture_hash = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' \
               AND texture_owner_user_id = 1 AND texture_type = 'skin' \
               AND texture_model = 'default' AND texture_display_name IS NULL \
               AND round_id IS NOT NULL"
        )
        .await,
        1
    );
    let manager = SchemaManager::new(&db);
    for column in [
        "hash",
        "storage_key",
        "mime_type",
        "file_size",
        "is_wardrobe_item",
        "display_name",
        "library_status",
        "library_submitted_at",
        "library_reviewed_at",
        "library_reviewer_user_id",
        "library_review_note",
    ] {
        assert!(
            !manager
                .has_column("minecraft_textures", column)
                .await
                .unwrap(),
            "{column}"
        );
    }
    // Re-executing after every old column is gone must be harmless, including
    // a database whose backfill legitimately produced no wardrobe rows.
    let migrations = Migrator::migrations();
    migrations[migration_index(TEXTURE_MIGRATION)]
        .up(&manager)
        .await
        .unwrap();
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM minecraft_textures").await,
        3
    );
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM texture_library_rounds").await,
        3
    );
    assert_wardrobe_fingerprints(&db).await;
    // The texture migration is irreversible: its own down refuses, and the history keeps it.
    // Products never roll back (Forge's stepper only migrates forward), so this is the
    // migration's down alone.
    assert!(
        migrations[migration_index(TEXTURE_MIGRATION)]
            .down(&manager)
            .await
            .is_err()
    );
    assert_eq!(scalar(&db, "SELECT COUNT(*) FROM seaql_migrations WHERE version='m20261129_000001_texture_assets_and_blobs'").await, 1);
    assert_wardrobe_fingerprints(&db).await;
    // Moderation evidence no longer cascades with the texture row: deleting
    // texture 1 leaves its round(s) and report row in place.
    db.execute_unprepared_sql("DELETE FROM wardrobe_items WHERE texture_id = 1", None)
        .await
        .unwrap();
    db.execute_unprepared_sql("DELETE FROM minecraft_textures WHERE id = 1", None)
        .await
        .unwrap();
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM texture_library_rounds").await,
        3
    );
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM minecraft_texture_reports").await,
        1
    );
    if db.get_database_backend() == DbBackend::Sqlite {
        assert_eq!(scalar(&db, "PRAGMA foreign_keys").await, 1);
        assert!(
            db.query_all_raw(Statement::from_string(
                DbBackend::Sqlite,
                "PRAGMA foreign_key_check"
            ))
            .await
            .unwrap()
            .is_empty()
        );
    }
    db.close().await.unwrap();
}

/// Removes the scratch SQLite file even when the test panics mid-exercise:
/// the failure path must not leak `/tmp` databases.
struct ScratchSqliteFile(std::path::PathBuf);

impl Drop for ScratchSqliteFile {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.0));
    }
}

/// One test per backend selection: the configured backend's upgrade path runs
/// for real on every invocation, so a pg/mysql-named body can never pass green
/// without running just because sqlite was selected.
#[tokio::test]
async fn texture_upgrade_preserves_duplicates_bindings_and_history_on_the_configured_backend() {
    match common::database::configured_test_database_backend() {
        common::database::TestDatabaseBackend::Sqlite => {
            let scratch = ScratchSqliteFile(std::path::PathBuf::from(format!(
                "/tmp/ygg-texture-migration-{}.sqlite",
                uuid::Uuid::new_v4()
            )));
            exercise_upgrade(&format!("sqlite://{}?mode=rwc", scratch.0.display())).await;
        }
        common::database::TestDatabaseBackend::Postgres => {
            exercise_upgrade(&common::database::empty_postgres_test_database_url().await).await;
        }
        common::database::TestDatabaseBackend::MySql => {
            exercise_upgrade(&common::database::empty_mysql_test_database_url().await).await;
        }
    }
}

async fn exercise_migration_lock_contention(
    holder: sea_orm::DatabaseConnection,
    waiter: sea_orm::DatabaseConnection,
) {
    use std::time::Duration;

    use aster_forge_db_migration::{MigrationLockOptions, with_migration_lock};
    use tokio::sync::oneshot;
    use tokio::time::timeout;

    let (acquired_tx, acquired_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    // Reproduce the previously released runtime's lock, not a private test
    // namespace. The product Migrator must wait on this same lock.
    let holding = tokio::spawn(async move {
        let result = with_migration_lock(
            &holder,
            &MigrationLockOptions::new("aster_yggdrasil:database_migrations"),
            |_| {
                Box::pin(async move {
                    acquired_tx.send(()).unwrap();
                    release_rx.await.unwrap();
                    Ok(())
                })
            },
        )
        .await;
        holder.close().await.unwrap();
        result
    });
    timeout(Duration::from_secs(30), acquired_rx)
        .await
        .unwrap()
        .unwrap();

    let mut waiting = tokio::spawn(async move {
        let result = aster_yggdrasil_migration::Migrator::run(
            &waiter,
            aster_yggdrasil::runtime::clock::system_clock(),
            &common::secret_keys(),
        )
        .await;
        (waiter, result)
    });
    let blocked = timeout(Duration::from_millis(200), &mut waiting)
        .await
        .is_err();
    // Always release the holder before asserting, even if coordination failed.
    release_tx.send(()).unwrap();
    timeout(Duration::from_secs(30), holding)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(blocked, "migration bypassed the existing product lock");
    let (database, result) = timeout(Duration::from_secs(30), waiting)
        .await
        .unwrap()
        .unwrap();
    result.unwrap();
    assert_eq!(
        usize::try_from(scalar(&database, "SELECT COUNT(*) FROM seaql_migrations").await).unwrap(),
        Migrator::migrations().len()
    );
    // A subsequent upgrade must acquire the lock again and see no pending work.
    aster_yggdrasil_migration::Migrator::run(
        &database,
        aster_yggdrasil::runtime::clock::system_clock(),
        &common::secret_keys(),
    )
    .await
    .unwrap();
    database
        .execute_unprepared_sql(
            "INSERT INTO seaql_migrations (version, applied_at) VALUES ('unknown', 1)",
            None,
        )
        .await
        .unwrap();
    let error = timeout(
        Duration::from_secs(30),
        aster_yggdrasil_migration::Migrator::run(
            &database,
            aster_yggdrasil::runtime::clock::system_clock(),
            &common::secret_keys(),
        ),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(error.to_string().contains("unknown"));
    database
        .execute_unprepared_sql("DELETE FROM seaql_migrations WHERE version='unknown'", None)
        .await
        .unwrap();
    timeout(
        Duration::from_secs(30),
        aster_yggdrasil_migration::Migrator::run(
            &database,
            aster_yggdrasil::runtime::clock::system_clock(),
            &common::secret_keys(),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    database.close().await.unwrap();
}

/// One test per backend selection: the configured backend's lock contention
/// path runs for real on every invocation instead of passing green untouched.
#[tokio::test]
async fn product_migrator_waits_on_existing_runtime_lock_on_the_configured_backend() {
    async fn connect(url: &str) -> sea_orm::DatabaseConnection {
        sea_orm::Database::connect(url).await.unwrap()
    }

    match common::database::configured_test_database_backend() {
        common::database::TestDatabaseBackend::Sqlite => {
            // The product migrator refuses a SQLite writer pool above one
            // connection, so each side of the contention opens a pool of one.
            let scratch = ScratchSqliteFile(std::path::PathBuf::from(format!(
                "/tmp/ygg-migration-lock-{}.sqlite",
                uuid::Uuid::new_v4()
            )));
            let mut options =
                sea_orm::ConnectOptions::new(format!("sqlite://{}?mode=rwc", scratch.0.display()));
            options.max_connections(1);
            let holder = sea_orm::Database::connect(options.clone()).await.unwrap();
            let waiter = sea_orm::Database::connect(options).await.unwrap();
            exercise_migration_lock_contention(holder, waiter).await;
        }
        common::database::TestDatabaseBackend::Postgres => {
            let url = common::database::empty_postgres_test_database_url().await;
            exercise_migration_lock_contention(connect(&url).await, connect(&url).await).await;
        }
        common::database::TestDatabaseBackend::MySql => {
            let url = common::database::empty_mysql_test_database_url().await;
            exercise_migration_lock_contention(connect(&url).await, connect(&url).await).await;
        }
    }
}

#[tokio::test]
async fn empty_texture_upgrade_is_restartable() {
    let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
    aster_yggdrasil_migration::Migrator::run(
        &db,
        aster_yggdrasil::runtime::clock::system_clock(),
        &common::secret_keys(),
    )
    .await
    .unwrap();
    let migrations = Migrator::migrations();
    // Every product migration must be safe to re-run on its own completed
    // state (MySQL commits DDL statement by statement, so a resumed run can
    // start from any point after a crash).
    for name in [TEXTURE_MIGRATION, FINGERPRINT_MIGRATION] {
        migrations[migration_index(name)]
            .up(&SchemaManager::new(&db))
            .await
            .unwrap();
    }
    assert_eq!(
        scalar(&db, "SELECT COUNT(*) FROM minecraft_texture_blobs").await,
        0
    );
}

#[tokio::test]
async fn sqlite_product_migrator_rejects_multiple_writer_connections_before_ddl() {
    let path = format!("/tmp/ygg-migration-pool-{}.sqlite", uuid::Uuid::new_v4());
    let mut options = sea_orm::ConnectOptions::new(format!("sqlite://{path}?mode=rwc"));
    options.max_connections(2);
    let db = sea_orm::Database::connect(options).await.unwrap();
    let error = aster_yggdrasil_migration::Migrator::run(
        &db,
        aster_yggdrasil::runtime::clock::system_clock(),
        &common::secret_keys(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(
            error,
            aster_yggdrasil_migration::MigrateError::Migrations(
                aster_forge_db_migration::ForgeMigrationsError::SqliteWriterPool {
                    max_connections: Some(2)
                }
            )
        ),
        "a second writer connection is refused: {error:?}"
    );
    assert!(
        !SchemaManager::new(&db)
            .has_table("seaql_migrations")
            .await
            .unwrap()
    );
    db.close().await.unwrap();
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn sqlite_migrator_restores_original_fk_mode_on_success_and_failure() {
    let mut options = sea_orm::ConnectOptions::new("sqlite::memory:");
    options.max_connections(1);
    let db = sea_orm::Database::connect(options).await.unwrap();
    migrate_before(&db, TEXTURE_MIGRATION).await;
    db.execute_unprepared_sql("PRAGMA foreign_keys=OFF", None)
        .await
        .unwrap();
    db.execute_unprepared_sql(
        "CREATE TABLE broken_child (parent_id BIGINT REFERENCES users(id))",
        None,
    )
    .await
    .unwrap();
    db.execute_unprepared_sql("INSERT INTO broken_child VALUES (999)", None)
        .await
        .unwrap();
    db.execute_unprepared_sql("PRAGMA foreign_keys=ON", None)
        .await
        .unwrap();
    assert!(
        aster_yggdrasil_migration::Migrator::run(
            &db,
            aster_yggdrasil::runtime::clock::system_clock(),
            &common::secret_keys()
        )
        .await
        .is_err()
    );
    assert_eq!(scalar(&db, "PRAGMA foreign_keys").await, 1);
    assert!(
        SchemaManager::new(&db)
            .has_column("minecraft_textures", "hash")
            .await
            .unwrap()
    );
    assert!(
        !SchemaManager::new(&db)
            .has_table("minecraft_texture_blobs")
            .await
            .unwrap()
    );
    db.execute_unprepared_sql("DELETE FROM broken_child", None)
        .await
        .unwrap();
    db.execute_unprepared_sql("PRAGMA foreign_keys=OFF", None)
        .await
        .unwrap();
    aster_yggdrasil_migration::Migrator::run(
        &db,
        aster_yggdrasil::runtime::clock::system_clock(),
        &common::secret_keys(),
    )
    .await
    .unwrap();
    assert_eq!(scalar(&db, "PRAGMA foreign_keys").await, 0);
}
