//! Database runtime component registration.

use crate::errors::{AsterError, Result};
use aster_forge_db::DbHandles;
use aster_forge_db::clock::Clock;
use aster_forge_db::schema::ForgeReady;
use aster_forge_db_migration::ForgeMigrationsErrorKind;
use aster_yggdrasil_metrics::SharedMetricsRecorder;
use aster_yggdrasil_migration::MigrateError;
use aster_yggdrasil_migration::secrets::{SealStagedSecretsError, SecretKeys};

/// Database handles close only after every component that may touch them has
/// stopped. Queue consumers and the leased scheduled group exist only on roles
/// that consume tasks; process maintenance (config reload) runs on every role.
fn database_shutdown_dependencies(consumes_tasks: bool) -> &'static [&'static str] {
    if consumes_tasks {
        &[
            aster_forge_tasks::BACKGROUND_TASKS_COMPONENT,
            crate::components::TASK_CONSUMERS_COMPONENT,
            crate::components::SCHEDULED_TASKS_COMPONENT,
            aster_forge_mail::MAIL_OUTBOX_COMPONENT,
            crate::components::ACCOUNT_FLOWS_COMPONENT,
            aster_forge_audit::AUDIT_COMPONENT,
        ]
    } else {
        // An api-only role runs no mail outbox component.
        &[
            aster_forge_tasks::BACKGROUND_TASKS_COMPONENT,
            crate::components::ACCOUNT_FLOWS_COMPONENT,
            aster_forge_audit::AUDIT_COMPONENT,
        ]
    }
}

/// Creates the database runtime component used by the product entrypoint.
///
/// `consumes_tasks` mirrors `ServeRole::consumes_tasks()` for the process role
/// the component is registered for; it is passed as a plain flag so this
/// module does not depend on the runtime assembly.
pub fn database_component(
    db_handles: DbHandles,
    consumes_tasks: bool,
) -> aster_forge_runtime::DatabaseRuntimeComponent {
    aster_forge_runtime::DatabaseRuntimeComponent::new(
        db_handles,
        database_shutdown_dependencies(consumes_tasks),
    )
}

/// The database after startup: the handles and the proof that Forge's and the
/// product's migrations ran and Forge's tables are in place, which the Forge
/// stores are built from.
pub struct PreparedDatabase {
    /// Reader/writer handles.
    pub handles: DbHandles,
    /// The verified migrations, carrying the process clock.
    pub ready: ForgeReady,
}

/// Opens the writer, runs the migrations on it under the cross-process lock,
/// refuses a schema whose texture search indexes are missing, then attaches
/// the reader. `clock` is the process's one clock, which the stores built from
/// the result read; `keys` seal the secrets a migration staged.
///
/// # Errors
/// Returns the open failure, the migration failure (its operator detail is
/// logged here, or printed to stderr when it lists refused rows, never put into
/// the error) or the search readiness refusal.
pub async fn prepare_database(
    config: &aster_forge_db::DatabaseConfig,
    metrics: &SharedMetricsRecorder,
    clock: Clock,
    keys: &SecretKeys,
) -> Result<PreparedDatabase> {
    let writer = crate::db::connection::open(config, metrics).await?;
    let ready = match aster_yggdrasil_migration::Migrator::run(writer.writer(), clock, keys).await {
        Ok(ready) => ready,
        Err(error) => {
            match &error {
                // The rows to fix hold usernames and player names: for the operator's console,
                // never for the log.
                MigrateError::Migrations(failed)
                    if failed.kind() == ForgeMigrationsErrorKind::RefusedData =>
                {
                    tracing::error!(
                        kind = failed.kind().as_str(),
                        error = %failed,
                        "startup migrations refused the data; the rows to fix are on stderr"
                    );
                    eprintln!("{}", failed.operator_detail());
                }
                MigrateError::Migrations(failed) => tracing::error!(
                    kind = failed.kind().as_str(),
                    detail = %failed.operator_detail(),
                    "startup migrations failed"
                ),
                MigrateError::SealStagedSecrets(failed) => tracing::error!(
                    error = ?failed,
                    "sealing the staged secrets failed"
                ),
            }
            // Startup stops here: close the writer's pool rather than drop it open.
            if let Err(close) = writer.close().await {
                tracing::warn!(error = %close, "closing the writer after failed migrations failed");
            }
            return Err(migration_error(&error));
        }
    };
    if let Err(error) =
        crate::db::texture_search::ensure_texture_search_ready(writer.writer()).await
    {
        if let Err(close) = writer.close().await {
            tracing::warn!(error = %close, "closing the writer after the search check failed");
        }
        return Err(error);
    }
    let handles = writer.attach_reader().await?;
    Ok(PreparedDatabase { handles, ready })
}

/// A refused history, refused data or a product setup mistake is a configuration error the
/// operator acts on; a failed run is a database failure. Secrets left staged
/// refuse startup either way, naming the fix.
pub(crate) fn migration_error(error: &MigrateError) -> AsterError {
    match error {
        MigrateError::Migrations(failed) => match failed.kind() {
            ForgeMigrationsErrorKind::RefusedHistory
            | ForgeMigrationsErrorKind::RefusedData
            | ForgeMigrationsErrorKind::Misconfigured => {
                AsterError::config_error(failed.to_string())
            }
            ForgeMigrationsErrorKind::Failed => AsterError::database_operation(failed.to_string()),
        },
        MigrateError::SealStagedSecrets(
            SealStagedSecretsError::Seal { .. } | SealStagedSecretsError::UnknownSubject { .. },
        ) => AsterError::config_error(error.to_string()),
        MigrateError::SealStagedSecrets(SealStagedSecretsError::Database(_)) => {
            AsterError::database_operation(error.to_string())
        }
    }
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]
mod tests {
    use super::{database_component, database_shutdown_dependencies, prepare_database};
    use aster_forge_db::DatabaseConfig;
    use aster_forge_runtime::{HealthCheckScope, HealthStatus};

    #[tokio::test]
    async fn database_component_registers_shutdown_dependency() {
        let db = sea_orm::Database::connect("sqlite::memory:")
            .await
            .expect("database runtime test database should connect");
        let db_handles = aster_forge_db::DbHandles::single(db);

        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();
        registry.register_bundle(database_component(db_handles, true));

        let descriptor = registry
            .descriptor(aster_forge_runtime::DATABASE_COMPONENT)
            .expect("database component should be registered");
        assert_eq!(
            descriptor.kind,
            aster_forge_runtime::RuntimeComponentKind::Database
        );
        assert_eq!(
            descriptor.dependencies,
            vec![
                aster_forge_tasks::BACKGROUND_TASKS_COMPONENT,
                crate::components::TASK_CONSUMERS_COMPONENT,
                crate::components::SCHEDULED_TASKS_COMPONENT,
                aster_forge_mail::MAIL_OUTBOX_COMPONENT,
                crate::components::ACCOUNT_FLOWS_COMPONENT,
                aster_forge_audit::AUDIT_COMPONENT
            ]
        );
        assert_eq!(descriptor.shutdown.len(), 1);
        assert_eq!(
            descriptor.shutdown[0].phase_name,
            aster_forge_runtime::DATABASE_CONNECTIONS_SHUTDOWN_PHASE
        );
        assert_eq!(descriptor.health_checks.len(), 1);
    }

    #[test]
    fn shutdown_dependencies_track_task_consumption() {
        let dependencies = database_shutdown_dependencies(true);
        assert!(
            dependencies.contains(&crate::components::TASK_CONSUMERS_COMPONENT),
            "task-consuming roles must wait for queue consumers"
        );
        assert!(
            dependencies.contains(&crate::components::SCHEDULED_TASKS_COMPONENT),
            "task-consuming roles must wait for the scheduled group"
        );
        for component in [
            crate::components::TASK_CONSUMERS_COMPONENT,
            crate::components::SCHEDULED_TASKS_COMPONENT,
        ] {
            assert!(
                !database_shutdown_dependencies(false).contains(&component),
                "api-only processes must not depend on {component} they never register"
            );
        }
    }

    #[tokio::test]
    async fn prepare_database_connects_and_migrates_database() {
        let config = DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        };

        let db_handles = prepare_database(
            &config,
            &aster_yggdrasil_metrics::NoopMetrics::arc(),
            crate::runtime::clock::system_clock(),
            &crate::runtime::test_support::secret_keys(),
        )
        .await
        .expect("database handles should prepare")
        .handles;

        assert!(db_handles.writer().ping().await.is_ok());
        assert!(db_handles.reader().ping().await.is_ok());
    }

    #[tokio::test]
    async fn startup_refuses_a_schema_missing_a_texture_search_trigger() {
        use aster_forge_db::ExecuteSql;

        let path = std::env::temp_dir().join(format!(
            "asteryggdrasil-search-readiness-{}.db",
            uuid::Uuid::new_v4()
        ));
        let config = DatabaseConfig {
            url: format!("sqlite://{}?mode=rwc", path.display()).into(),
            pool_size: 1,
            retry_count: 0,
        };
        let handles = prepare_database(
            &config,
            &aster_yggdrasil_metrics::NoopMetrics::arc(),
            crate::runtime::clock::system_clock(),
            &crate::runtime::test_support::secret_keys(),
        )
        .await
        .expect("a fresh database should prepare")
        .handles;
        handles
            .writer()
            .execute_sql("DROP TRIGGER trg_wardrobe_items_search_fts_au")
            .await
            .unwrap();
        handles.writer().clone().close().await.unwrap();

        let error = prepare_database(
            &config,
            &aster_yggdrasil_metrics::NoopMetrics::arc(),
            crate::runtime::clock::system_clock(),
            &crate::runtime::test_support::secret_keys(),
        )
        .await
        .err()
        .expect("startup must refuse a schema without the search trigger");
        assert!(
            error.message().contains("trg_wardrobe_items_search_fts_au"),
            "{}",
            error.message()
        );
        for suffix in ["", "-wal", "-shm"] {
            drop(std::fs::remove_file(format!("{}{suffix}", path.display())));
        }
    }

    #[tokio::test]
    async fn database_component_reports_ping_success_and_failure() {
        let db = crate::db::connection::open(
            &DatabaseConfig {
                url: "sqlite::memory:".into(),
                pool_size: 1,
                retry_count: 0,
            },
            &aster_yggdrasil_metrics::NoopMetrics::arc(),
        )
        .await
        .map(|writer| writer.writer().clone())
        .expect("database health test database should connect");

        let healthy = aster_forge_runtime::check_database_component(&db).await;
        assert_eq!(healthy.status, HealthStatus::Healthy);
        assert_eq!(healthy.message, "database ping succeeded");

        db.close_by_ref()
            .await
            .expect("database health test database should close");
        let unhealthy = aster_forge_runtime::check_database_component(&db).await;
        assert_eq!(unhealthy.status, HealthStatus::Unhealthy);
        assert!(unhealthy.message.contains("database ping failed"));
    }

    #[tokio::test]
    async fn database_health_check_registers_readiness_component() {
        let db = crate::db::connection::open(
            &DatabaseConfig {
                url: "sqlite::memory:".into(),
                pool_size: 1,
                retry_count: 0,
            },
            &aster_yggdrasil_metrics::NoopMetrics::arc(),
        )
        .await
        .map(|writer| writer.writer().clone())
        .expect("database readiness test database should connect");
        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();

        registry.register_bundle(aster_forge_runtime::DatabaseHealthComponent::new(db));

        assert_eq!(registry.len(), 1);
        let report = registry.run_health(HealthCheckScope::Readiness).await;
        let component_names = report
            .components
            .iter()
            .map(|component| component.name)
            .collect::<Vec<_>>();
        assert_eq!(
            component_names,
            vec![aster_forge_runtime::DATABASE_COMPONENT]
        );
        assert_eq!(report.status(), HealthStatus::Healthy);
    }
}
