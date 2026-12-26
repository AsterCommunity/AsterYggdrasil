//! Target exclusion shares the only writable SQL session; replacements are forbidden.

use crate::errors::{AsterError, Result};
use sea_orm::{DatabaseConnection, DbBackend, sqlx};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(super) struct TargetLock {
    pub(super) database: Option<DatabaseConnection>,
    _sqlite: Option<std::fs::File>,
}

pub(super) enum TargetLockOptions {
    Postgres(sqlx::postgres::PgConnectOptions),
    MySql(sqlx::mysql::MySqlConnectOptions),
    Sqlite,
}

impl TargetLockOptions {
    pub(super) fn from_database(db: &DatabaseConnection) -> Self {
        match db.get_database_backend() {
            DbBackend::Postgres => {
                Self::Postgres((*db.get_postgres_connection_pool().connect_options()).clone())
            }
            DbBackend::MySql => {
                Self::MySql((*db.get_mysql_connection_pool().connect_options()).clone())
            }
            DbBackend::Sqlite | _ => Self::Sqlite,
        }
    }
}

impl TargetLock {
    #[cfg(test)]
    pub(super) async fn acquire(db: &DatabaseConnection, url: &str) -> Result<Self> {
        Self::acquire_with_options(
            db.get_database_backend(),
            TargetLockOptions::from_database(db),
            url,
        )
        .await
    }

    pub(super) async fn acquire_with_options(
        backend: DbBackend,
        options: TargetLockOptions,
        url: &str,
    ) -> Result<Self> {
        let busy = || {
            AsterError::validation_error(
                "another database migration is applying to this target, or the lock session could not be opened",
            )
        };
        match (backend, options) {
            (DbBackend::Postgres, TargetLockOptions::Postgres(options)) => {
                let opened = Arc::new(AtomicBool::new(false));
                let pool = sqlx::postgres::PgPoolOptions::new()
                    .max_connections(1)
                    .min_connections(0)
                    .max_lifetime(None)
                    .idle_timeout(None)
                    .acquire_timeout(std::time::Duration::from_secs(2))
                    .after_connect(move |connection, _| {
                        let replacement = opened.swap(true, Ordering::SeqCst);
                        Box::pin(async move {
                            if replacement {
                                return Err(sqlx::Error::Protocol(
                                    "migration lock session lost; automatic reconnect is forbidden"
                                        .into(),
                                ));
                            }
                            let acquired: bool =
                                sqlx::query_scalar("SELECT pg_try_advisory_lock(1548690069)")
                                    .fetch_one(connection)
                                    .await?;
                            if !acquired {
                                return Err(sqlx::Error::Protocol(
                                    "target migration is busy".into(),
                                ));
                            }
                            Ok(())
                        })
                    })
                    .connect_with(options)
                    .await
                    .map_err(|_| busy())?;
                Ok(Self {
                    database: Some(pool.into()),
                    ..Self::default()
                })
            }
            (DbBackend::MySql, TargetLockOptions::MySql(options)) => {
                let opened = Arc::new(AtomicBool::new(false));
                let pool = sqlx::mysql::MySqlPoolOptions::new().max_connections(1).min_connections(0)
                    .max_lifetime(None).idle_timeout(None).acquire_timeout(std::time::Duration::from_secs(2))
                    .after_connect(move |connection, _| {
                        let replacement = opened.swap(true, Ordering::SeqCst);
                        Box::pin(async move {
                            if replacement { return Err(sqlx::Error::Protocol("migration lock session lost; automatic reconnect is forbidden".into())); }
                            let acquired: Option<i64> = sqlx::query_scalar("SELECT GET_LOCK(CONCAT('aster_yggdrasil:copy:', LEFT(SHA2(DATABASE(), 256), 32)), 0)").fetch_one(connection).await?;
                            if acquired != Some(1) { return Err(sqlx::Error::Protocol("target migration is busy".into())); }
                            Ok(())
                        })
                    }).connect_with(options).await.map_err(|_| busy())?;
                Ok(Self {
                    database: Some(pool.into()),
                    ..Self::default()
                })
            }
            (DbBackend::Sqlite, TargetLockOptions::Sqlite) => {
                let rest = url
                    .strip_prefix("sqlite://")
                    .or_else(|| url.strip_prefix("sqlite:"))
                    .ok_or_else(|| AsterError::validation_error("invalid SQLite target URL"))?;
                let path = urlencoding::decode(rest.split('?').next().unwrap_or_default())
                    .map_err(|_| {
                        AsterError::validation_error("invalid SQLite target path encoding")
                    })?;
                let path = std::path::Path::new(path.as_ref())
                    .canonicalize()
                    .map_err(|_| {
                        AsterError::database_operation("failed to resolve SQLite target lock path")
                    })?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    let metadata = path.metadata().map_err(|_| {
                        AsterError::database_operation(
                            "failed to inspect SQLite target lock identity",
                        )
                    })?;
                    if metadata.nlink() > 1 {
                        return Err(AsterError::validation_error(
                            "SQLite migration targets with multiple hard links are unsupported",
                        ));
                    }
                }
                let mut lock_path = path.into_os_string();
                lock_path.push(".migration.lock");
                let file = std::fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .read(true)
                    .write(true)
                    .open(std::path::PathBuf::from(lock_path))
                    .map_err(|_| {
                        AsterError::database_operation(
                            "failed to open SQLite target for migration lock",
                        )
                    })?;
                file.try_lock().map_err(|_| busy())?;
                Ok(Self {
                    _sqlite: Some(file),
                    ..Self::default()
                })
            }
            _ => Err(AsterError::validation_error(
                "unsupported target migration lock backend",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aster_forge_db::ExecuteSql as _;
    use sea_orm::{ConnectionTrait, Database, Statement};

    async fn wait_for_mysql_lock_release(db: &DatabaseConnection) {
        tokio::time::timeout(std::time::Duration::from_secs(4), async {
            loop {
                let row = db
                    .query_one_raw(Statement::from_string(
                        DbBackend::MySql,
                        "SELECT IS_FREE_LOCK(CONCAT('aster_yggdrasil:copy:', LEFT(SHA2(DATABASE(), 256), 32)))",
                    ))
                    .await
                    .unwrap()
                    .unwrap();
                if row.try_get_by_index::<i64>(0).unwrap() == 1 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("killed MySQL session must release the migration lock");
    }

    #[tokio::test]
    async fn mysql_lock_session_loss_blocks_writes_and_forbids_reconnect() {
        let suite = aster_forge_test::suite::TestContainerSuite::new("asteryggdrasil");
        let container = aster_forge_test::mysql::MysqlTestContainer::start(&suite).await;
        let db = Database::connect(container.root_url()).await.unwrap();
        let lock = TargetLock::acquire(&db, container.root_url())
            .await
            .unwrap();
        let writer = lock.database.as_ref().unwrap();
        writer
            .execute_unprepared_sql("SET SESSION wait_timeout=30", None)
            .await
            .unwrap();
        let row = writer
            .query_one_raw(Statement::from_string(
                DbBackend::MySql,
                "SELECT CONNECTION_ID()",
            ))
            .await
            .unwrap()
            .unwrap();
        let connection_id: u64 = row.try_get_by_index(0).unwrap();
        assert!(
            TargetLock::acquire(&db, container.root_url())
                .await
                .is_err()
        );
        db.execute_unprepared_sql(&format!("KILL CONNECTION {connection_id}"), None)
            .await
            .unwrap();
        wait_for_mysql_lock_release(&db).await;
        let replacement = TargetLock::acquire(&db, container.root_url())
            .await
            .unwrap();
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(4),
            writer.execute_unprepared_sql("CREATE TEMPORARY TABLE stale_writer (id INT)", None),
        )
        .await
        .expect("a dead lock session must fail within acquire_timeout");
        assert!(
            result.is_err(),
            "old writer must never reconnect after losing its lock"
        );
        replacement.database.unwrap().close().await.unwrap();
        wait_for_mysql_lock_release(&db).await;
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(4),
            writer.execute_unprepared_sql(
                "CREATE TEMPORARY TABLE stale_uncontended_writer (id INT)",
                None,
            ),
        )
        .await
        .expect("a dead lock session must fail even when the target lock is free");
        assert!(
            result.is_err(),
            "old writer must not replace its lost session"
        );
        let fresh = TargetLock::acquire(&db, container.root_url())
            .await
            .unwrap();
        fresh.database.unwrap().close().await.unwrap();
        lock.database.unwrap().close().await.unwrap();
        db.close().await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn sqlite_lock_rejects_hard_link_aliases() {
        let root =
            std::env::temp_dir().join(format!("yggdrasil-hardlink-lock-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let _guard =
            aster_forge_utils::raii::TempDirGuard::new(root.clone(), "migration hardlink lock");
        let first = root.join("first.db");
        let second = root.join("second.db");
        std::fs::write(&first, []).unwrap();
        std::fs::hard_link(&first, &second).unwrap();
        let db = Database::connect(&format!("sqlite://{}?mode=rwc", first.display()))
            .await
            .unwrap();
        let error = TargetLock::acquire(&db, &format!("sqlite://{}?mode=rwc", second.display()))
            .await
            .err()
            .expect("hard-link aliases must be rejected");
        assert!(error.message().contains("multiple hard links"));
        db.close().await.unwrap();
    }
}
