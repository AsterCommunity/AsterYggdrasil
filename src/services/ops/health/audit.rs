//! The audit writer's health: Forge's bounded writer counts what it refuses,
//! and this component reads [`AuditWriter::snapshot`] so dropped records show
//! up in the diagnostics report instead of vanishing silently.

use std::sync::Arc;
use std::time::Duration;

use aster_forge_audit::AuditWriter;
use aster_forge_runtime::{
    BufferedWriterState, HealthCheckOptions, HealthCheckScopes, HealthComponentReport,
    Registration, RuntimeComponentBundle, RuntimeComponentKind, RuntimeComponentRegistry,
};

/// Health-report name of the audit writer check, matching the runtime
/// assembly's audit component identity (`aster_forge_audit::AUDIT_COMPONENT`).
pub const AUDIT_HEALTH_CHECK: &str = aster_forge_audit::AUDIT_COMPONENT;

const AUDIT_HEALTH_CHECK_TIMEOUT: Duration = Duration::from_secs(5);

/// The diagnostics bundle for the product's audit writer: one `audit` health
/// check that reports the writer's counters, so refused records are visible.
pub struct AuditWriterHealthComponent {
    writer: Arc<AuditWriter>,
}

impl AuditWriterHealthComponent {
    /// Builds the audit writer health check from the process's writer.
    #[must_use = "a component does nothing until it is registered"]
    pub const fn new(writer: Arc<AuditWriter>) -> Self {
        Self { writer }
    }
}

impl RuntimeComponentBundle for AuditWriterHealthComponent {
    fn register(self, registry: &mut RuntimeComponentRegistry, _: Registration) {
        registry
            .component(AUDIT_HEALTH_CHECK)
            .kind(RuntimeComponentKind::Product)
            .health(
                AUDIT_HEALTH_CHECK,
                HealthCheckOptions::required(Some(AUDIT_HEALTH_CHECK_TIMEOUT))
                    .with_scopes(HealthCheckScopes::diagnostics()),
                move || {
                    let writer = Arc::clone(&self.writer);
                    async move { audit_writer_health_report(&writer) }
                },
            );
    }
}

/// Builds the `audit` component report from the writer's own counters: any
/// dropped record (queue full, writer stopped) or a failing write lane degrades
/// the component, and the counters are always named in the message.
fn audit_writer_health_report(writer: &AuditWriter) -> HealthComponentReport {
    let snapshot = writer.snapshot();
    let buffered = &snapshot.writer;
    let refused_full = buffered.refused.full;
    let refused_not_running = buffered.refused.not_running;

    let message = format!(
        "persisted {}, queued {}, refused_full {refused_full}, refused_not_running \
         {refused_not_running}{}{}",
        buffered.persisted,
        buffered.queued,
        if snapshot.refused_invalid > 0 {
            format!(", refused_invalid {}", snapshot.refused_invalid)
        } else {
            String::new()
        },
        if snapshot.refused_clock > 0 {
            format!(", refused_clock {}", snapshot.refused_clock)
        } else {
            String::new()
        },
    );

    let degraded = buffered.state == BufferedWriterState::Stopped
        || refused_full > 0
        || refused_not_running > 0
        || buffered.batch_failure.is_some();
    if degraded {
        return HealthComponentReport::degraded(AUDIT_HEALTH_CHECK, message);
    }
    HealthComponentReport::healthy(AUDIT_HEALTH_CHECK, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aster_forge_audit::{AuditLogBufferConfig, AuditLogCreate, AuditLogStore};
    use aster_forge_db::schema::ForgeStore as _;
    use aster_forge_runtime::HealthStatus;
    use aster_forge_utils::idempotency_key::IdempotencyKey;
    use aster_yggdrasil_model::types::audit::AuditEntityType;

    /// A started writer on a store whose table is gone, holding one
    /// unconfirmed record: the next admission refuses as Full.
    async fn full_writer() -> Arc<AuditWriter> {
        let database = crate::runtime::test_support::connect_in_memory().await;
        let store = AuditLogStore::connect(
            &database.ready,
            aster_forge_db::DbHandles::single(database.db.clone()),
        )
        .expect("the test audit store should connect");
        aster_forge_db::ExecuteSql::execute_sql(&database.db, "DROP TABLE aster_forge_audit_logs")
            .await
            .expect("the audit table should drop");
        let writer = Arc::new(AuditWriter::with_config(
            store,
            AuditLogBufferConfig::new(1, 1, Duration::from_millis(50)),
            aster_forge_runtime::OverflowPolicy::DirectWrite,
            None,
        ));
        writer
            .start()
            .await
            .expect("the test audit writer should start");
        writer
            .record(record("full-writer-held"))
            .await
            .expect("the first record should be accepted");
        writer
    }

    fn record(key: &'static str) -> AuditLogCreate {
        AuditLogCreate {
            idempotency_key: IdempotencyKey::parse(key).expect("the idempotency key should parse"),
            user_id: 0,
            action: "server_shutdown".into(),
            entity_type: AuditEntityType::SystemConfig.as_str().into(),
            entity_id: None,
            entity_name: None,
            details: None,
            ip_address: None,
            user_agent: None,
        }
    }

    #[tokio::test]
    async fn refused_records_show_in_the_report_as_degraded_with_counts() {
        let writer = full_writer().await;
        // Capacity 1 with a broken store: the first record holds the batch
        // lane, the second takes the overflow slot, and only then is a record
        // refused as Full.
        let _ = writer.record(record("full-writer-overflow")).await;
        writer
            .record(record("full-writer-refused"))
            .await
            .expect_err(
                "the third record should be refused: the queue is full and the store is broken",
            );

        let report = audit_writer_health_report(&writer);
        assert_eq!(report.status, HealthStatus::Degraded);
        assert!(
            report.message.contains("refused_full 1"),
            "the drop counter must be visible: {}",
            report.message
        );
    }

    #[tokio::test]
    async fn a_running_healthy_writer_reports_healthy() {
        let database = crate::runtime::test_support::connect_in_memory().await;
        let store = AuditLogStore::connect(
            &database.ready,
            aster_forge_db::DbHandles::single(database.db.clone()),
        )
        .expect("the test audit store should connect");
        let writer = AuditWriter::new(store);
        writer
            .start()
            .await
            .expect("the test audit writer should start");

        let report = audit_writer_health_report(&writer);
        assert_eq!(report.status, HealthStatus::Healthy);
        assert!(
            report.message.contains("refused_full 0"),
            "the counters stay readable when healthy"
        );
    }
}
