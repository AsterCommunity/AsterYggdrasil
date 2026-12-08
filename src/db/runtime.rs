//! Database runtime component registration and startup preparation.

use crate::db::ForgeStores;
use crate::errors::{AsterError, Result};
use aster_forge_db::DbHandles;
use aster_forge_db::clock::Clock;
use aster_forge_metrics::SharedMetricsRecorder;
use aster_forge_utils::id::RuntimeId;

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
            aster_forge_audit::AUDIT_MANAGER_COMPONENT,
        ]
    } else {
        &[
            aster_forge_tasks::BACKGROUND_TASKS_COMPONENT,
            aster_forge_mail::MAIL_OUTBOX_COMPONENT,
            aster_forge_audit::AUDIT_MANAGER_COMPONENT,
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
) -> aster_forge_runtime::RuntimeComponentBundleRegistration<
    aster_forge_runtime::DatabaseRuntimeComponent,
> {
    aster_forge_runtime::database_component_after(
        db_handles,
        database_shutdown_dependencies(consumes_tasks),
    )
}

/// The database handles and the Forge stores built from the verified migrations.
pub struct PreparedDatabase {
    /// Writer/reader handles, the reader attached after the migrations.
    pub handles: DbHandles,
    /// The Forge-owned stores over the writer.
    pub stores: ForgeStores,
}

/// Opens the writer, runs the Forge and product migrations on it, refuses to continue when
/// the texture search indexes are missing, builds the Forge stores (reading `clock`; mail
/// claims record `instance`), then attaches the reader.
///
/// A failed migration prints its full diagnostic, with the driver's own message, to stderr
/// for the operator; the returned error keeps the redacted text.
pub async fn prepare_database_handles(
    config: &aster_forge_db::DatabaseConfig,
    metrics: &SharedMetricsRecorder,
    clock: Clock,
    instance: RuntimeId,
    verification_key: &aster_forge_crypto::MasterKey,
) -> Result<PreparedDatabase> {
    let mut handles = crate::db::open_database(config, metrics).await?;
    let ready = match aster_yggdrasil_migration::Migrator::run(handles.writer(), clock).await {
        Ok(ready) => ready,
        Err(error) => {
            report_migration_failure(&error, &mut std::io::stderr());
            return Err(AsterError::database_operation(error.to_string()));
        }
    };
    crate::db::texture_search::ensure_texture_search_ready(handles.writer()).await?;
    let stores = ForgeStores::connect(&ready, instance, verification_key)
        .map_err(|error| AsterError::database_operation(error.to_string()))?;
    handles.attach_reader().await?;
    Ok(PreparedDatabase { handles, stores })
}

/// Writes the operator view of a failed startup migration: the step and the driver's own
/// message. For stderr or the startup log only, never a response: it may quote SQL and values.
fn report_migration_failure(
    error: &aster_forge_db_migration::ForgeMigrationsError,
    out: &mut impl std::io::Write,
) {
    if let Err(write_error) = writeln!(
        out,
        "startup migrations failed: {}",
        error.operator_detail()
    ) {
        tracing::error!(
            error = &write_error as &dyn std::error::Error,
            "failed to report the startup migration failure"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PreparedDatabase, database_component, database_shutdown_dependencies,
        prepare_database_handles,
    };
    use aster_forge_db::DatabaseConfig;
    use aster_forge_db::ExecuteSql;

    async fn prepare(config: &DatabaseConfig) -> crate::errors::Result<PreparedDatabase> {
        prepare_database_handles(
            config,
            &aster_forge_metrics::NoopMetrics::arc(),
            aster_forge_db::clock::Clock::new(std::sync::Arc::new(
                aster_forge_utils::time::SystemClock,
            )),
            aster_forge_utils::id::RuntimeId::generate(),
            &aster_forge_crypto::MasterKey::generate(),
        )
        .await
    }
    use aster_forge_runtime::RuntimeComponentBundle;
    use aster_forge_runtime::{HealthCheckScope, HealthStatus};

    #[tokio::test]
    async fn database_component_registers_shutdown_dependency() {
        let db = sea_orm::Database::connect("sqlite::memory:")
            .await
            .expect("database runtime test database should connect");
        let db_handles = aster_forge_db::DbHandles::single(db);

        let registry = aster_forge_runtime::RuntimeComponentRegistry::configured(|registry| {
            database_component(db_handles, true).register(registry);
        });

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
                aster_forge_audit::AUDIT_MANAGER_COMPONENT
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
    async fn prepare_database_handles_connects_and_migrates_database() {
        let config = DatabaseConfig {
            url: "sqlite::memory:".into(),
            pool_size: 1,
            retry_count: 0,
        };

        let prepared = prepare(&config)
            .await
            .expect("database handles should prepare");

        assert!(prepared.handles.writer().ping().await.is_ok());
        assert!(prepared.handles.reader().ping().await.is_ok());
        assert!(
            prepared
                .stores
                .system_config
                .list_all()
                .await
                .expect("the Forge system config table should exist")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn startup_refuses_a_schema_missing_a_texture_search_trigger() {
        let path = std::env::temp_dir().join(format!(
            "asteryggdrasil-search-readiness-{}.db",
            uuid::Uuid::new_v4()
        ));
        let config = DatabaseConfig {
            url: format!("sqlite://{}?mode=rwc", path.display()).into(),
            pool_size: 1,
            retry_count: 0,
        };
        let handles = prepare(&config)
            .await
            .expect("a fresh database should prepare")
            .handles;
        handles
            .writer()
            .execute_sql("DROP TRIGGER trg_wardrobe_items_search_fts_au")
            .await
            .unwrap();
        handles.writer().clone().close().await.unwrap();

        let error = prepare(&config)
            .await
            .err()
            .expect("startup must refuse a schema without the search trigger");
        assert!(
            error.message().contains("trg_wardrobe_items_search_fts_au"),
            "{}",
            error.message()
        );
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[tokio::test]
    async fn database_component_reports_ping_success_and_failure() {
        let db = crate::db::open_database(
            &DatabaseConfig {
                url: "sqlite::memory:".into(),
                pool_size: 1,
                retry_count: 0,
            },
            &aster_forge_metrics::NoopMetrics::arc(),
        )
        .await
        .expect("database health test database should connect")
        .writer()
        .clone();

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
        let db = crate::db::open_database(
            &DatabaseConfig {
                url: "sqlite::memory:".into(),
                pool_size: 1,
                retry_count: 0,
            },
            &aster_forge_metrics::NoopMetrics::arc(),
        )
        .await
        .expect("database readiness test database should connect")
        .writer()
        .clone();
        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();

        registry.register_bundle(aster_forge_runtime::database_health_component(db));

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
