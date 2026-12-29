//! Periodic operational gauge sampling for product-owned state.
//!
//! DB pool metrics, mail outbox backlog, audit writer snapshot and scheduled-task
//! catalog status live outside Forge's per-request instruments; the maintenance
//! component samples them on a fixed interval while metrics are enabled.

use std::time::Duration;

use actix_web::web;
use tokio_util::sync::CancellationToken;

use crate::runtime::AppState;
use aster_forge_tasks::ScheduledHealth;
use aster_yggdrasil_metrics::{AuditWriterSample, ScheduledTaskHealth};

/// How often the product samples operational gauges (mail outbox backlog, audit writer
/// snapshot, scheduled task catalog status).
pub(crate) const METRICS_SAMPLE_INTERVAL: Duration = Duration::from_secs(30);

/// Periodically publishes operational gauges: mail outbox backlog, audit writer snapshot and
/// scheduled task catalog status. Does nothing when metrics are disabled.
pub(crate) async fn spawn_metrics_sampler(
    state: web::Data<AppState>,
    shutdown_token: CancellationToken,
) {
    if !state.get_ref().metrics().enabled() {
        return;
    }
    loop {
        sample_operational_metrics(state.get_ref()).await;
        tokio::select! {
            _ = shutdown_token.cancelled() => break,
            _ = tokio::time::sleep(METRICS_SAMPLE_INTERVAL) => {}
        }
    }
}

pub(crate) async fn sample_operational_metrics(state: &AppState) {
    let metrics = state.metrics();
    if !metrics.enabled() {
        return;
    }
    state.db_handles.record_pool_metrics("main");
    match state.mail_outbox_store().count_active().await {
        Ok(count) => metrics.set_mail_outbox_active(count),
        Err(error) => {
            metrics.record_sampler_failure("mail_outbox");
            tracing::warn!(error = %error, "sampling mail outbox backlog failed");
        }
    }
    let snapshot = state.audit_writer().snapshot();
    let refusals = snapshot.refusals();
    metrics.record_audit_writer(AuditWriterSample {
        queued: u64::try_from(snapshot.writer.queued).unwrap_or(u64::MAX),
        direct_pending: u64::try_from(snapshot.writer.direct_pending).unwrap_or(u64::MAX),
        oldest_pending_age_seconds: snapshot
            .writer
            .oldest_pending_age
            .map_or(0.0, |age| age.as_secs_f64()),
        persisted: snapshot.writer.persisted,
        refused_full: refusals.full,
        refused_not_running: refusals.not_running,
        refused_invalid: refusals.invalid,
        refused_clock: refusals.clock,
    });
    match state
        .scheduled_task_store()
        .statuses(&crate::config::PRODUCT_NAMESPACE)
        .await
    {
        Ok(statuses) => {
            for status in statuses {
                let health = if matches!(status.state.health, ScheduledHealth::Failing { .. }) {
                    ScheduledTaskHealth::Failing
                } else {
                    ScheduledTaskHealth::Healthy
                };
                let last_run_timestamp = status.last_run_at.map_or(0.0, |at| at.timestamp() as f64);
                metrics.record_scheduled_task_status(&status.name, health, last_run_timestamp);
            }
        }
        Err(error) => {
            metrics.record_sampler_failure("scheduled_tasks");
            tracing::warn!(error = %error, "sampling scheduled task status failed");
        }
    }
}

#[cfg(all(test, feature = "metrics"))]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use actix_web::web;
    use aster_forge_tasks::{
        ScheduledRunOutcome, ScheduledTaskCatalogEntry, ScheduledTaskKey, ScheduledTaskName,
    };

    use super::{sample_operational_metrics, spawn_metrics_sampler};
    use crate::runtime::tasks::{
        SYSTEM_HEALTH_CHECK, run_yggdrasil_storage_consistency_check,
        run_yggdrasil_texture_cleanup, scheduled_task_finished,
    };

    fn assert_series(body: &str, selector: &str, value: &str) {
        let selector = selector.strip_suffix('}').unwrap_or(selector);
        let prefixes = if selector.contains('{') {
            [format!("{selector},"), format!("{selector}}}")]
        } else {
            [format!("{selector}{{"), format!("{selector} ")]
        };
        let suffixes = [format!("}} {value}"), format!(" {value}")];
        assert!(
            body.lines().any(|line| {
                prefixes.iter().any(|prefix| line.starts_with(prefix))
                    && suffixes.iter().any(|suffix| line.ends_with(suffix))
            }),
            "missing {selector} = {value} in {body}"
        );
    }

    async fn metrics_state() -> (
        crate::runtime::AppState,
        aster_yggdrasil_metrics::SharedMetricsRecorder,
    ) {
        let dir = aster_forge_test::temp::TestTempDir::new("metrics-sampler");
        let mut config = crate::config::Config::default();
        config.observability.prometheus.enabled = true;
        config.texture_storage.local_root =
            dir.path().join("storage").to_string_lossy().into_owned();
        std::fs::create_dir_all(&config.texture_storage.local_root).unwrap();
        let config = Arc::new(config);
        let recorder = crate::runtime::metrics::create_metrics_recorder(
            &config.observability,
            "sampler-test",
            "all",
        )
        .unwrap();
        let database =
            crate::runtime::test_support::connect_in_memory_with_metrics(&recorder).await;
        let state = crate::runtime::test_support::setup_state_with_metrics(
            database,
            config,
            recorder.clone(),
        )
        .await;
        (state, recorder)
    }

    async fn record_status(
        state: &crate::runtime::AppState,
        name: &'static str,
        outcome: ScheduledRunOutcome,
    ) {
        let key = ScheduledTaskKey::new(
            crate::config::PRODUCT_NAMESPACE,
            ScheduledTaskName::new(name),
        );
        let written = state
            .scheduled_task_store()
            .record_run(
                ScheduledTaskCatalogEntry {
                    key: &key,
                    display_name: "metrics probe",
                },
                outcome,
            )
            .await
            .unwrap();
        assert!(matches!(written, aster_forge_runtime::FencedWrite::Applied));
    }

    #[tokio::test]
    async fn sampler_publishes_backlog_audit_and_scheduled_status_gauges() {
        let (state, recorder) = metrics_state().await;
        record_status(
            &state,
            "probe-ok",
            ScheduledRunOutcome::Worked {
                summary: "probe worked".to_string(),
            },
        )
        .await;
        record_status(
            &state,
            "probe-fail",
            ScheduledRunOutcome::Failed {
                code: "probe_failed",
                text: "probe failed".to_string(),
            },
        )
        .await;

        sample_operational_metrics(&state).await;

        let body = recorder
            .forge_recorder()
            .provider()
            .unwrap()
            .export_prometheus(Duration::from_secs(1))
            .await
            .unwrap();
        for (selector, value) in [
            ("aster_yggdrasil_mail_outbox_active", "0"),
            ("aster_yggdrasil_audit_writer_pending{kind=\"queued\"}", "0"),
            ("aster_yggdrasil_audit_writer_pending{kind=\"direct\"}", "0"),
            ("aster_yggdrasil_audit_writer_persisted", "0"),
            ("aster_yggdrasil_audit_writer_refused{reason=\"full\"}", "0"),
            (
                "aster_yggdrasil_audit_writer_refused{reason=\"not_running\"}",
                "0",
            ),
            (
                "aster_yggdrasil_audit_writer_refused{reason=\"invalid\"}",
                "0",
            ),
            (
                "aster_yggdrasil_audit_writer_refused{reason=\"clock\"}",
                "0",
            ),
            (
                "aster_yggdrasil_scheduled_task_failing{task=\"probe-ok\"}",
                "0",
            ),
            (
                "aster_yggdrasil_scheduled_task_failing{task=\"probe-fail\"}",
                "1",
            ),
        ] {
            assert_series(&body, selector, value);
        }
        for task in ["probe-ok", "probe-fail"] {
            let selector = format!(
                "aster_yggdrasil_scheduled_task_last_run_timestamp_seconds{{task=\"{task}\"}}"
            );
            let prefix = selector.strip_suffix('}').unwrap_or(&selector);
            let line = body
                .lines()
                .find(|line| line.starts_with(prefix))
                .unwrap_or_else(|| panic!("missing {selector} in {body}"));
            let timestamp: f64 = line
                .split_whitespace()
                .last()
                .unwrap()
                .parse()
                .expect("the timestamp sample parses");
            assert!(timestamp > 0.0, "unexpected timestamp for {task}: {line}");
        }
        assert!(
            body.lines()
                .any(|line| line.starts_with("db_client_connection_count{")),
            "DB pool gauges must be sampled: {body}"
        );
        assert!(
            body.lines()
                .any(|line| line.starts_with("db_client_connection_max{")),
            "DB pool max gauge must be sampled: {body}"
        );
    }

    #[tokio::test]
    async fn scheduled_runs_record_labels_duration_and_consistency_gauges() {
        let (state, recorder) = metrics_state().await;
        let data = web::Data::new(state);

        assert!(matches!(
            run_yggdrasil_storage_consistency_check(data.clone()).await,
            ScheduledRunOutcome::Idle
        ));
        assert!(matches!(
            run_yggdrasil_texture_cleanup(data).await,
            ScheduledRunOutcome::Idle
        ));

        let task = ScheduledTaskName::new("outcome-probe");
        let started = std::time::Instant::now();
        for outcome in [
            ScheduledRunOutcome::Idle,
            ScheduledRunOutcome::Worked {
                summary: "worked".to_string(),
            },
            ScheduledRunOutcome::Degraded {
                code: "probe_degraded",
                text: "degraded".to_string(),
            },
            ScheduledRunOutcome::Failed {
                code: "probe_failed",
                text: "failed".to_string(),
            },
        ] {
            scheduled_task_finished(&recorder, &task, started, outcome);
        }

        let body = recorder
            .forge_recorder()
            .provider()
            .unwrap()
            .export_prometheus(Duration::from_secs(1))
            .await
            .unwrap();
        for outcome in ["idle", "worked", "degraded", "failed"] {
            assert_series(
                &body,
                &format!(
                    "aster_yggdrasil_scheduled_task_runs_total{{outcome=\"{outcome}\",task=\"outcome-probe\"}}"
                ),
                "1",
            );
            assert_series(
                &body,
                &format!(
                    "aster_yggdrasil_scheduled_task_duration_seconds_count{{outcome=\"{outcome}\",task=\"outcome-probe\"}}"
                ),
                "1",
            );
        }
        for (selector, value) in [
            (
                "aster_yggdrasil_scheduled_task_runs_total{outcome=\"idle\",task=\"yggdrasil-storage-consistency-check\"}",
                "1",
            ),
            (
                "aster_yggdrasil_scheduled_task_runs_total{outcome=\"idle\",task=\"yggdrasil-texture-cleanup\"}",
                "1",
            ),
            (
                "aster_yggdrasil_storage_consistency_objects{result=\"checked\"}",
                "0",
            ),
            (
                "aster_yggdrasil_storage_consistency_objects{result=\"missing\"}",
                "0",
            ),
            (
                "aster_yggdrasil_storage_consistency_objects{result=\"hash_mismatched\"}",
                "0",
            ),
            (
                "aster_yggdrasil_texture_cleanup_objects{result=\"scanned\"}",
                "0",
            ),
            (
                "aster_yggdrasil_texture_cleanup_objects{result=\"deleted\"}",
                "0",
            ),
            (
                "aster_yggdrasil_texture_cleanup_objects{result=\"skipped\"}",
                "0",
            ),
            (
                "aster_yggdrasil_texture_cleanup_objects{result=\"failed\"}",
                "0",
            ),
            (
                "aster_yggdrasil_texture_cleanup_objects{result=\"preview_deleted\"}",
                "0",
            ),
        ] {
            assert_series(&body, selector, value);
        }
        assert!(
            !body.contains(&format!("task=\"{}\"", SYSTEM_HEALTH_CHECK.as_str())),
            "unrun health tasks must not appear in the catalog gauges: {body}"
        );
    }

    #[tokio::test]
    async fn disabled_sampler_returns_immediately_and_enabled_sampler_samples_before_stop() {
        let state = web::Data::new(crate::runtime::test_support::setup_state().await);
        let token = tokio_util::sync::CancellationToken::new();
        tokio::time::timeout(Duration::from_secs(1), spawn_metrics_sampler(state, token))
            .await
            .expect("a disabled sampler returns without waiting for shutdown");

        let (state, recorder) = metrics_state().await;
        let token = tokio_util::sync::CancellationToken::new();
        token.cancel();
        tokio::time::timeout(
            Duration::from_secs(2),
            spawn_metrics_sampler(web::Data::new(state), token),
        )
        .await
        .expect("a cancelled sampler finishes after one sample");
        let body = recorder
            .forge_recorder()
            .provider()
            .unwrap()
            .export_prometheus(Duration::from_secs(1))
            .await
            .unwrap();
        assert_series(&body, "aster_yggdrasil_mail_outbox_active", "0");
    }

    #[tokio::test]
    async fn sampler_counts_failed_stages_and_keeps_sampling_the_rest() {
        let (state, recorder) = metrics_state().await;
        for table in ["aster_forge_mail_outbox", "aster_forge_scheduled_tasks"] {
            let sql = format!("ALTER TABLE {table} RENAME TO {table}_gone");
            let statement = sea_orm::Statement::from_string(sea_orm::DbBackend::Sqlite, sql);
            sea_orm::ConnectionTrait::execute_raw(state.writer_db(), statement)
                .await
                .expect("the probe table should be renamed away");
        }

        sample_operational_metrics(&state).await;
        sample_operational_metrics(&state).await;

        let body = recorder
            .forge_recorder()
            .provider()
            .unwrap()
            .export_prometheus(Duration::from_secs(1))
            .await
            .unwrap();
        assert_series(
            &body,
            "aster_yggdrasil_sampler_failures_total{stage=\"mail_outbox\"}",
            "2",
        );
        assert_series(
            &body,
            "aster_yggdrasil_sampler_failures_total{stage=\"scheduled_tasks\"}",
            "2",
        );
        // The audit snapshot still publishes when the DB-backed stages fail.
        assert_series(&body, "aster_yggdrasil_audit_writer_persisted", "0");
        assert!(
            !body
                .lines()
                .any(|line| line.starts_with("aster_yggdrasil_mail_outbox_active")),
            "stale outbox gauge must not be fabricated: {body}"
        );
    }
}
