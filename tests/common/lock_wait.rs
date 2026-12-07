//! Lock-wait synchronization for tests that race two database instances.

/// Polls the server's lock-wait view until a session of this test's database
/// waits on a row lock; fails after 10 s. A condition, not a fixed delay.
pub async fn wait_for_lock_waiter(state: &aster_yggdrasil::runtime::AppState) {
    use sea_orm::{ConnectionTrait, DbBackend, Statement};

    // Both instance pools hold their single connection (the request and the
    // rival), so observe through a separate one.
    let db = aster_yggdrasil::db::open_database(
        &state.config.database_config().unwrap(),
        &aster_forge_metrics::NoopMetrics::arc(),
    )
    .await
    .unwrap()
    .writer()
    .clone();
    let backend = db.get_database_backend();
    let sql = match backend {
        DbBackend::Postgres => {
            "SELECT COUNT(*)::bigint FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'"
        }
        DbBackend::MySql => {
            "SELECT COUNT(*) FROM performance_schema.data_lock_waits w \
             JOIN performance_schema.data_locks l \
               ON l.ENGINE_LOCK_ID = w.REQUESTING_ENGINE_LOCK_ID \
             WHERE l.OBJECT_SCHEMA = DATABASE()"
        }
        backend => panic!("no lock-wait view for {backend:?}"),
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let waiting: i64 = db
            .query_one_raw(Statement::from_string(backend, sql))
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index(0)
            .unwrap();
        if waiting > 0 {
            db.close().await.unwrap();
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the claim never blocked on the rival's lock"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}
