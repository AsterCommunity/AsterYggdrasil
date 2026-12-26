//! Real row-lock waits on the backends that lock rows (PostgreSQL, MySQL): extra connections to
//! a test's database, and the database's own report of transactions waiting for a lock, so a
//! test moves on when the call under test waits, not after a timer.

use std::time::Duration;

use aster_yggdrasil::runtime::AppState;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};
use tokio::time::timeout;

/// How long any step may take before the test fails instead of hanging.
pub const DEADLINE: Duration = Duration::from_secs(30);

/// Another connection to `state`'s database, outside its pool: to hold a lock, or to watch.
pub async fn extra_connection(state: &AppState) -> DatabaseConnection {
    super::database::open_writer(&database_url(state))
        .await
        .writer()
        .clone()
}

/// Returns once `waiters` transactions of the test's own database wait for a lock, as the
/// database reports it.
pub async fn until_waiting(probe: &DatabaseConnection, waiters: i64) {
    let backend = probe.get_database_backend();
    let sql = match backend {
        // A row lock waiter waits on the holder's transaction id: one ungranted lock per waiter.
        DbBackend::Postgres => {
            "SELECT COUNT(DISTINCT l.pid) FROM pg_locks l \
             JOIN pg_stat_activity a ON a.pid = l.pid \
             WHERE NOT l.granted AND a.datname = current_database()"
        }
        DbBackend::MySql => {
            "SELECT COUNT(DISTINCT w.REQUESTING_ENGINE_TRANSACTION_ID) \
             FROM performance_schema.data_lock_waits w \
             JOIN performance_schema.data_locks l \
               ON l.ENGINE_LOCK_ID = w.REQUESTING_ENGINE_LOCK_ID \
             WHERE l.OBJECT_SCHEMA = DATABASE()"
        }
        other @ (DbBackend::Sqlite | _) => panic!("{other:?} does not lock rows"),
    };
    timeout(DEADLINE, async {
        loop {
            let waiting: i64 = probe
                .query_one_raw(Statement::from_string(backend, sql))
                .await
                .expect("the lock wait view should be readable")
                .expect("a count returns a row")
                .try_get_by_index(0)
                .expect("the count is an integer");
            if waiting >= waiters {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the calls under test should wait for the held rows");
}

/// The URL of `state`'s database, for another instance on it.
pub fn database_url(state: &AppState) -> String {
    state
        .config()
        .database
        .url
        .as_ref()
        .and_then(|url| url.as_url())
        .expect("the test configuration holds the database URL")
        .to_owned()
}
