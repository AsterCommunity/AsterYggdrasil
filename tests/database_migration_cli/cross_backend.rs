//! Every `<backend>_to_<backend>` copy and resume combination, driven by the shared
//! drivers in this file.
#![expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]

use super::{
    assert_migrated_product_rows, assert_ready_report, run_migration, seed_database,
    temp_sqlite_url,
};

use aster_forge_db::ExecuteSql as _;
use sea_orm::{ConnectionTrait, Database, Statement};

async fn cross_backend_e2e(target: String) {
    let (_guard, source) = temp_sqlite_url("migration-cross-backend-source");
    let source_db = seed_database(&source, 1).await;
    source_db
        .close()
        .await
        .expect("source should close before migration");
    let output = run_migration(&source, &target, &[]).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = assert_ready_report(&output);
    assert_eq!(report["data"]["ready_to_cutover"], true);
    let url = report["data"]["target"]["database_url"]
        .as_str()
        .expect("redacted target url should be present");
    assert!(
        !url.contains("asterpass"),
        "report must redact database credentials: {url}"
    );
    assert_migrated_product_rows(&target, 1).await;
}

async fn cross_backend_chain(source_backend: &str, target_backend: &str) {
    let source = match source_backend {
        "postgres" => crate::common::database::postgres_test_database_url().await,
        "mysql" => crate::common::database::mysql_test_database_url().await,
        _ => panic!("unsupported source fixture backend"),
    };
    let (_sqlite_guard, sqlite) = temp_sqlite_url("migration-chain-seed");
    let sqlite_db = seed_database(&sqlite, 1).await;
    sqlite_db.close().await.expect("seed should close");
    let first = run_migration(&sqlite, &source, &[]).await;
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    if source_backend == "postgres" {
        let db = Database::connect(&source).await.unwrap();
        db.execute_unprepared_sql(
            "ALTER TABLE account_profiles ALTER COLUMN avatar_version TYPE SMALLINT",
            None,
        )
        .await
        .unwrap();
        db.close().await.unwrap();
    }

    let (target_guard, target) = match target_backend {
        "postgres" => (
            None,
            crate::common::database::postgres_test_database_url().await,
        ),
        "mysql" => (
            None,
            crate::common::database::mysql_test_database_url().await,
        ),
        "sqlite" => {
            let (guard, url) = temp_sqlite_url("migration-chain-target");
            (Some(guard), url)
        }
        _ => panic!("unsupported target fixture backend"),
    };
    let _target_guard = target_guard;
    let output = run_migration(&source, &target, &[]).await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = assert_ready_report(&output);
    assert_eq!(report["data"]["ready_to_cutover"], true);
    assert_migrated_product_rows(&target, 1).await;
}

async fn cross_backend_resume(source_backend: &str, target_backend: &str) {
    let (source_guard, source) = match source_backend {
        "sqlite" => {
            let (guard, url) = temp_sqlite_url("migration-resume-cross-source");
            (Some(guard), url)
        }
        "postgres" => (
            None,
            crate::common::database::postgres_test_database_url().await,
        ),
        "mysql" => (
            None,
            crate::common::database::mysql_test_database_url().await,
        ),
        _ => panic!("unsupported source fixture backend"),
    };
    let _source_guard = source_guard;
    if source_backend == "sqlite" {
        let source_db = seed_database(&source, 2).await;
        source_db.close().await.expect("source should close");
    } else {
        let (_seed_guard, seed) = temp_sqlite_url("migration-resume-cross-seed");
        let seed_db = seed_database(&seed, 2).await;
        seed_db.close().await.expect("seed should close");
        let seeded = run_migration(&seed, &source, &[]).await;
        assert!(
            seeded.status.success(),
            "{}",
            String::from_utf8_lossy(&seeded.stderr)
        );
    }

    let (target_guard, target) = match target_backend {
        "postgres" => (
            None,
            crate::common::database::postgres_test_database_url().await,
        ),
        "mysql" => (
            None,
            crate::common::database::mysql_test_database_url().await,
        ),
        "sqlite" => {
            let (guard, url) = temp_sqlite_url("migration-resume-cross-target");
            (Some(guard), url)
        }
        _ => panic!("unsupported target fixture backend"),
    };
    let _target_guard = target_guard;
    let failed = run_migration(
        &source,
        &target,
        &[
            ("ASTER_CLI_COPY_BATCH_SIZE", "1"),
            ("ASTER_CLI_FAIL_AFTER_BATCHES", "1"),
        ],
    )
    .await;
    assert!(!failed.status.success(), "injected batch failure must fail");
    let resumed = run_migration(&source, &target, &[]).await;
    assert!(
        resumed.status.success(),
        "{}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    let report = assert_ready_report(&resumed);
    assert_eq!(report["data"]["resume"]["resumed"], true);
    assert_eq!(report["data"]["resume"]["status"], "completed");
    assert_eq!(report["data"]["ready_to_cutover"], true);
    assert_migrated_product_rows(&target, 2).await;
}

#[tokio::test]
async fn sqlite_to_postgres_copies_all_product_data_and_redacts_credentials() {
    let target = crate::common::database::empty_postgres_test_database_url().await;
    let db = Database::connect(&target).await.unwrap();
    let row = db.query_one_raw(Statement::from_string(sea_orm::DbBackend::Postgres,
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema=current_schema() AND table_name='account_profiles'"
    )).await.unwrap().unwrap();
    assert_eq!(row.try_get_by_index::<i64>(0).unwrap(), 0);
    db.close().await.unwrap();
    cross_backend_e2e(target).await;
}

#[tokio::test]
async fn sqlite_to_postgres_resumes_after_a_committed_batch() {
    cross_backend_resume("sqlite", "postgres").await;
}

#[tokio::test]
async fn sqlite_to_mysql_copies_all_product_data_and_redacts_credentials() {
    cross_backend_e2e(crate::common::database::mysql_test_database_url().await).await;
}

#[tokio::test]
async fn sqlite_to_mysql_resumes_after_a_committed_batch() {
    cross_backend_resume("sqlite", "mysql").await;
}

#[tokio::test]
async fn postgres_to_mysql_copies_all_product_data() {
    cross_backend_chain("postgres", "mysql").await;
}

#[tokio::test]
async fn postgres_to_mysql_resumes_after_a_committed_batch() {
    cross_backend_resume("postgres", "mysql").await;
}

#[tokio::test]
async fn mysql_to_sqlite_copies_all_product_data() {
    cross_backend_chain("mysql", "sqlite").await;
}

#[tokio::test]
async fn mysql_to_sqlite_resumes_after_a_committed_batch() {
    cross_backend_resume("mysql", "sqlite").await;
}

#[tokio::test]
async fn postgres_to_sqlite_copies_all_product_data() {
    cross_backend_chain("postgres", "sqlite").await;
}

#[tokio::test]
async fn postgres_to_sqlite_resumes_after_a_committed_batch() {
    cross_backend_resume("postgres", "sqlite").await;
}

#[tokio::test]
async fn mysql_to_postgres_copies_all_product_data() {
    cross_backend_chain("mysql", "postgres").await;
}

#[tokio::test]
async fn mysql_to_postgres_resumes_after_a_committed_batch() {
    cross_backend_resume("mysql", "postgres").await;
}
