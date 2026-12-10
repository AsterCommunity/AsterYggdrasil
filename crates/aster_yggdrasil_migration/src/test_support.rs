//! Shared helpers of this crate's tests.

use std::sync::Arc;

use aster_forge_db::clock::Clock;

/// The fixed master key a test seals the providers' client secrets with.
pub(crate) fn client_secret_keys() -> crate::provider_secrets::ClientSecretKeys {
    crate::provider_secrets::ClientSecretKeys::new(
        aster_forge_crypto::MasterKey::new(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .expect("the test master key is valid"),
    )
}

/// The clock a test hands to `Migrator::run`: the system wall clock, as in production.
pub(crate) fn system_clock() -> Clock {
    Clock::new(Arc::new(aster_forge_utils::time::SystemClock))
}

/// The backend a backend-aware test runs on, from `ASTER_TEST_DATABASE_BACKEND`
/// (`sqlite`, the default, `postgres` or `mysql`), as the application's tests
/// choose it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TestBackend {
    Sqlite,
    Postgres,
    MySql,
}

impl TestBackend {
    pub(crate) fn configured() -> Self {
        match std::env::var("ASTER_TEST_DATABASE_BACKEND").as_deref() {
            Ok("postgres") => Self::Postgres,
            Ok("mysql") => Self::MySql,
            Ok("sqlite") | Err(_) => Self::Sqlite,
            Ok(other) => panic!("unknown ASTER_TEST_DATABASE_BACKEND {other:?}"),
        }
    }
}

fn container_suite() -> &'static aster_forge_test::suite::TestContainerSuite {
    static SUITE: std::sync::OnceLock<aster_forge_test::suite::TestContainerSuite> =
        std::sync::OnceLock::new();
    SUITE.get_or_init(|| {
        aster_forge_test::suite::TestContainerSuite::new("asteryggdrasil-migration")
    })
}

/// An empty database on the configured backend; `prefix` names it.
pub(crate) async fn test_database(prefix: &str) -> aster_forge_test::database::TestDatabase {
    use aster_forge_test::database::TestDatabase;
    match TestBackend::configured() {
        TestBackend::Sqlite => TestDatabase::sqlite(prefix),
        TestBackend::Postgres => TestDatabase::postgres(container_suite(), prefix).await,
        TestBackend::MySql => TestDatabase::mysql(container_suite(), prefix).await,
    }
}

/// The variable holding the URL of a restored pre-adoption database (`tmp/ygg-pre-adoption-db`),
/// set by `scripts/check-seeded-adoption.sh`.
const SEEDED_URL_VARIABLE: &str = "YGG_SEEDED_DATABASE_URL";

/// A connection to the restored pre-adoption database the seeded check passes: one connection,
/// which SQLite migrations need (a single-connection writer) and which suits every backend.
pub(crate) async fn seeded_database() -> sea_orm_migration::sea_orm::DatabaseConnection {
    let url = std::env::var(SEEDED_URL_VARIABLE).unwrap_or_else(|_| {
        panic!(
            "{SEEDED_URL_VARIABLE} names the restored copy; see scripts/check-seeded-adoption.sh"
        )
    });
    let mut options = sea_orm_migration::sea_orm::ConnectOptions::new(url);
    options.max_connections(1);
    sea_orm_migration::sea_orm::Database::connect(options)
        .await
        .unwrap()
}
