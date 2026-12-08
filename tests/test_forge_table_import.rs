//! Upgrade of an existing deployment onto the Forge-owned tables: the legacy
//! `system_config`, `audit_logs`, `mail_outbox`, `scheduled_tasks` and
//! `runtime_leases` rows move into the `aster_forge_*` tables, the scheduled
//! task namespace is renamed, the legacy tables are dropped, and a second run
//! changes nothing.

#[macro_use]
mod common;

use aster_forge_db::ExecuteSql;
use aster_yggdrasil_migration::{Migrator, MigratorTrait, SchemaManager};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};

/// The first migration of the Forge adoption; the legacy rows are written into
/// the schema right before it.
const FIRST_FORGE_ADOPTION: &str = "m20261207_000001_require_canonical_public_ids";

const LEGACY_TABLES: [&str; 5] = [
    "system_config",
    "audit_logs",
    "mail_outbox",
    "scheduled_tasks",
    "runtime_leases",
];

#[expect(
    clippy::disallowed_methods,
    reason = "seeds the old release's schema by applying only the migrations before the Forge adoption"
)]
async fn old_release_database(url: &str) -> DatabaseConnection {
    let mut options = sea_orm::ConnectOptions::new(url);
    options
        .max_connections(if url.starts_with("sqlite:") { 1 } else { 4 })
        .min_connections(1);
    let db = sea_orm::Database::connect(options).await.unwrap();
    let before = Migrator::migrations()
        .iter()
        .position(|migration| migration.name() == FIRST_FORGE_ADOPTION)
        .unwrap();
    Migrator::up(&db, Some(u32::try_from(before).unwrap()))
        .await
        .unwrap();
    db
}

async fn seed_legacy_rows(db: &DatabaseConnection) {
    let key = if db.get_database_backend() == DbBackend::MySql {
        "`key`"
    } else {
        "\"key\""
    };
    for sql in [
        format!(
            "INSERT INTO users (id,public_uuid,username,email,password_hash,role,status,must_change_password,session_version,created_at,updated_at) VALUES \
             (1,'{}','owner','owner@example.test','hash','user','active',FALSE,1,'2026-11-01 00:00:00','2026-11-01 00:00:00')",
            uuid::Uuid::new_v4().simple()
        ),
        format!(
            "INSERT INTO system_config (id,{key},value,value_type,requires_restart,is_sensitive,source,visibility,namespace,category,description,updated_at,updated_by) VALUES \
             (41,'custom.import_probe','imported value','string',FALSE,FALSE,'custom','private','','custom','probe','2026-11-01 00:00:00',1)"
        ),
        "INSERT INTO audit_logs (id,user_id,action,entity_type,entity_id,details,created_at) VALUES \
         (42,1,'user_login','user',1,'{\"source\":\"import\"}','2026-11-01 00:00:00')"
            .to_owned(),
        "INSERT INTO mail_outbox (id,template_code,to_address,to_name,payload_json,status,attempt_count,next_attempt_at,created_at,updated_at) VALUES \
         (43,'password_reset','owner@example.test','Owner','{\"code\":\"x\"}','pending',0,'2026-11-01 00:00:00','2026-11-01 00:00:00','2026-11-01 00:00:00')"
            .to_owned(),
        "INSERT INTO scheduled_tasks (task_id,namespace,task_name,display_name,next_run_at,created_at,updated_at) VALUES \
         ('aster_yggdrasil:task_cleanup','aster_yggdrasil','task_cleanup','Task cleanup','2026-11-01 00:00:00','2026-11-01 00:00:00','2026-11-01 00:00:00')"
            .to_owned(),
        "INSERT INTO runtime_leases (lease_id,owner_id,expires_at,last_renewed_at,created_at,updated_at) VALUES \
         ('aster_yggdrasil.background_tasks','old-instance','2026-11-01 00:00:00','2026-11-01 00:00:00','2026-11-01 00:00:00','2026-11-01 00:00:00')"
            .to_owned(),
    ] {
        db.execute_sql(&sql).await.unwrap();
    }
}

async fn text(db: &DatabaseConnection, sql: &str) -> Option<String> {
    db.query_one_raw(Statement::from_string(db.get_database_backend(), sql))
        .await
        .unwrap()
        .map(|row| row.try_get_by_index::<String>(0).unwrap())
}

async fn count(db: &DatabaseConnection, table: &str) -> i64 {
    db.query_one_raw(Statement::from_string(
        db.get_database_backend(),
        format!("SELECT COUNT(*) FROM {table}"),
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get_by_index(0)
    .unwrap()
}

// Raw reads on purpose: this test checks what the import wrote into the tables, which no
// store API reports.
async fn assert_imported(db: &DatabaseConnection) {
    assert_eq!(
        text(
            db,
            "SELECT value FROM aster_forge_system_config WHERE id = 41"
        )
        .await
        .as_deref(),
        Some("imported value")
    );
    assert_eq!(
        text(
            db,
            "SELECT action FROM aster_forge_audit_logs WHERE id = 42"
        )
        .await
        .as_deref(),
        Some("user_login")
    );
    assert_eq!(
        text(
            db,
            "SELECT to_address FROM aster_forge_mail_outbox WHERE id = 43"
        )
        .await
        .as_deref(),
        Some("owner@example.test")
    );
    assert_eq!(
        text(
            db,
            "SELECT task_id FROM aster_forge_scheduled_tasks WHERE task_name = 'task_cleanup'"
        )
        .await
        .as_deref(),
        Some("com.astercosm.yggdrasil:task_cleanup"),
        "the scheduled task namespace, and the task id built from it, are renamed"
    );
    assert_eq!(
        text(
            db,
            "SELECT owner_id FROM aster_forge_runtime_leases \
             WHERE lease_id = 'aster_yggdrasil.background_tasks'"
        )
        .await
        .as_deref(),
        Some("old-instance")
    );
    let manager = SchemaManager::new(db);
    for table in LEGACY_TABLES {
        assert!(
            !manager.has_table(table).await.unwrap(),
            "the legacy {table} table is dropped"
        );
    }
}

async fn exercise_import(url: &str) {
    let db = old_release_database(url).await;
    seed_legacy_rows(&db).await;

    Migrator::run(&db).await.unwrap();
    assert_imported(&db).await;
    let rows = [
        count(&db, "aster_forge_system_config WHERE id = 41").await,
        count(&db, "aster_forge_audit_logs").await,
        count(&db, "aster_forge_mail_outbox").await,
        count(&db, "aster_forge_scheduled_tasks").await,
        count(&db, "aster_forge_runtime_leases").await,
    ];
    assert_eq!(rows, [1, 1, 1, 1, 1]);

    // A second run, as after a restart, finds nothing pending and changes nothing.
    Migrator::run(&db).await.unwrap();
    assert_imported(&db).await;
    assert_eq!(
        [
            count(&db, "aster_forge_system_config WHERE id = 41").await,
            count(&db, "aster_forge_audit_logs").await,
            count(&db, "aster_forge_mail_outbox").await,
            count(&db, "aster_forge_scheduled_tasks").await,
            count(&db, "aster_forge_runtime_leases").await,
        ],
        rows
    );
}

#[tokio::test]
async fn sqlite_upgrade_imports_legacy_rows_into_forge_tables() {
    let root = std::env::temp_dir().join(format!("ygg-forge-import-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let guard = aster_forge_utils::raii::TempDirGuard::new(root, "Forge table import test");
    let path = guard.path().join("upgrade.sqlite");
    exercise_import(&format!("sqlite://{}?mode=rwc", path.display())).await;
}

#[tokio::test]
async fn postgres_upgrade_imports_legacy_rows_into_forge_tables() {
    if std::env::var("ASTER_TEST_DATABASE_BACKEND").as_deref() != Ok("postgres") {
        return;
    }
    exercise_import(&common::empty_postgres_test_database_url().await).await;
}

#[tokio::test]
async fn mysql_upgrade_imports_legacy_rows_into_forge_tables() {
    if std::env::var("ASTER_TEST_DATABASE_BACKEND").as_deref() != Ok("mysql") {
        return;
    }
    exercise_import(&common::empty_mysql_test_database_url().await).await;
}
