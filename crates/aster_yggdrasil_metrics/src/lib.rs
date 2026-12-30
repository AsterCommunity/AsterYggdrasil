//! AsterYggdrasil product metrics contracts and AsterForge adapters.
//!
//! The recorder wraps the shared Forge `InfrastructureMetricsRecorder` on the same
//! instance-owned provider, so product-domain instruments (`aster_yggdrasil_*`) and
//! shared Forge instruments (`aster_*`, HTTP, DB, cache, tasks, runtime health) export
//! together with the same resource identity.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::unreachable,
        clippy::expect_used,
        clippy::panic,
        clippy::unimplemented,
        clippy::todo
    )
)]

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub use aster_forge_metrics::RoleReadiness;
use aster_forge_metrics::SharedMetricsRecorder as SharedForgeMetricsRecorder;
use tokio_util::sync::CancellationToken;

/// Health of a scheduled maintenance task's latest run, as published by the catalog sampler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduledTaskHealth {
    /// The last run succeeded, ran idly or was degraded without being classified as failed.
    Healthy,
    /// The last run failed.
    Failing,
}

/// Audit writer counters sampled from `AuditWriter::snapshot`.
#[derive(Debug, Clone, Copy, Default)]
pub struct AuditWriterSample {
    /// Records queued in the batched writer, including any in-flight chunk.
    pub queued: u64,
    /// Overflow records waiting for a direct write (zero or one).
    pub direct_pending: u64,
    /// Age in seconds of the oldest unacknowledged record, zero when nothing is pending.
    pub oldest_pending_age_seconds: f64,
    /// Records acknowledged by the store since the writer started.
    pub persisted: u64,
    /// Records refused because the buffer was full.
    pub refused_full: u64,
    /// Records refused because the writer was not running.
    pub refused_not_running: u64,
    /// Records refused as invalid.
    pub refused_invalid: u64,
    /// Records refused because the clock could not date them.
    pub refused_clock: u64,
}

/// Records AsterYggdrasil product and shared infrastructure metrics.
///
/// Every method defaults to a no-op so tests and builds without the `metrics`
/// feature execute the same product paths without conditional branches.
#[expect(
    unused_variables,
    reason = "default no-op metric methods intentionally ignore their inputs"
)]
pub trait MetricsRecorder: Send + Sync {
    /// Returns whether this recorder performs real metric collection.
    fn enabled(&self) -> bool {
        false
    }

    /// Returns the Forge recorder used by shared middleware, database, cache and task hooks.
    fn forge_recorder(&self) -> SharedForgeMetricsRecorder {
        aster_forge_metrics::NoopMetrics::arc()
    }

    /// Records an authentication event (delegated to Forge `aster_auth_events_total`).
    fn record_auth_event(&self, action: &'static str, status: &'static str, reason: &'static str) {}

    /// Records a generic application event (delegated to Forge `aster_application_events_total`).
    fn record_application_event(
        &self,
        category: &'static str,
        event: &'static str,
        status: &'static str,
    ) {
    }

    /// Records one runtime configuration reload attempt.
    fn record_config_reload(
        &self,
        source: &'static str,
        decision: &'static str,
        status: &'static str,
        changed_keys: u64,
        duration_seconds: f64,
    ) {
    }

    /// Records one runtime configuration mutation.
    fn record_config_mutation(
        &self,
        source: &'static str,
        operation: &'static str,
        status: &'static str,
        changed_keys: u64,
    ) {
    }

    /// Publishes role readiness from the ready endpoint result.
    fn role_readiness(&self, readiness: RoleReadiness) {}

    /// Records one failed periodic operational-sampling stage (`mail_outbox` or `scheduled_tasks`).
    fn record_sampler_failure(&self, stage: &'static str) {}

    /// Records an operation against an external system.
    fn record_external_operation(
        &self,
        system: &'static str,
        operation: &'static str,
        status: &'static str,
        duration_seconds: f64,
    ) {
    }

    /// Records one Yggdrasil protocol action outcome.
    fn record_protocol_event(&self, action: &'static str, outcome: &'static str) {}

    /// Records one CAPTCHA challenge or verification outcome.
    fn record_captcha_event(&self, event: &'static str, status: &'static str) {}

    /// Records one capability rejection caused by an active user ban.
    fn record_ban_rejection(&self, scope: &str) {}

    /// Records one texture object-storage operation and its duration.
    fn record_texture_storage_operation(
        &self,
        driver: &'static str,
        operation: &'static str,
        status: &'static str,
        duration_seconds: f64,
    ) {
    }

    /// Records one in-process cache lookup outcome (`hit` or `miss`).
    fn record_cache_event(&self, cache: &'static str, result: &'static str) {}

    /// Records one scheduled maintenance task run and its duration.
    fn record_scheduled_task_run(&self, task: &str, outcome: &'static str, duration_seconds: f64) {}

    /// Publishes the object counts of the latest successful storage consistency check.
    fn record_storage_consistency(&self, checked: u64, missing: u64, hash_mismatched: u64) {}

    /// Publishes the object counts of the latest successful texture cleanup run.
    fn record_texture_cleanup(
        &self,
        scanned: u64,
        deleted: u64,
        skipped: u64,
        failed: u64,
        preview_deleted: u64,
    ) {
    }

    /// Sets the current pending/retry mail outbox row count.
    fn set_mail_outbox_active(&self, count: u64) {}

    /// Publishes one audit writer snapshot.
    fn record_audit_writer(&self, sample: AuditWriterSample) {}

    /// Publishes one scheduled task's catalog status.
    fn record_scheduled_task_status(
        &self,
        task: &str,
        health: ScheduledTaskHealth,
        last_run_timestamp: f64,
    ) {
    }

    /// Builds the optional Forge system-metrics updater task.
    fn system_metrics_updater_task(
        &self,
        shutdown_token: CancellationToken,
    ) -> Option<Pin<Box<dyn Future<Output = ()> + Send + 'static>>> {
        None
    }
}

/// Shared trait object used by AsterYggdrasil runtime and business components.
pub type SharedMetricsRecorder = Arc<dyn MetricsRecorder>;

/// No-op recorder used by tests and builds without metric collection.
pub struct NoopMetrics;

impl MetricsRecorder for NoopMetrics {}

impl NoopMetrics {
    /// Creates a no-op metrics recorder.
    pub fn new() -> Self {
        Self
    }

    /// Creates a shared no-op metrics recorder.
    pub fn arc() -> SharedMetricsRecorder {
        Arc::new(Self::new())
    }
}

impl Default for NoopMetrics {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "metrics")]
mod product {
    aster_forge_metrics::product_metrics! {
        pub struct YggdrasilProductMetrics {
            protocol_events: counter("aster.yggdrasil.protocol", "events",
                "Yggdrasil protocol action outcomes.",
                &["action", "outcome"],
            ).with_unit("{event}"),
            captcha_events: counter("aster.yggdrasil.captcha", "events",
                "CAPTCHA challenge and verification outcomes.",
                &["event", "status"],
            ).with_unit("{event}"),
            ban_rejections: counter("aster.yggdrasil.ban", "rejections",
                "Capability requests rejected by an active user ban.",
                &["scope"],
            ).with_unit("{event}"),
            texture_storage_operations: counter("aster.yggdrasil.texture_storage", "operations",
                "Texture object-storage operations by driver and outcome.",
                &["driver", "operation", "status"],
            ).with_unit("{operation}"),
            texture_storage_duration: histogram_with_buckets("aster.yggdrasil.texture_storage", "operation.duration",
                "Texture object-storage operation duration.",
                &["driver", "operation", "status"],
                &[0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 15.0, 60.0],
            ).with_unit("s"),
            cache_events: counter("aster.yggdrasil.cache", "events",
                "In-process cache lookup outcomes by cache name.",
                &["cache", "result"],
            ).with_unit("{lookup}"),
            scheduled_task_runs: counter("aster.yggdrasil.scheduled_task", "runs",
                "Scheduled maintenance task runs by outcome.",
                &["task", "outcome"],
            ).with_unit("{run}"),
            scheduled_task_duration: histogram_with_buckets("aster.yggdrasil.scheduled_task", "duration",
                "Scheduled maintenance task run duration.",
                &["task", "outcome"],
                &[0.01, 0.1, 1.0, 5.0, 15.0, 60.0, 300.0, 900.0, 3600.0],
            ).with_unit("s"),
            storage_consistency_objects: gauge("aster.yggdrasil.storage_consistency", "objects",
                "Object counts from the latest successful storage consistency check.",
                &["result"],
            ).with_unit("{object}"),
            texture_cleanup_objects: gauge("aster.yggdrasil.texture_cleanup", "objects",
                "Object counts from the latest successful texture cleanup run.",
                &["result"],
            ).with_unit("{object}"),
            mail_outbox_active: gauge("aster.yggdrasil.mail", "outbox.active",
                "Pending or retry mail outbox rows.",
                &[],
            ).with_unit("{mail}"),
            audit_writer_pending: gauge("aster.yggdrasil.audit", "writer.pending",
                "Audit records waiting in the buffered writer.",
                &["kind"],
            ).with_unit("{record}"),
            audit_writer_oldest_pending_age: gauge("aster.yggdrasil.audit", "writer.oldest_pending.age",
                "Age of the oldest audit record not yet stored.",
                &[],
            ).with_unit("s"),
            audit_writer_persisted: gauge("aster.yggdrasil.audit", "writer.persisted",
                "Audit records acknowledged by the store since writer start.",
                &[],
            ).with_unit("{record}"),
            audit_writer_refused: gauge("aster.yggdrasil.audit", "writer.refused",
                "Audit records refused at admission since writer start.",
                &["reason"],
            ).with_unit("{record}"),
            scheduled_task_last_run: gauge("aster.yggdrasil.scheduled_task", "last_run.timestamp",
                "Unix timestamp of the last scheduled task run.",
                &["task"],
            ).with_unit("s"),
            scheduled_task_failing: gauge("aster.yggdrasil.scheduled_task", "failing",
                "Whether the scheduled task's last run failed: 1 failing, 0 healthy.",
                &["task"],
            ).with_unit("{state}"),
            sampler_failures: counter("aster.yggdrasil.sampler", "failures",
                "Periodic operational metric sampler failures by stage.",
                &["stage"],
            ).with_unit("{failure}"),
        }
    }
}

/// Builds the product recorder against an explicit, instance-owned provider.
///
/// # Errors
///
/// Returns a registration error when Forge or the product schema is rejected.
pub fn create_metrics_recorder(
    provider: aster_forge_metrics::MetricsProvider,
) -> aster_forge_metrics::MetricResult<SharedMetricsRecorder> {
    #[cfg(feature = "metrics")]
    if provider.enabled() {
        let forge = Arc::new(aster_forge_metrics::InfrastructureMetricsRecorder::new(
            provider.clone(),
        )?);
        let product = product::YggdrasilProductMetrics::register(&provider)?;
        return Ok(Arc::new(YggdrasilMetricsRecorder { forge, product }));
    }
    let _ = provider;
    Ok(NoopMetrics::arc())
}

#[cfg(feature = "metrics")]
struct YggdrasilMetricsRecorder {
    forge: SharedForgeMetricsRecorder,
    product: product::YggdrasilProductMetrics,
}

#[cfg(feature = "metrics")]
impl MetricsRecorder for YggdrasilMetricsRecorder {
    fn enabled(&self) -> bool {
        self.forge.enabled()
    }

    fn forge_recorder(&self) -> SharedForgeMetricsRecorder {
        self.forge.clone()
    }

    fn record_auth_event(&self, action: &'static str, status: &'static str, reason: &'static str) {
        self.forge.record_auth_event(action, status, reason);
    }

    fn record_application_event(
        &self,
        category: &'static str,
        event: &'static str,
        status: &'static str,
    ) {
        self.forge.record_application_event(category, event, status);
    }

    fn record_config_reload(
        &self,
        source: &'static str,
        decision: &'static str,
        status: &'static str,
        changed_keys: u64,
        duration_seconds: f64,
    ) {
        self.forge
            .record_config_reload(source, decision, status, changed_keys, duration_seconds);
    }

    fn record_config_mutation(
        &self,
        source: &'static str,
        operation: &'static str,
        status: &'static str,
        changed_keys: u64,
    ) {
        self.forge
            .record_config_mutation(source, operation, status, changed_keys);
    }

    fn role_readiness(&self, readiness: RoleReadiness) {
        self.forge.role_readiness(readiness);
    }

    fn record_sampler_failure(&self, stage: &'static str) {
        self.product.sampler_failures.bind(&[stage]).inc(1);
    }

    fn record_external_operation(
        &self,
        system: &'static str,
        operation: &'static str,
        status: &'static str,
        duration_seconds: f64,
    ) {
        self.forge
            .record_external_operation(system, operation, status, duration_seconds);
    }

    fn record_protocol_event(&self, action: &'static str, outcome: &'static str) {
        self.product.protocol_events.bind(&[action, outcome]).inc(1);
    }

    fn record_captcha_event(&self, event: &'static str, status: &'static str) {
        self.product.captcha_events.bind(&[event, status]).inc(1);
    }

    fn record_ban_rejection(&self, scope: &str) {
        self.product.ban_rejections.bind(&[scope]).inc(1);
    }

    fn record_texture_storage_operation(
        &self,
        driver: &'static str,
        operation: &'static str,
        status: &'static str,
        duration_seconds: f64,
    ) {
        let labels = [driver, operation, status];
        self.product.texture_storage_operations.bind(&labels).inc(1);
        self.product
            .texture_storage_duration
            .bind(&labels)
            .observe(duration_seconds);
    }

    fn record_cache_event(&self, cache: &'static str, result: &'static str) {
        self.product.cache_events.bind(&[cache, result]).inc(1);
    }

    fn record_scheduled_task_run(&self, task: &str, outcome: &'static str, duration_seconds: f64) {
        let labels = [task, outcome];
        self.product.scheduled_task_runs.bind(&labels).inc(1);
        self.product
            .scheduled_task_duration
            .bind(&labels)
            .observe(duration_seconds);
    }

    fn record_storage_consistency(&self, checked: u64, missing: u64, hash_mismatched: u64) {
        let product = &self.product;
        product
            .storage_consistency_objects
            .bind(&["checked"])
            .set(checked as f64);
        product
            .storage_consistency_objects
            .bind(&["missing"])
            .set(missing as f64);
        product
            .storage_consistency_objects
            .bind(&["hash_mismatched"])
            .set(hash_mismatched as f64);
    }

    fn record_texture_cleanup(
        &self,
        scanned: u64,
        deleted: u64,
        skipped: u64,
        failed: u64,
        preview_deleted: u64,
    ) {
        let product = &self.product;
        for (result, value) in [
            ("scanned", scanned),
            ("deleted", deleted),
            ("skipped", skipped),
            ("failed", failed),
            ("preview_deleted", preview_deleted),
        ] {
            product
                .texture_cleanup_objects
                .bind(&[result])
                .set(value as f64);
        }
    }

    fn set_mail_outbox_active(&self, count: u64) {
        self.product.mail_outbox_active.bind(&[]).set(count as f64);
    }

    fn record_audit_writer(&self, sample: AuditWriterSample) {
        let product = &self.product;
        product
            .audit_writer_pending
            .bind(&["queued"])
            .set(sample.queued as f64);
        product
            .audit_writer_pending
            .bind(&["direct"])
            .set(sample.direct_pending as f64);
        product
            .audit_writer_oldest_pending_age
            .bind(&[])
            .set(sample.oldest_pending_age_seconds);
        product
            .audit_writer_persisted
            .bind(&[])
            .set(sample.persisted as f64);
        for (reason, value) in [
            ("full", sample.refused_full),
            ("not_running", sample.refused_not_running),
            ("invalid", sample.refused_invalid),
            ("clock", sample.refused_clock),
        ] {
            product
                .audit_writer_refused
                .bind(&[reason])
                .set(value as f64);
        }
    }

    fn record_scheduled_task_status(
        &self,
        task: &str,
        health: ScheduledTaskHealth,
        last_run_timestamp: f64,
    ) {
        let product = &self.product;
        product
            .scheduled_task_last_run
            .bind(&[task])
            .set(last_run_timestamp);
        product
            .scheduled_task_failing
            .bind(&[task])
            .set(match health {
                ScheduledTaskHealth::Healthy => 0.0,
                ScheduledTaskHealth::Failing => 1.0,
            });
    }

    fn system_metrics_updater_task(
        &self,
        shutdown_token: CancellationToken,
    ) -> Option<Pin<Box<dyn Future<Output = ()> + Send + 'static>>> {
        self.forge.system_metrics_updater_task(shutdown_token)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "prometheus")]
    use super::AuditWriterSample;
    use super::{NoopMetrics, RoleReadiness, ScheduledTaskHealth};
    use tokio_util::sync::CancellationToken;

    #[cfg(feature = "metrics")]
    #[test]
    fn product_catalog_is_namespaced_and_has_unique_wire_names() {
        let provider = aster_forge_metrics::MetricsProvider::builder()
            .build()
            .unwrap();
        super::product::YggdrasilProductMetrics::register(&provider).unwrap();
        let descriptors = provider.descriptors();
        let mut names = std::collections::BTreeSet::new();
        for descriptor in descriptors {
            if descriptor.subsystem.starts_with("aster.yggdrasil.") {
                assert!(
                    descriptor.prometheus_name().starts_with("aster_yggdrasil_"),
                    "{}",
                    descriptor.prometheus_name()
                );
            }
            assert!(names.insert(descriptor.prometheus_name()));
            assert!(!descriptor.name.ends_with("_total"));
        }
    }

    #[test]
    fn noop_recorder_is_disabled_for_yggdrasil_and_forge_consumers() {
        let recorder = NoopMetrics::arc();
        assert!(!recorder.enabled());
        assert!(!recorder.forge_recorder().enabled());
        assert!(
            recorder
                .system_metrics_updater_task(CancellationToken::new())
                .is_none()
        );
    }

    #[test]
    fn noop_recorder_accepts_every_event_shape_without_panicking() {
        let recorder = NoopMetrics::arc();
        recorder.record_auth_event("login", "failure", "invalid_credentials");
        recorder.record_application_event("category", "event", "status");
        recorder.record_config_reload("file", "applied", "success", 0, 0.0);
        recorder.record_config_mutation("api", "update", "success", u64::MAX);
        recorder.role_readiness(RoleReadiness::NotReady);
        recorder.role_readiness(RoleReadiness::Ready);
        recorder.record_sampler_failure("mail_outbox");
        recorder.record_external_operation("smtp", "send", "failure", 0.0);
        recorder.record_protocol_event("", "");
        recorder.record_captcha_event("", "");
        recorder.record_ban_rejection("");
        recorder.record_texture_storage_operation("", "", "", 0.0);
        recorder.record_texture_storage_operation("s3", "put_file", "failure", f64::MAX);
        recorder.record_cache_event("", "");
        recorder.record_scheduled_task_run("", "", 0.0);
        recorder.record_storage_consistency(0, 0, 0);
        recorder.record_texture_cleanup(0, 0, 0, 0, 0);
        recorder.set_mail_outbox_active(0);
        recorder.record_audit_writer(super::AuditWriterSample::default());
        recorder.record_scheduled_task_status("", ScheduledTaskHealth::Healthy, 0.0);
        assert!(
            recorder
                .system_metrics_updater_task(CancellationToken::new())
                .is_none()
        );
    }

    #[cfg(feature = "metrics")]
    #[test]
    fn disabled_provider_yields_a_noop_product_recorder() {
        let provider = aster_forge_metrics::MetricsProvider::builder()
            .build()
            .unwrap();
        assert!(!provider.enabled());
        let recorder = super::create_metrics_recorder(provider).unwrap();
        assert!(!recorder.enabled());
        assert!(!recorder.forge_recorder().enabled());
        assert!(recorder.forge_recorder().provider().is_none());
        recorder.record_protocol_event("validate", "success");
    }

    #[cfg(feature = "prometheus")]
    #[tokio::test]
    async fn product_and_forge_metrics_export_from_the_same_provider() {
        let provider = aster_forge_metrics::MetricsProvider::builder()
            .with_prometheus()
            .unwrap()
            .build()
            .unwrap();
        let recorder = super::create_metrics_recorder(provider.clone()).unwrap();
        assert!(recorder.enabled());

        recorder.record_auth_event("login", "success", "ok");
        recorder.record_application_event("config", "reload", "success");
        recorder.record_config_reload("file", "applied", "success", 2, 0.5);
        recorder.record_config_mutation("api", "upsert", "success", 1);
        recorder.record_external_operation("smtp", "send", "failure", 0.25);
        recorder.record_protocol_event("authenticate", "success");
        recorder.record_captcha_event("verify", "failed");
        recorder.record_ban_rejection("yggdrasil.join");
        recorder.record_texture_storage_operation("local", "get_stream", "not_found", 0.02);
        recorder.record_cache_event("texture_preview_bytes", "hit");
        recorder.record_scheduled_task_run("system-health-check", "worked", 0.5);
        recorder.record_storage_consistency(10, 1, 2);
        recorder.record_texture_cleanup(5, 2, 1, 1, 3);
        recorder.set_mail_outbox_active(4);
        recorder.record_audit_writer(AuditWriterSample {
            queued: 3,
            direct_pending: 1,
            oldest_pending_age_seconds: 12.5,
            persisted: 100,
            refused_full: 1,
            refused_not_running: 2,
            refused_invalid: 3,
            refused_clock: 4,
        });
        recorder.record_scheduled_task_status(
            "system-health-check",
            ScheduledTaskHealth::Failing,
            1234.0,
        );
        recorder.record_sampler_failure("mail_outbox");
        recorder.role_readiness(RoleReadiness::Ready);

        let body = provider
            .export_prometheus(std::time::Duration::from_secs(1))
            .await
            .unwrap();
        for expected in [
            "aster_auth_events_total{action=\"login\",reason=\"ok\",status=\"success\"} 1",
            "aster_application_events_total{category=\"config\",event=\"reload\",status=\"success\"} 1",
            "aster_config_reloads_total{decision=\"applied\",source=\"file\",status=\"success\"} 1",
            "aster_config_reload_duration_seconds_count{decision=\"applied\",source=\"file\",status=\"success\"} 1",
            "aster_config_mutations_total{operation=\"upsert\",source=\"api\",status=\"success\"} 1",
            "aster_external_operations_total{operation=\"send\",status=\"failure\",system=\"smtp\"} 1",
            "aster_external_operation_duration_seconds_count{operation=\"send\",status=\"failure\",system=\"smtp\"} 1",
            "aster_yggdrasil_protocol_events_total{action=\"authenticate\",outcome=\"success\"} 1",
            "aster_yggdrasil_captcha_events_total{event=\"verify\",status=\"failed\"} 1",
            "aster_yggdrasil_ban_rejections_total{scope=\"yggdrasil.join\"} 1",
            "aster_yggdrasil_texture_storage_operations_total{driver=\"local\",operation=\"get_stream\",status=\"not_found\"} 1",
            "aster_yggdrasil_texture_storage_operation_duration_seconds_count{driver=\"local\",operation=\"get_stream\",status=\"not_found\"} 1",
            "aster_yggdrasil_cache_events_total{cache=\"texture_preview_bytes\",result=\"hit\"} 1",
            "aster_yggdrasil_scheduled_task_runs_total{outcome=\"worked\",task=\"system-health-check\"} 1",
            "aster_yggdrasil_scheduled_task_duration_seconds_count{outcome=\"worked\",task=\"system-health-check\"} 1",
            "aster_yggdrasil_storage_consistency_objects{result=\"checked\"} 10",
            "aster_yggdrasil_storage_consistency_objects{result=\"missing\"} 1",
            "aster_yggdrasil_storage_consistency_objects{result=\"hash_mismatched\"} 2",
            "aster_yggdrasil_texture_cleanup_objects{result=\"scanned\"} 5",
            "aster_yggdrasil_texture_cleanup_objects{result=\"deleted\"} 2",
            "aster_yggdrasil_texture_cleanup_objects{result=\"preview_deleted\"} 3",
            "aster_yggdrasil_mail_outbox_active 4",
            "aster_yggdrasil_audit_writer_pending{kind=\"queued\"} 3",
            "aster_yggdrasil_audit_writer_pending{kind=\"direct\"} 1",
            "aster_yggdrasil_audit_writer_oldest_pending_age_seconds 12.5",
            "aster_yggdrasil_audit_writer_persisted 100",
            "aster_yggdrasil_audit_writer_refused{reason=\"full\"} 1",
            "aster_yggdrasil_audit_writer_refused{reason=\"not_running\"} 2",
            "aster_yggdrasil_audit_writer_refused{reason=\"invalid\"} 3",
            "aster_yggdrasil_audit_writer_refused{reason=\"clock\"} 4",
            "aster_yggdrasil_scheduled_task_last_run_timestamp_seconds{task=\"system-health-check\"} 1234",
            "aster_yggdrasil_scheduled_task_failing{task=\"system-health-check\"} 1",
            "aster_yggdrasil_sampler_failures_total{stage=\"mail_outbox\"} 1",
            "aster_runtime_ready 1",
        ] {
            assert!(
                body.lines().any(|line| line == expected),
                "missing {expected} in {body}"
            );
        }
        assert!(
            recorder
                .forge_recorder()
                .provider()
                .unwrap()
                .descriptors()
                .iter()
                .any(|d| d.prometheus_name().starts_with("aster_yggdrasil_"))
        );
        provider
            .shutdown(std::time::Duration::from_secs(1))
            .await
            .unwrap();
    }

    #[cfg(feature = "prometheus")]
    #[tokio::test]
    async fn zero_values_false_statuses_and_repeated_events_export_predictably() {
        let provider = aster_forge_metrics::MetricsProvider::builder()
            .with_prometheus()
            .unwrap()
            .build()
            .unwrap();
        let recorder = super::create_metrics_recorder(provider.clone()).unwrap();

        // Counters accumulate across repeated events and keep distinct label sets apart.
        recorder.record_protocol_event("validate", "invalid_token");
        recorder.record_protocol_event("validate", "invalid_token");
        recorder.record_protocol_event("validate", "success");
        recorder.record_captcha_event("challenge", "failed");
        recorder.record_ban_rejection("yggdrasil.session");
        recorder.record_texture_storage_operation("s3", "put_file", "failure", 0.0);
        recorder.record_texture_storage_operation("s3", "put_file", "failure", 1.25);
        recorder.record_cache_event("texture_blob_lookup", "stale");
        recorder.record_cache_event("texture_blob_lookup", "miss");
        recorder.record_scheduled_task_run("task", "failed", 0.0);
        recorder.record_scheduled_task_run("task", "idle", 0.0);

        // Zero gauges and false statuses must still be exported with zero values.
        recorder.record_storage_consistency(0, 0, 0);
        recorder.record_texture_cleanup(0, 0, 0, 0, 0);
        recorder.set_mail_outbox_active(0);
        recorder.record_audit_writer(AuditWriterSample::default());
        recorder.record_scheduled_task_status("idle-task", ScheduledTaskHealth::Healthy, 0.0);
        recorder.role_readiness(RoleReadiness::NotReady);

        let body = provider
            .export_prometheus(std::time::Duration::from_secs(1))
            .await
            .unwrap();
        for expected in [
            "aster_yggdrasil_protocol_events_total{action=\"validate\",outcome=\"invalid_token\"} 2",
            "aster_yggdrasil_protocol_events_total{action=\"validate\",outcome=\"success\"} 1",
            "aster_yggdrasil_captcha_events_total{event=\"challenge\",status=\"failed\"} 1",
            "aster_yggdrasil_ban_rejections_total{scope=\"yggdrasil.session\"} 1",
            "aster_yggdrasil_texture_storage_operations_total{driver=\"s3\",operation=\"put_file\",status=\"failure\"} 2",
            "aster_yggdrasil_texture_storage_operation_duration_seconds_count{driver=\"s3\",operation=\"put_file\",status=\"failure\"} 2",
            "aster_yggdrasil_texture_storage_operation_duration_seconds_sum{driver=\"s3\",operation=\"put_file\",status=\"failure\"} 1.25",
            "aster_yggdrasil_cache_events_total{cache=\"texture_blob_lookup\",result=\"stale\"} 1",
            "aster_yggdrasil_cache_events_total{cache=\"texture_blob_lookup\",result=\"miss\"} 1",
            "aster_yggdrasil_scheduled_task_runs_total{outcome=\"failed\",task=\"task\"} 1",
            "aster_yggdrasil_scheduled_task_runs_total{outcome=\"idle\",task=\"task\"} 1",
            "aster_yggdrasil_storage_consistency_objects{result=\"checked\"} 0",
            "aster_yggdrasil_storage_consistency_objects{result=\"missing\"} 0",
            "aster_yggdrasil_storage_consistency_objects{result=\"hash_mismatched\"} 0",
            "aster_yggdrasil_texture_cleanup_objects{result=\"scanned\"} 0",
            "aster_yggdrasil_texture_cleanup_objects{result=\"deleted\"} 0",
            "aster_yggdrasil_texture_cleanup_objects{result=\"skipped\"} 0",
            "aster_yggdrasil_texture_cleanup_objects{result=\"failed\"} 0",
            "aster_yggdrasil_texture_cleanup_objects{result=\"preview_deleted\"} 0",
            "aster_yggdrasil_mail_outbox_active 0",
            "aster_yggdrasil_audit_writer_pending{kind=\"queued\"} 0",
            "aster_yggdrasil_audit_writer_pending{kind=\"direct\"} 0",
            "aster_yggdrasil_audit_writer_oldest_pending_age_seconds 0",
            "aster_yggdrasil_audit_writer_persisted 0",
            "aster_yggdrasil_audit_writer_refused{reason=\"full\"} 0",
            "aster_yggdrasil_audit_writer_refused{reason=\"not_running\"} 0",
            "aster_yggdrasil_audit_writer_refused{reason=\"invalid\"} 0",
            "aster_yggdrasil_audit_writer_refused{reason=\"clock\"} 0",
            "aster_yggdrasil_scheduled_task_last_run_timestamp_seconds{task=\"idle-task\"} 0",
            "aster_yggdrasil_scheduled_task_failing{task=\"idle-task\"} 0",
            "aster_runtime_ready 0",
        ] {
            assert!(
                body.lines().any(|line| line == expected),
                "missing {expected} in {body}"
            );
        }

        // Readiness flips the gauge instead of accumulating.
        recorder.role_readiness(RoleReadiness::Ready);
        let body = provider
            .export_prometheus(std::time::Duration::from_secs(1))
            .await
            .unwrap();
        assert!(body.lines().any(|line| line == "aster_runtime_ready 1"));
        assert!(!body.lines().any(|line| line == "aster_runtime_ready 0"));

        provider
            .shutdown(std::time::Duration::from_secs(1))
            .await
            .unwrap();
    }
}
