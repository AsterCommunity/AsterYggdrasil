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
        // One baseline per registration, shared by every check run: the
        // comparison is against the previous check, not the process start.
        let baseline = Arc::new(std::sync::Mutex::new(RefusalBaseline::default()));
        registry
            .component(AUDIT_HEALTH_CHECK)
            .kind(RuntimeComponentKind::Product)
            .health(
                AUDIT_HEALTH_CHECK,
                HealthCheckOptions::required(Some(AUDIT_HEALTH_CHECK_TIMEOUT))
                    .with_scopes(HealthCheckScopes::diagnostics()),
                move || {
                    let writer = Arc::clone(&self.writer);
                    let baseline = Arc::clone(&baseline);
                    async move { audit_writer_health_report(&writer, &baseline) }
                },
            );
    }
}

/// The refusal counters the previous check saw. Forge's counters are
/// cumulative, so the component degrades on the *increase* since the last
/// check: a drop that already happened once must not latch the component
/// degraded forever, while drops that keep happening degrade every check.
#[derive(Default)]
struct RefusalBaseline {
    full: u64,
    not_running: u64,
    invalid: u64,
    clock: u64,
}

impl RefusalBaseline {
    /// Whether any refusal counter grew since `self` was recorded, updating
    /// `self` to the new values.
    fn grew_since(&mut self, full: u64, not_running: u64, invalid: u64, clock: u64) -> bool {
        let grew = full > self.full
            || not_running > self.not_running
            || invalid > self.invalid
            || clock > self.clock;
        *self = Self {
            full,
            not_running,
            invalid,
            clock,
        };
        grew
    }
}

/// Builds the `audit` component report from the writer's own counters. The
/// component degrades while drops keep happening (a refusal counter grows
/// between checks, the writer stopped, or either write lane is failing) and
/// recovers once they stop; the cumulative counters stay named in the message
/// either way.
fn audit_writer_health_report(
    writer: &AuditWriter,
    baseline: &std::sync::Mutex<RefusalBaseline>,
) -> HealthComponentReport {
    let snapshot = writer.snapshot();
    let buffered = &snapshot.writer;

    let message = format!(
        "persisted {}, queued {}, refused_full {}, refused_not_running {}{}{}",
        buffered.persisted,
        buffered.queued,
        buffered.refused.full,
        buffered.refused.not_running,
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

    // `snapshot()` reads atomics without blocking, so the mutex is held only
    // for this comparison and never across an await.
    let refusals_grew = {
        let mut baseline = baseline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        baseline.grew_since(
            buffered.refused.full,
            buffered.refused.not_running,
            snapshot.refused_invalid,
            snapshot.refused_clock,
        )
    };
    let degraded = buffered.state == BufferedWriterState::Stopped
        || refusals_grew
        || buffered.batch_failure.is_some()
        || buffered.direct_failure.is_some();
    if degraded {
        return HealthComponentReport::degraded(AUDIT_HEALTH_CHECK, message);
    }
    HealthComponentReport::healthy(AUDIT_HEALTH_CHECK, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aster_forge_audit::testing::AuditWriterFault;
    use aster_forge_audit::{
        AuditLogBufferConfig, AuditLogCreate, AuditLogStore, AuditRecordError,
    };
    use aster_forge_db::schema::ForgeStore as _;
    use aster_forge_runtime::{HealthStatus, OverflowPolicy, WriteFailureClass};
    use aster_forge_utils::idempotency_key::IdempotencyKey;
    use aster_yggdrasil_model::types::audit::AuditEntityType;
    use tokio::time::Instant;

    /// A started writer in the production shape (`AuditWriter::new`: the
    /// default buffer config with the direct-write overflow policy).
    async fn started_writer() -> Arc<AuditWriter> {
        let database = crate::runtime::test_support::connect_in_memory().await;
        let store = AuditLogStore::connect(
            &database.ready,
            aster_forge_db::DbHandles::single(database.db.clone()),
        )
        .expect("the test audit store should connect");
        let writer = Arc::new(AuditWriter::new(store));
        writer
            .start()
            .await
            .expect("the test audit writer should start");
        writer
    }

    /// A started writer whose admission was closed with `begin_drain`, so
    /// every further record is refused as NotRunning and counted.
    async fn draining_writer() -> Arc<AuditWriter> {
        let database = crate::runtime::test_support::connect_in_memory().await;
        let store = AuditLogStore::connect(
            &database.ready,
            aster_forge_db::DbHandles::single(database.db.clone()),
        )
        .expect("the test audit store should connect");
        let writer = Arc::new(AuditWriter::new(store));
        writer
            .start()
            .await
            .expect("the test audit writer should start");
        writer.begin_drain();
        writer
            .record(record("draining-writer-refused"))
            .await
            .expect_err("a record after begin_drain should be refused as NotRunning");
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
    async fn a_drop_degrades_the_report_and_it_recovers_when_drops_stop() {
        let writer = draining_writer().await;
        let baseline = Arc::new(std::sync::Mutex::new(RefusalBaseline::default()));

        let report = audit_writer_health_report(&writer, &baseline);
        assert_eq!(report.status, HealthStatus::Degraded);
        assert!(
            report.message.contains("refused_not_running 1"),
            "the drop counter must be visible: {}",
            report.message
        );

        // The refusal counter is cumulative: once no further drop happens, the
        // component returns to healthy instead of latching degraded forever.
        let report = audit_writer_health_report(&writer, &baseline);
        assert_eq!(report.status, HealthStatus::Healthy);
        assert!(
            report.message.contains("refused_not_running 1"),
            "the historical count stays readable: {}",
            report.message
        );
    }

    #[tokio::test]
    async fn an_injected_full_refusal_degrades_and_recovers_when_admission_resumes() {
        let writer = started_writer().await;
        let baseline = Arc::new(std::sync::Mutex::new(RefusalBaseline::default()));
        let faults = writer.faults();

        faults.arm(AuditWriterFault::Full);
        writer
            .record(record("audit-full-fault-refused"))
            .await
            .expect_err("the armed fault refuses admission as Full");
        let report = audit_writer_health_report(&writer, &baseline);
        assert_eq!(report.status, HealthStatus::Degraded);
        assert!(
            report.message.contains("refused_full 1"),
            "the injected refusal must be visible: {}",
            report.message
        );

        // Clearing the fault resumes admission; the cumulative counter stays
        // named but stops growing, so the report recovers.
        faults.clear();
        writer
            .record(record("audit-full-fault-accepted"))
            .await
            .expect("clearing the fault resumes admission");
        let report = audit_writer_health_report(&writer, &baseline);
        assert_eq!(report.status, HealthStatus::Healthy);
        assert!(
            report.message.contains("refused_full 1"),
            "the historical count stays readable: {}",
            report.message
        );
    }

    #[tokio::test]
    async fn an_injected_batch_write_failure_degrades_and_recovery_persists_the_held_record() {
        let writer = started_writer().await;
        let baseline = Arc::new(std::sync::Mutex::new(RefusalBaseline::default()));
        let faults = writer.faults();

        faults.arm(AuditWriterFault::WriteFailure(
            WriteFailureClass::NotCommitted,
        ));
        writer
            .record(record("audit-batch-fault-held"))
            .await
            .expect("admission still accepts while a write fault is armed");
        // A short deadline: the forced batch attempt fails and the record
        // stays queued for retry, which is exactly the state the snapshot
        // reports — the failure never reaches the table.
        writer
            .flush(Instant::now() + Duration::from_millis(200))
            .await
            .expect_err("the injected failure keeps the record unacknowledged");
        let report = audit_writer_health_report(&writer, &baseline);
        assert_eq!(report.status, HealthStatus::Degraded);
        assert!(
            report.message.contains("queued 1"),
            "the held record must be visible: {}",
            report.message
        );

        // Clearing the fault lets the retry store the held record: nothing
        // was lost to the failure, and the report recovers.
        faults.clear();
        writer
            .flush(Instant::now() + Duration::from_secs(5))
            .await
            .expect("the retried record persists once the fault is cleared");
        assert_eq!(writer.snapshot().writer.persisted, 1);
        let report = audit_writer_health_report(&writer, &baseline);
        assert_eq!(report.status, HealthStatus::Healthy);
    }

    #[tokio::test]
    async fn an_injected_direct_write_failure_degrades_and_recovery_persists_both_records() {
        let database = crate::runtime::test_support::connect_in_memory().await;
        let store = AuditLogStore::connect(
            &database.ready,
            aster_forge_db::DbHandles::single(database.db.clone()),
        )
        .expect("the test audit store should connect");
        // One queue slot, the production overflow policy: the second record
        // overflows onto the direct lane.
        let writer = Arc::new(AuditWriter::with_config(
            store,
            AuditLogBufferConfig::new(1, 100, Duration::from_secs(30)),
            OverflowPolicy::DirectWrite,
            None,
        ));
        writer
            .start()
            .await
            .expect("the test audit writer should start");
        let baseline = Arc::new(std::sync::Mutex::new(RefusalBaseline::default()));
        let faults = writer.faults();

        writer
            .record(record("audit-direct-fault-queued"))
            .await
            .expect("the queue still has a slot");
        faults.arm(AuditWriterFault::WriteFailure(
            WriteFailureClass::UnknownCommit,
        ));
        let error = writer
            .record(record("audit-direct-fault-overflow"))
            .await
            .expect_err("the overflow record's first attempt fails while the fault is armed");
        assert!(
            matches!(error, AuditRecordError::DirectFailed(_)),
            "an overflow record fails on the direct lane: {error:?}"
        );
        let report = audit_writer_health_report(&writer, &baseline);
        assert_eq!(report.status, HealthStatus::Degraded);

        // Clearing the fault lets both lanes store their records.
        faults.clear();
        writer.begin_drain();
        writer
            .flush(Instant::now() + Duration::from_secs(5))
            .await
            .expect("both records persist once the fault is cleared");
        assert_eq!(writer.snapshot().writer.persisted, 2);
        let report = audit_writer_health_report(&writer, &baseline);
        assert_eq!(report.status, HealthStatus::Healthy);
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
        let baseline = Arc::new(std::sync::Mutex::new(RefusalBaseline::default()));

        let report = audit_writer_health_report(&writer, &baseline);
        assert_eq!(report.status, HealthStatus::Healthy);
        assert!(
            report.message.contains("refused_full 0"),
            "the counters stay readable when healthy"
        );
    }
}
