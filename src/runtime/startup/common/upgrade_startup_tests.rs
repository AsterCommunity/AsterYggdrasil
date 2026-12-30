//! The production startup path over a synthetic pre-adoption database: the migration crate's
//! `adoption_fixture` writes the legacy rows a release left behind, so the upgrade (the adoption
//! migrations plus every startup check) runs in every CI job. This is the mechanical net for the
//! upgrade path; the pre-adoption releases it models have shipped, and the one-time verification
//! of their frozen migrations is recorded in the release history.

use super::observability_startup_tests::default_logging_health;
use super::observability_startup_tests::{TestRuntimeRoot, isolated_config};
use super::prepare_common_state;
use std::sync::Arc;

/// The product's real startup path opens a synthetic pre-adoption database: the adoption
/// migrations run and every startup check passes (schema readiness, config defaults, the sealed
/// signing key and SMTP password). A second start with the same configuration opens the upgraded
/// database as it is, so the secrets sealed by the first start open with the same master key.
#[tokio::test]
async fn a_synthetic_pre_adoption_database_starts_and_starts_again() {
    use aster_forge_db_migration::testing::{ProductMigrationStop, run_product_migrations_until};
    use aster_yggdrasil_migration::adoption_fixture::{self, FIRST_ADOPTION_MIGRATION};

    let root = TestRuntimeRoot::create();
    let url = format!(
        "sqlite://{}?mode=rwc",
        root.path().join("seeded-upgrade.db").display()
    );
    {
        // SQLite migrations need the single-connection writer, and the pool closes before
        // startup opens its own connection.
        let mut options = sea_orm::ConnectOptions::new(url.clone());
        options.max_connections(1);
        let db = sea_orm::Database::connect(options)
            .await
            .expect("the fixture database should connect");
        run_product_migrations_until::<aster_yggdrasil_migration::Migrator>(
            &db,
            aster_yggdrasil_migration::forge_migrations(),
            &aster_yggdrasil_migration::database_migration_lock_options(),
            ProductMigrationStop::Before(FIRST_ADOPTION_MIGRATION),
            aster_forge_db::clock::Clock::new(std::sync::Arc::new(
                aster_forge_utils::time::SystemClock,
            )),
        )
        .await
        .expect("the legacy schema should migrate");
        adoption_fixture::write_upgrade_fixture(&db).await;
        db.close().await.expect("the fixture pool should close");
    }

    let mut config = isolated_config(root.path());
    config.database.url = Some(url.into());
    let config = Arc::new(config);

    for start in ["the upgrading start", "the start after the upgrade"] {
        let prepared = prepare_common_state(
            Arc::clone(&config),
            default_logging_health(),
            crate::runtime::role::ServeRole::All,
        )
        .await
        .unwrap_or_else(|error| panic!("{start} should succeed: {error}"));
        drop(prepared);
    }
}
