//! Runtime background task management.

use std::future::Future;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use actix_web::web;
use tokio_util::sync::CancellationToken;

use crate::components::{SCHEDULED_TASKS_COMPONENT, TASK_CONSUMERS_COMPONENT};
use crate::config::RuntimeConfig;
use crate::config::definitions::Product;
use crate::errors::Result;
use crate::runtime::{AccountRuntimeState as _, AppState, SharedRuntimeState};
use crate::services::ops::task::{FALLBACK, TexturePreview};
use aster_forge_metrics::TaskQueueMetrics;
use aster_forge_runtime::{HealthStatus, SystemHealthReport};
use aster_forge_tasks::{
    BackgroundTaskComponent, BackgroundTasks, LaneLimits, LeaseTtl, PollIntervals,
    ScheduledRunOutcome, ScheduledRuntimeTaskGroup, ScheduledTask, ScheduledTaskName,
    TaskConsumers, TaskLaneName, TaskLaneSettings, TaskRunConfig, UpkeepSettings,
};
use aster_forge_utils::reverse_dns::ReverseDns;
use aster_yggdrasil_metrics::SharedMetricsRecorder;

/// The product's scheduled maintenance tasks, by their catalog names (the names the pre-adoption
/// `system_runtime` tasks had, so the imported schedule carries on).
pub(crate) const SYSTEM_HEALTH_CHECK: ScheduledTaskName =
    ScheduledTaskName::new("system-health-check");
/// See [`SYSTEM_HEALTH_CHECK`].
pub(crate) const YGGDRASIL_STORAGE_CONSISTENCY_CHECK: ScheduledTaskName =
    ScheduledTaskName::new("yggdrasil-storage-consistency-check");
/// See [`SYSTEM_HEALTH_CHECK`].
pub(crate) const YGGDRASIL_TEXTURE_CLEANUP: ScheduledTaskName =
    ScheduledTaskName::new("yggdrasil-texture-cleanup");

const MAINTENANCE_CLEANUP_JITTER_CAP: Duration = Duration::from_secs(30);
/// The lease the leased scheduled maintenance group runs under: one holder in the cluster.
const BACKGROUND_TASK_RUNTIME_LEASE_ID: ReverseDns =
    ReverseDns::new("com.astercosm.yggdrasil.background-tasks");
const BACKGROUND_TASK_RUNTIME_LEASE_TTL: Duration = Duration::from_secs(30);
const BACKGROUND_TASK_RUNTIME_LEASE_RENEW_INTERVAL: Duration = Duration::from_secs(10);
const BACKGROUND_TASK_RUNTIME_LEASE_STANDBY_RETRY_INTERVAL: Duration = Duration::from_secs(5);
const SCHEDULED_TASK_CLAIM_TTL: Duration = Duration::from_secs(120);
/// The lease a queue consumer's claim takes, and how often a running task renews it.
const TASK_LEASE_TTL: LeaseTtl = LeaseTtl::secs::<60>();
const TASK_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(10);

/// Creates the process-owned maintenance component (metrics updates, runtime
/// config reload). Every serve role runs it because both API and worker
/// processes depend on fresh runtime configuration and system metrics.
pub fn maintenance_component(state: web::Data<AppState>) -> BackgroundTaskComponent {
    BackgroundTaskComponent::new(aster_forge_tasks::BACKGROUND_TASKS_COMPONENT)
        .spawn(move |stop| spawn_maintenance_tasks(state, stop))
}

/// Creates the per-instance consumers of the product's task queue, one per lane. Every
/// consuming role instance runs them in parallel; Forge's claim keeps each lane within its
/// cluster quota. API-only processes leave tasks queued for workers.
///
/// # Errors
/// Returns the task error for a wiring mistake (a lane without a handler, a kind added twice, a
/// heartbeat too slow for the lease): refuse to start.
pub fn task_consumers_component(state: web::Data<AppState>) -> Result<BackgroundTaskComponent> {
    Ok(task_consumers(state.get_ref())
        .component(BackgroundTaskComponent::new(TASK_CONSUMERS_COMPONENT))?)
}

/// The queue's consumers: every lane with its handlers (the texture previews on the fallback
/// lane, Forge's account purge on the maintenance lane). Tests run them with `run_due`; the
/// integration tests reach it through the `test-support` feature.
pub fn task_consumers(state: &AppState) -> TaskConsumers {
    let run = TaskRunConfig {
        lease_ttl: TASK_LEASE_TTL,
        heartbeat: TASK_HEARTBEAT_INTERVAL,
        temp_root: state.config.server.temp_dir.clone().into(),
        shutdown: state.config.worker.consumer_config(),
    };
    state
        .task_queue()
        .consumers(run, LaneSettings(Arc::clone(state.runtime_config())))
        .lane(FALLBACK)
        .lane(TaskLaneName::MAINTENANCE)
        .handler(TexturePreview::new(state.clone()))
        // Forge's account purge, queued by a deletion and by the upkeep's reconcile.
        .handler(state.accounts().flows().account_purge())
        .metrics(Arc::new(TaskQueueMetrics::new(
            state.metrics().forge_recorder(),
        )))
}

/// The lanes' live limits and poll intervals, read from the runtime configuration before each
/// claim: every lane runs at most `background_task_max_concurrency` tasks in this process and
/// as many in the cluster, the quota earlier releases' claim checked under the setting's row
/// lock.
struct LaneSettings(Arc<RuntimeConfig>);

impl TaskLaneSettings for LaneSettings {
    fn limits(&self, _lane: TaskLaneName) -> LaneLimits {
        let limit =
            u32::try_from(self.0.operations().background_task_max_concurrency).unwrap_or(u32::MAX);
        LaneLimits {
            local: limit,
            cluster: NonZeroU32::new(limit),
        }
    }

    fn poll(&self) -> PollIntervals {
        let operations = self.0.operations();
        PollIntervals {
            interval: Duration::from_secs(operations.background_task_dispatch_interval_secs),
            idle_max: Duration::from_secs(
                operations.background_task_dispatch_idle_max_interval_secs,
            ),
        }
    }
}

/// Creates the leased scheduled maintenance component and returns it with its status, for the
/// role's health. Only the runtime-lease holder (this process's runtime id as the owner)
/// executes the maintenance tasks; standbys retry until the lease is handed over.
///
/// # Errors
/// Refuses startup if Forge rejects the scheduled claim lifetime.
pub fn scheduled_tasks_component(
    state: web::Data<AppState>,
) -> Result<(
    BackgroundTaskComponent,
    aster_forge_tasks::TaskRuntimeStatus,
)> {
    let shutdown_grace = shutdown_grace(state.get_ref());
    let lease = aster_forge_runtime::RuntimeLeaseConfig::new(
        BACKGROUND_TASK_RUNTIME_LEASE_ID,
        state.config_sync().runtime_id().clone(),
    )
    .ttl(BACKGROUND_TASK_RUNTIME_LEASE_TTL)
    .renew_interval(BACKGROUND_TASK_RUNTIME_LEASE_RENEW_INTERVAL)
    .standby_retry_interval(BACKGROUND_TASK_RUNTIME_LEASE_STANDBY_RETRY_INTERVAL);
    let scheduler = aster_forge_tasks::LeasedScheduledRuntimeConfig::new(
        crate::config::PRODUCT_NAMESPACE,
        lease,
        state.runtime_lease_store().clone(),
        state.scheduled_task_store().clone(),
    )
    .claim_ttl(SCHEDULED_TASK_CLAIM_TTL)?;
    let upkeep = upkeep_settings(state.get_ref());
    let status = scheduler.status();
    let component = BackgroundTaskComponent::new(SCHEDULED_TASKS_COMPONENT).spawn(move |stop| {
        tracing::info!(
            shutdown_grace_secs = shutdown_grace.as_secs(),
            "starting leased scheduled runtime tasks"
        );
        let mut tasks = BackgroundTasks::with_shutdown_token_and_grace(stop, shutdown_grace);
        let shutdown_token = tasks.shutdown_token();
        tasks.push(async move {
            scheduler
                .run(shutdown_token, move |group| {
                    register_scheduled_tasks(group, &state, &upkeep);
                })
                .await;
        });
        tasks
    });
    Ok((component, status))
}

/// Forge domains' upkeep reads its interval and retentions from the live configuration on every
/// run (#786).
fn upkeep_settings(state: &AppState) -> UpkeepSettings<Product> {
    UpkeepSettings::new(
        state.runtime_config().values().clone(),
        &crate::config::operations::MAINTENANCE_CLEANUP_INTERVAL_SECS,
    )
}

/// The scheduled tasks the lease holder runs: the product's maintenance and Forge's upkeep of
/// the audit log, the mail outbox, the accounts, the external sign-in and the task queue.
fn register_scheduled_tasks(
    group: &mut ScheduledRuntimeTaskGroup<'_>,
    state: &web::Data<AppState>,
    upkeep: &UpkeepSettings<Product>,
) {
    let jitter = Some(MAINTENANCE_CLEANUP_JITTER_CAP);
    group.register(maintenance(
        state,
        SYSTEM_HEALTH_CHECK,
        "System health check",
        None,
        run_system_health_check,
    ));
    group.register(maintenance(
        state,
        YGGDRASIL_STORAGE_CONSISTENCY_CHECK,
        "Yggdrasil storage consistency check",
        jitter,
        run_yggdrasil_storage_consistency_check,
    ));
    group.register(maintenance(
        state,
        YGGDRASIL_TEXTURE_CLEANUP,
        "Yggdrasil texture cleanup",
        jitter,
        run_yggdrasil_texture_cleanup,
    ));
    group.register(
        state
            .audit_store()
            .upkeep(upkeep, &crate::config::audit::AUDIT_LOG_RETENTION_DAYS),
    );
    group.register(state.mail_outbox_store().upkeep(
        upkeep,
        &crate::config::operations::MAIL_OUTBOX_RETENTION_DAYS,
    ));
    // Ended sessions and pending sign-ins, expired verification links, free allowance slots and
    // expired unactivated registrations (#786): it replaces the auth-session,
    // contact-verification-token and unactivated-account cleanups, whose catalog entries simply
    // stop running.
    group.register(
        state
            .accounts()
            .flows()
            .upkeep(state.accounts().sessions(), upkeep),
    );
    // Expired external sign-in flows (#786): it replaces the external-auth-flow cleanup, whose
    // catalog entry simply stops running.
    group.register(state.accounts().external_stores().upkeep(upkeep));
    group.register(state.task_queue().upkeep(
        group.events(),
        upkeep,
        &crate::config::operations::TASK_RETENTION_DAYS,
    ));
}

/// How long a background group may take to stop: the consumers' drain and cancellation
/// budgets plus five seconds.
fn shutdown_grace(state: &AppState) -> Duration {
    let budget = state.config.worker.consumer_config();
    budget
        .drain_timeout
        .saturating_add(budget.cancellation_timeout)
        .saturating_add(Duration::from_secs(5))
}

fn spawn_maintenance_tasks(
    state: web::Data<AppState>,
    shutdown_token: CancellationToken,
) -> BackgroundTasks {
    let shutdown_grace = shutdown_grace(state.get_ref());
    tracing::info!(
        shutdown_grace_secs = shutdown_grace.as_secs(),
        "starting process maintenance tasks"
    );
    let mut tasks = build_background_tasks_base(state.metrics(), shutdown_token, shutdown_grace);
    let shutdown_token = tasks.shutdown_token();

    if state.get_ref().config_sync().enabled() {
        tasks.push(spawn_config_reload_subscription(
            shutdown_token.clone(),
            state.clone(),
        ));
    }
    tasks.push(super::metrics_sampler::spawn_metrics_sampler(
        state,
        shutdown_token,
    ));

    tasks
}

fn spawn_config_reload_subscription(
    shutdown_token: CancellationToken,
    state: web::Data<AppState>,
) -> impl Future<Output = ()> + Send + 'static {
    let settings = state.config_sync().clone();
    let state = state.into_inner();
    async move {
        if let Err(error) = crate::services::ops::config::runtime::run_config_reload_subscription(
            state,
            settings,
            shutdown_token,
        )
        .await
        {
            tracing::warn!(
                error = %error,
                "runtime config reload subscription stopped"
            );
        }
    }
}

fn scheduled_task_started(task: &ScheduledTaskName) -> std::time::Instant {
    tracing::debug!(task = task.as_str(), "scheduled task started");
    std::time::Instant::now()
}

const fn scheduled_outcome_label(outcome: &ScheduledRunOutcome) -> &'static str {
    match outcome {
        ScheduledRunOutcome::Idle => "idle",
        ScheduledRunOutcome::Worked { .. } => "worked",
        ScheduledRunOutcome::Degraded { .. } => "degraded",
        ScheduledRunOutcome::Failed { .. } => "failed",
    }
}

pub(crate) fn scheduled_task_finished(
    metrics: &SharedMetricsRecorder,
    task: &ScheduledTaskName,
    started: std::time::Instant,
    outcome: ScheduledRunOutcome,
) -> ScheduledRunOutcome {
    let elapsed = started.elapsed();
    let duration_ms = aster_forge_utils::numbers::duration_to_u64_millis_saturating(elapsed);
    metrics.record_scheduled_task_run(
        task.as_str(),
        scheduled_outcome_label(&outcome),
        elapsed.as_secs_f64(),
    );
    match &outcome {
        ScheduledRunOutcome::Failed { code, .. } => tracing::warn!(
            task = task.as_str(),
            outcome = "failed",
            code,
            duration_ms,
            "scheduled task failed"
        ),
        ScheduledRunOutcome::Degraded { code, .. } => tracing::warn!(
            task = task.as_str(),
            outcome = "degraded",
            code,
            duration_ms,
            "scheduled task degraded"
        ),
        ScheduledRunOutcome::Worked { .. } => tracing::debug!(
            task = task.as_str(),
            outcome = "worked",
            duration_ms,
            "scheduled task completed"
        ),
        ScheduledRunOutcome::Idle => tracing::debug!(
            task = task.as_str(),
            outcome = "idle",
            duration_ms,
            "scheduled task completed"
        ),
    }
    outcome
}

pub(crate) async fn run_system_health_check(state: web::Data<AppState>) -> ScheduledRunOutcome {
    let started = scheduled_task_started(&SYSTEM_HEALTH_CHECK);
    let report = crate::services::ops::health::run_system_health_checks(state.get_ref()).await;
    scheduled_task_finished(
        state.get_ref().metrics(),
        &SYSTEM_HEALTH_CHECK,
        started,
        system_health_outcome(&report),
    )
}

/// The system health check's run: idle when healthy, a degraded run when degraded, a failed one
/// when unhealthy; the text names each component that is not healthy.
fn system_health_outcome(report: &SystemHealthReport) -> ScheduledRunOutcome {
    let text = report.issue_details();
    match report.status() {
        HealthStatus::Healthy => ScheduledRunOutcome::Idle,
        HealthStatus::Degraded => ScheduledRunOutcome::Degraded {
            code: "system_health",
            text,
        },
        HealthStatus::Unhealthy => ScheduledRunOutcome::Failed {
            code: "system_health",
            text,
        },
    }
}

pub(crate) async fn run_yggdrasil_storage_consistency_check(
    state: web::Data<AppState>,
) -> ScheduledRunOutcome {
    let started = scheduled_task_started(&YGGDRASIL_STORAGE_CONSISTENCY_CHECK);
    let check = crate::services::texture::check_texture_storage_consistency(state.get_ref()).await;
    if let Ok(report) = &check {
        state.get_ref().metrics().record_storage_consistency(
            report.checked,
            report.missing,
            report.hash_mismatched,
        );
    }
    let outcome = match check {
        Ok(report) if report.missing > 0 || report.hash_mismatched > 0 => {
            let summary = yggdrasil_storage_consistency_failure_summary(&report);
            tracing::warn!(
                checked = report.checked,
                missing = report.missing,
                hash_mismatched = report.hash_mismatched,
                issues = %summary,
                "Yggdrasil object storage consistency issues found"
            );
            ScheduledRunOutcome::Failed {
                code: "storage_consistency_check",
                text: summary,
            }
        }
        Ok(report) if report.checked > 0 => ScheduledRunOutcome::Worked {
            summary: format!("checked {} object storage records", report.checked),
        },
        Ok(_) => ScheduledRunOutcome::Idle,
        Err(error) => ScheduledRunOutcome::Failed {
            code: "storage_consistency_check",
            text: error.to_string(),
        },
    };
    scheduled_task_finished(
        state.get_ref().metrics(),
        &YGGDRASIL_STORAGE_CONSISTENCY_CHECK,
        started,
        outcome,
    )
}

fn yggdrasil_storage_consistency_failure_summary(
    report: &crate::services::texture::TextureStoreConsistencyReport,
) -> String {
    const MAX_ISSUES_IN_SUMMARY: usize = 5;

    let mut summary = format!(
        "checked {}, missing {}, hash/key mismatched {} texture blobs",
        report.checked, report.missing, report.hash_mismatched
    );

    if report.issues.is_empty() {
        return summary;
    }

    let issue_details = report
        .issues
        .iter()
        .take(MAX_ISSUES_IN_SUMMARY)
        .map(|issue| {
            let kind = match issue.kind {
                crate::services::texture::TextureStoreConsistencyIssueKind::MissingObject => {
                    "missing object"
                }
                crate::services::texture::TextureStoreConsistencyIssueKind::HashMismatch => {
                    "hash/key mismatch"
                }
            };
            format!(
                "{kind}: texture #{}, key {}, expected hash {}",
                issue.texture_id, issue.storage_key, issue.hash
            )
        })
        .collect::<Vec<_>>()
        .join("; ");

    summary.push_str(": ");
    summary.push_str(&issue_details);

    let remaining = report.issues.len().saturating_sub(MAX_ISSUES_IN_SUMMARY);
    if remaining > 0 {
        summary.push_str(&format!("; and {remaining} more"));
    }

    summary
}

pub(crate) async fn run_yggdrasil_texture_cleanup(
    state: web::Data<AppState>,
) -> ScheduledRunOutcome {
    let started = scheduled_task_started(&YGGDRASIL_TEXTURE_CLEANUP);
    let registration = match crate::services::texture::register_bound_textures_in_wardrobe(
        state.get_ref(),
    )
    .await
    {
        Ok(result) => result,
        Err(error) => {
            let outcome = ScheduledRunOutcome::Failed {
                code: "texture_cleanup",
                text: error.protocol_message(),
            };
            return scheduled_task_finished(
                state.get_ref().metrics(),
                &YGGDRASIL_TEXTURE_CLEANUP,
                started,
                outcome,
            );
        }
    };

    let cleanup = crate::services::texture::cleanup_orphan_texture_blobs(state.get_ref()).await;
    if let Ok(result) = &cleanup {
        state.get_ref().metrics().record_texture_cleanup(
            result.scanned,
            result.deleted,
            result.skipped,
            result.failed,
            result.preview_deleted,
        );
    }
    let outcome = match cleanup {
        Ok(result) if result.failed > 0 => {
            // The sweep finished every other object; the failed ones stay
            // claimed or untracked and are retried by the next run.
            tracing::warn!(
                scanned = result.scanned,
                deleted = result.deleted,
                skipped = result.skipped,
                failed = result.failed,
                preview_deleted = result.preview_deleted,
                "Yggdrasil texture blob cleanup finished with failures"
            );
            ScheduledRunOutcome::Failed {
                code: "texture_cleanup",
                text: format!(
                    "registered {} bound textures, rebound {}, removed {} duplicates; scanned {}, deleted {}, skipped {}, failed {} texture blobs, removed {} orphaned previews",
                    registration.converted_textures,
                    registration.rebound_bindings,
                    registration.removed_duplicate_textures,
                    result.scanned,
                    result.deleted,
                    result.skipped,
                    result.failed,
                    result.preview_deleted
                ),
            }
        }
        Ok(result)
            if registration.converted_textures > 0
                || registration.rebound_bindings > 0
                || registration.removed_duplicate_textures > 0
                || result.deleted > 0
                || result.preview_deleted > 0 =>
        {
            tracing::info!(
                scanned_bindings = registration.scanned_bindings,
                converted_textures = registration.converted_textures,
                rebound_bindings = registration.rebound_bindings,
                removed_duplicate_textures = registration.removed_duplicate_textures,
                scanned = result.scanned,
                deleted = result.deleted,
                skipped = result.skipped,
                preview_deleted = result.preview_deleted,
                "cleaned up orphan Yggdrasil texture blobs"
            );
            ScheduledRunOutcome::Worked {
                summary: format!(
                    "registered {} bound textures, rebound {}, removed {} duplicates; scanned {}, deleted {}, skipped {} texture blobs, removed {} orphaned previews",
                    registration.converted_textures,
                    registration.rebound_bindings,
                    registration.removed_duplicate_textures,
                    result.scanned,
                    result.deleted,
                    result.skipped,
                    result.preview_deleted
                ),
            }
        }
        Ok(_) => ScheduledRunOutcome::Idle,
        Err(error) => ScheduledRunOutcome::Failed {
            code: "texture_cleanup",
            text: error.to_string(),
        },
    };
    scheduled_task_finished(
        state.get_ref().metrics(),
        &YGGDRASIL_TEXTURE_CLEANUP,
        started,
        outcome,
    )
}

fn build_background_tasks_base(
    metrics: &SharedMetricsRecorder,
    shutdown_token: CancellationToken,
    shutdown_grace: Duration,
) -> BackgroundTasks {
    // Forge registers this component's shutdown phase without a timeout, so the
    // product-configurable budget is the join grace: drain plus cancellation,
    // plus a small margin for the abort path, before remaining workers stop.
    let mut tasks =
        BackgroundTasks::with_shutdown_token(shutdown_token).with_shutdown_grace(shutdown_grace);
    if let Some(task) = metrics.system_metrics_updater_task(tasks.shutdown_token()) {
        tasks.push(task);
    }
    tasks
}

fn maintenance_cleanup_interval(state: &impl SharedRuntimeState) -> Duration {
    Duration::from_secs(
        state
            .runtime_config()
            .operations()
            .maintenance_cleanup_interval_secs,
    )
}

/// One of the product's maintenance tasks: it runs every maintenance interval (read after each
/// run), with `jitter_cap`.
fn maintenance<Fut>(
    state: &web::Data<AppState>,
    name: ScheduledTaskName,
    display_name: &'static str,
    jitter_cap: Option<Duration>,
    body: fn(web::Data<AppState>) -> Fut,
) -> ScheduledTask<
    impl Fn() -> Duration + Send + Sync + 'static,
    impl Fn() -> Fut + Send + Sync + 'static,
>
where
    Fut: Future<Output = ScheduledRunOutcome> + Send + 'static,
{
    let interval_state = state.clone();
    let run_state = state.clone();
    ScheduledTask {
        name,
        display_name,
        interval: move || maintenance_cleanup_interval(interval_state.get_ref()),
        jitter_cap,
        run: move || body(run_state.clone()),
    }
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]
mod tests {
    use super::*;
    use crate::services::texture::{
        TextureStoreConsistencyIssue, TextureStoreConsistencyIssueKind,
        TextureStoreConsistencyReport,
    };
    use aster_forge_runtime::{HealthComponentReport, SystemHealthReport};

    /// The scheduled outcome counts swept orphan previews and names them in
    /// the summary (review 2026-12-20 m8).
    #[tokio::test]
    async fn texture_cleanup_reports_swept_previews_in_its_outcome() {
        let root = std::env::temp_dir().join(format!(
            "asteryggdrasil-tasks-cleanup-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(root.join("storage")).expect("the storage root should create");
        let mut config = crate::config::Config::default();
        config.texture_storage.local_root = root.join("storage").to_string_lossy().into_owned();
        let state = web::Data::new(
            crate::runtime::test_support::setup_state_with_config(
                crate::runtime::test_support::connect_in_memory().await,
                Arc::new(config),
            )
            .await,
        );

        let dead_hash = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
        let preview_key = format!("texture-previews/{dead_hash}/skin3d-default-1234.png");
        let source = std::env::temp_dir().join(format!(
            "asteryggdrasil-tasks-preview-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&source, b"preview bytes").expect("the preview source should write");
        state
            .texture_storage()
            .put_file(&preview_key, &source)
            .await
            .expect("the preview object should be planted");
        drop(std::fs::remove_file(&source));

        let outcome = run_yggdrasil_texture_cleanup(state).await;

        match outcome {
            ScheduledRunOutcome::Worked { summary } => {
                assert!(
                    summary.contains("removed 1 orphaned previews"),
                    "unexpected summary: {summary}"
                );
            }
            other @ (ScheduledRunOutcome::Idle
            | ScheduledRunOutcome::Degraded { .. }
            | ScheduledRunOutcome::Failed { .. }) => {
                panic!("expected a Worked outcome, got {other:?}")
            }
        }

        if let Err(error) = tokio::fs::remove_dir_all(root).await {
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        }
    }

    #[tokio::test]
    async fn queue_and_scheduled_components_register_as_separate_task_groups() {
        let state = web::Data::new(crate::runtime::test_support::setup_state().await);
        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();
        registry.register_bundle(
            task_consumers_component(state.clone()).expect("the consumer component should build"),
        );
        let (scheduled, _) = scheduled_tasks_component(state).expect("valid scheduled claim TTL");
        registry.register_bundle(scheduled);

        let queue = registry
            .descriptor(TASK_CONSUMERS_COMPONENT)
            .expect("queue consumer component should be registered");
        assert_eq!(queue.kind, aster_forge_runtime::RuntimeComponentKind::Tasks);
        assert_eq!(queue.shutdown.len(), 1);
        assert_eq!(
            queue.shutdown[0].phase_name,
            aster_forge_tasks::BACKGROUND_TASKS_SHUTDOWN_PHASE
        );

        let scheduled = registry
            .descriptor(SCHEDULED_TASKS_COMPONENT)
            .expect("scheduled component should be registered");
        assert_eq!(
            scheduled.kind,
            aster_forge_runtime::RuntimeComponentKind::Tasks
        );
        assert_ne!(
            TASK_CONSUMERS_COMPONENT, SCHEDULED_TASKS_COMPONENT,
            "the two groups must stay independently addressable"
        );
    }

    /// The lease holder's group registers the task queue's upkeep next to the product's
    /// maintenance: its catalog row appears once the group starts.
    #[tokio::test]
    async fn the_scheduled_group_registers_the_task_queue_upkeep() {
        let state = web::Data::new(crate::runtime::test_support::setup_state().await);
        let lease = aster_forge_runtime::RuntimeLeaseConfig::new(
            BACKGROUND_TASK_RUNTIME_LEASE_ID,
            state.config_sync().runtime_id().clone(),
        );
        let scheduler = aster_forge_tasks::LeasedScheduledRuntimeConfig::new(
            crate::config::PRODUCT_NAMESPACE,
            lease,
            state.runtime_lease_store().clone(),
            state.scheduled_task_store().clone(),
        );
        let upkeep = upkeep_settings(state.get_ref());
        let stop = CancellationToken::new();
        let run = tokio::spawn({
            let (state, stop) = (state.clone(), stop.clone());
            async move {
                scheduler
                    .run(stop, move |group| {
                        register_scheduled_tasks(group, &state, &upkeep);
                    })
                    .await;
            }
        });

        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let names: Vec<String> = state
                    .scheduled_task_store()
                    .statuses(&crate::config::PRODUCT_NAMESPACE)
                    .await
                    .expect("the catalog should read")
                    .into_iter()
                    .map(|status| status.name)
                    .collect();
                if names
                    .iter()
                    .any(|name| name == "com.astercosm.forge.tasks.upkeep")
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the group should register the task queue's upkeep");

        stop.cancel();
        run.await.expect("the group should stop");
    }

    /// The scheduled-task wrapper emits start and classified finish events.
    #[test]
    fn scheduled_task_events_classify_completion_and_failure() {
        use aster_forge_logging::Level;
        use aster_forge_logging::test_support::CapturedLogs;

        let task = ScheduledTaskName::new("probe-task");
        let logs = CapturedLogs::new();
        logs.capture(|| {
            let started = scheduled_task_started(&task);
            scheduled_task_finished(
                &aster_yggdrasil_metrics::NoopMetrics::arc(),
                &task,
                started,
                ScheduledRunOutcome::Idle,
            );
        });
        let events = logs.events();
        assert_eq!(events[0].message, "scheduled task started");
        assert_eq!(events[0].level, Level::Debug);
        assert_eq!(events[0].field("task"), Some("probe-task"));
        let completed = events
            .iter()
            .find(|event| event.message == "scheduled task completed")
            .expect("the run logs its completion");
        assert_eq!(completed.level, Level::Debug);
        assert_eq!(completed.field("outcome"), Some("idle"));
        assert!(completed.field("duration_ms").is_some());

        let failing = CapturedLogs::new();
        failing.capture(|| {
            let started = scheduled_task_started(&task);
            scheduled_task_finished(
                &aster_yggdrasil_metrics::NoopMetrics::arc(),
                &task,
                started,
                ScheduledRunOutcome::Failed {
                    code: "probe_failed",
                    text: "operator text".to_string(),
                },
            );
        });
        let failed = failing
            .events()
            .into_iter()
            .find(|event| event.message == "scheduled task failed")
            .expect("a failed run logs a warning");
        assert_eq!(failed.level, Level::Warn);
        assert_eq!(failed.field("outcome"), Some("failed"));
        assert_eq!(failed.field("code"), Some("probe_failed"));
        assert!(failed.field("duration_ms").is_some());
    }

    #[tokio::test]
    async fn shutdown_only_awaits_each_handle_once() {
        let mut tasks = BackgroundTasks::new();
        tasks.push(async {});

        tasks.shutdown().await;
    }

    #[tokio::test]
    async fn external_shutdown_token_stops_background_worker_before_shutdown_join() {
        let shutdown_token = CancellationToken::new();
        let mut tasks = BackgroundTasks::with_shutdown_token(shutdown_token.clone());
        let (stopped_tx, stopped_rx) = tokio::sync::oneshot::channel();

        tasks.push({
            let shutdown_token = shutdown_token.clone();
            async move {
                shutdown_token.cancelled().await;
                stopped_tx
                    .send(())
                    .expect("the test awaits the stop signal");
            }
        });

        shutdown_token.cancel();
        tokio::time::timeout(Duration::from_millis(50), stopped_rx)
            .await
            .expect("background worker should observe external shutdown")
            .expect("background worker should report shutdown");

        tasks.shutdown().await;
    }

    #[test]
    fn a_healthy_system_is_an_idle_run() {
        let outcome = system_health_outcome(&SystemHealthReport::new(vec![
            HealthComponentReport::healthy(
                aster_forge_runtime::DATABASE_HEALTH_CHECK,
                "database ping succeeded",
            ),
            HealthComponentReport::healthy("cache", "cache health check succeeded"),
        ]));

        assert_eq!(outcome, ScheduledRunOutcome::Idle);
    }

    /// A degraded system is a degraded run and an unhealthy one a failed run; the text names each
    /// component.
    #[test]
    fn an_unhealthy_system_fails_with_its_verdict() {
        let degraded = system_health_outcome(&SystemHealthReport::new(vec![
            HealthComponentReport::healthy(
                aster_forge_runtime::DATABASE_HEALTH_CHECK,
                "database ping succeeded",
            ),
            HealthComponentReport::degraded("cache", "memory fallback active"),
        ]));
        assert_eq!(
            degraded,
            ScheduledRunOutcome::Degraded {
                code: "system_health",
                text: "cache=degraded: memory fallback active".to_string(),
            }
        );

        let unhealthy = system_health_outcome(&SystemHealthReport::new(vec![
            HealthComponentReport::unhealthy("cache", "cache unreachable"),
        ]));
        assert_eq!(
            unhealthy,
            ScheduledRunOutcome::Failed {
                code: "system_health",
                text: "cache=unhealthy: cache unreachable".to_string(),
            }
        );
    }

    #[test]
    fn storage_consistency_failure_summary_includes_issue_details() {
        let report = TextureStoreConsistencyReport {
            checked: 2,
            missing: 1,
            hash_mismatched: 1,
            issues: vec![
                TextureStoreConsistencyIssue {
                    texture_id: 41,
                    storage_key: "aa/missing.png".to_string(),
                    hash: "expected-missing-hash".to_string(),
                    kind: TextureStoreConsistencyIssueKind::MissingObject,
                },
                TextureStoreConsistencyIssue {
                    texture_id: 42,
                    storage_key: "bb/mismatch.png".to_string(),
                    hash: "expected-mismatch-hash".to_string(),
                    kind: TextureStoreConsistencyIssueKind::HashMismatch,
                },
            ],
        };

        let summary = yggdrasil_storage_consistency_failure_summary(&report);

        assert!(summary.contains("checked 2, missing 1, hash/key mismatched 1 texture blobs"));
        assert!(summary.contains(
            "missing object: texture #41, key aa/missing.png, expected hash expected-missing-hash"
        ));
        assert!(summary.contains(
            "hash/key mismatch: texture #42, key bb/mismatch.png, expected hash expected-mismatch-hash"
        ));
    }
}
