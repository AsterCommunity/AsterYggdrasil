//! Startup on a restored pre-adoption database (`tmp/ygg-pre-adoption-db`, see its MANIFEST.md):
//! ignored, run by `crates/aster_yggdrasil_migration/scripts/check-seeded-adoption.sh`, which
//! restores a copy and passes its URL in `YGG_SEEDED_DATABASE_URL`.

use super::observability_startup_tests::{TestRuntimeRoot, isolated_config};
use super::prepare_common_state;
use std::sync::Arc;

/// The variable holding the restored copy's URL, set by the seeded check script.
const SEEDED_URL_VARIABLE: &str = "YGG_SEEDED_DATABASE_URL";

/// The product's real startup path opens an upgraded pre-adoption database: the adoption
/// migrations run and every startup check passes (schema readiness, config defaults, the sealed
/// signing key and SMTP password). A second start with the same configuration opens the upgraded
/// database as it is, so the secrets sealed by the first start open with the same master key.
#[tokio::test]
#[ignore = "needs a restored pre-adoption database: crates/aster_yggdrasil_migration/scripts/check-seeded-adoption.sh"]
async fn a_seeded_pre_adoption_database_starts_and_starts_again() {
    let url = std::env::var(SEEDED_URL_VARIABLE).unwrap_or_else(|_| {
        panic!("{SEEDED_URL_VARIABLE} names the restored copy; see check-seeded-adoption.sh")
    });
    let root = TestRuntimeRoot::create();
    let mut config = isolated_config(root.path());
    config.database.url = Some(url.into());
    let config = Arc::new(config);

    for start in ["the upgrading start", "the start after the upgrade"] {
        let prepared = prepare_common_state(Arc::clone(&config))
            .await
            .unwrap_or_else(|error| panic!("{start} should succeed: {error}"));
        drop(prepared);
    }
}

/// The same startup path on a synthetic pre-adoption database: the migration crate's
/// `adoption_fixture` writes the legacy rows a release left behind, so the production upgrade
/// (the adoption migrations plus every startup check, sealing the signing key and the SMTP
/// password on the first start and opening them on the second) runs in every CI job. This is
/// the mechanical net for the upgrade path; the ignored seeded test against a restored copy
/// of the real pre-adoption dump remains the closer test of the real data shapes.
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
        // SQLite migrations need the single-connection writer (as check-seeded-adoption.sh
        // passes one), and the pool closes before startup opens its own connection.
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
        let prepared = prepare_common_state(Arc::clone(&config))
            .await
            .unwrap_or_else(|error| panic!("{start} should succeed: {error}"));
        drop(prepared);
    }
}
