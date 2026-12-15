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
use crate::runtime::{AppState, SharedRuntimeState};
use crate::services::ops::task::{FALLBACK, TexturePreview};
use aster_forge_metrics::SharedMetricsRecorder;
use aster_forge_metrics::TaskQueueMetrics;
use aster_forge_runtime::{HealthStatus, SystemHealthReport};
use aster_forge_tasks::{
    BackgroundTaskComponent, BackgroundTasks, LaneLimits, LeaseTtl, PollIntervals,
    ScheduledRunOutcome, ScheduledRuntimeTaskGroup, ScheduledTask, ScheduledTaskName,
    TaskConsumers, TaskLaneName, TaskLaneSettings, TaskRunConfig, UpkeepSettings,
};
use aster_forge_utils::reverse_dns::ReverseDns;

/// The product's scheduled maintenance tasks, by their catalog names (the names the pre-adoption
/// `system_runtime` tasks had, so the imported schedule carries on).
pub(crate) const SYSTEM_HEALTH_CHECK: ScheduledTaskName =
    ScheduledTaskName::new("system-health-check");
/// See [`SYSTEM_HEALTH_CHECK`].
pub(crate) const AUTH_SESSION_CLEANUP: ScheduledTaskName =
    ScheduledTaskName::new("auth-session-cleanup");
/// See [`SYSTEM_HEALTH_CHECK`].
pub(crate) const EXTERNAL_AUTH_FLOW_CLEANUP: ScheduledTaskName =
    ScheduledTaskName::new("external-auth-flow-cleanup");
/// See [`SYSTEM_HEALTH_CHECK`].
pub(crate) const YGGDRASIL_TOKEN_CLEANUP: ScheduledTaskName =
    ScheduledTaskName::new("yggdrasil-token-cleanup");
/// See [`SYSTEM_HEALTH_CHECK`].
pub(crate) const YGGDRASIL_STORAGE_CONSISTENCY_CHECK: ScheduledTaskName =
    ScheduledTaskName::new("yggdrasil-storage-consistency-check");
/// See [`SYSTEM_HEALTH_CHECK`].
pub(crate) const YGGDRASIL_TEXTURE_CLEANUP: ScheduledTaskName =
    ScheduledTaskName::new("yggdrasil-texture-cleanup");
/// See [`SYSTEM_HEALTH_CHECK`].
pub(crate) const CONTACT_VERIFICATION_TOKEN_CLEANUP: ScheduledTaskName =
    ScheduledTaskName::new("contact-verification-token-cleanup");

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

/// The queue's consumers: every lane with its handlers. Tests run them with `run_due`.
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
        .handler(TexturePreview::new(state.clone()))
        .metrics(Arc::new(TaskQueueMetrics::new(state.metrics().clone())))
}

/// The lanes' live limits and poll intervals, read from the runtime configuration before each
/// claim: every lane runs at most `background_task_max_concurrency` tasks in this process and
/// as many in the cluster.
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
pub fn scheduled_tasks_component(
    state: web::Data<AppState>,
) -> (
    BackgroundTaskComponent,
    aster_forge_tasks::TaskRuntimeStatus,
) {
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
    .claim_ttl(SCHEDULED_TASK_CLAIM_TTL);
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
    (component, status)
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
/// the audit log, the mail outbox and the task queue.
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
            AUTH_SESSION_CLEANUP,
            "Auth session cleanup",
            jitter,
            run_auth_session_cleanup,
        ));
        group.register(maintenance(
            state,
            EXTERNAL_AUTH_FLOW_CLEANUP,
            "External auth flow cleanup",
            jitter,
            run_external_auth_flow_cleanup,
        ));
        group.register(maintenance(
            state,
            YGGDRASIL_TOKEN_CLEANUP,
            "Yggdrasil token cleanup",
            jitter,
            run_yggdrasil_token_cleanup,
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
        group.register(maintenance(
            state,
            CONTACT_VERIFICATION_TOKEN_CLEANUP,
            "Contact verification token cleanup",
            jitter,
            run_contact_verification_token_cleanup,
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
    budget.drain_timeout + budget.cancellation_timeout + Duration::from_secs(5)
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

async fn run_system_health_check(state: web::Data<AppState>) -> ScheduledRunOutcome {
    let report = crate::services::ops::health::run_system_health_checks(state.get_ref()).await;
    system_health_outcome(&report)
}

/// The stable failure code of a degraded system health check; the admin overview reads it back
/// to tell a degraded system from an unhealthy one.
pub(crate) const SYSTEM_DEGRADED: &str = "degraded";
/// The stable failure code of an unhealthy system health check.
pub(crate) const SYSTEM_UNHEALTHY: &str = "unhealthy";

fn system_health_outcome(report: &SystemHealthReport) -> ScheduledRunOutcome {
    let code = match report.status() {
        HealthStatus::Healthy => return ScheduledRunOutcome::Idle,
        HealthStatus::Degraded => SYSTEM_DEGRADED,
        HealthStatus::Unhealthy => SYSTEM_UNHEALTHY,
    };
    ScheduledRunOutcome::Failed {
        code,
        text: report.issue_details(),
    }
}

async fn run_auth_session_cleanup(state: web::Data<AppState>) -> ScheduledRunOutcome {
    match crate::services::auth::local::cleanup_expired_auth_sessions(state.get_ref()).await {
        Ok(count) if count > 0 => {
            tracing::info!(count, "cleaned up expired auth sessions");
            ScheduledRunOutcome::Worked {
                summary: format!("cleaned up {count} expired auth sessions"),
            }
        }
        Ok(_) => ScheduledRunOutcome::Idle,
        Err(error) => ScheduledRunOutcome::Failed {
            code: "auth_session_cleanup",
            text: error.to_string(),
        },
    }
}

async fn run_external_auth_flow_cleanup(state: web::Data<AppState>) -> ScheduledRunOutcome {
    match crate::services::auth::external::cleanup_expired_flows(state.get_ref()).await {
        Ok(count) if count > 0 => {
            tracing::info!(count, "cleaned up expired external auth flows");
            ScheduledRunOutcome::Worked {
                summary: format!("cleaned up {count} expired external auth flows"),
            }
        }
        Ok(_) => ScheduledRunOutcome::Idle,
        Err(error) => ScheduledRunOutcome::Failed {
            code: "external_auth_flow_cleanup",
            text: error.to_string(),
        },
    }
}

async fn run_contact_verification_token_cleanup(state: web::Data<AppState>) -> ScheduledRunOutcome {
    match crate::services::auth::local::cleanup_expired_contact_verification_tokens(state.get_ref())
        .await
    {
        Ok(count) if count > 0 => {
            tracing::info!(count, "cleaned up expired contact verification tokens");
            ScheduledRunOutcome::Worked {
                summary: format!("cleaned up {count} expired contact verification tokens"),
            }
        }
        Ok(_) => ScheduledRunOutcome::Idle,
        Err(error) => ScheduledRunOutcome::Failed {
            code: "contact_verification_token_cleanup",
            text: error.to_string(),
        },
    }
}

async fn run_yggdrasil_token_cleanup(state: web::Data<AppState>) -> ScheduledRunOutcome {
    match crate::services::yggdrasil::session_flow::cleanup_expired_or_revoked_tokens(
        state.get_ref(),
    )
    .await
    {
        Ok(count) if count > 0 => {
            tracing::info!(count, "cleaned up expired or revoked Yggdrasil tokens");
            ScheduledRunOutcome::Worked {
                summary: format!("cleaned up {count} expired or revoked Yggdrasil tokens"),
            }
        }
        Ok(_) => ScheduledRunOutcome::Idle,
        Err(error) => ScheduledRunOutcome::Failed {
            code: "yggdrasil_token_cleanup",
            text: error.to_string(),
        },
    }
}

async fn run_yggdrasil_storage_consistency_check(
    state: web::Data<AppState>,
) -> ScheduledRunOutcome {
    match crate::services::texture::check_texture_storage_consistency(state.get_ref()).await {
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
    }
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

async fn run_yggdrasil_texture_cleanup(state: web::Data<AppState>) -> ScheduledRunOutcome {
    let registration = match crate::services::texture::register_bound_textures_in_wardrobe(
        state.get_ref(),
    )
    .await
    {
        Ok(result) => result,
        Err(error) => {
            return ScheduledRunOutcome::Failed {
                code: "texture_cleanup",
                text: error.protocol_message(),
            };
        }
    };

    match crate::services::texture::cleanup_orphan_texture_blobs(state.get_ref()).await {
        Ok(result) if result.failed > 0 => {
            // The sweep finished every other object; the failed ones stay
            // claimed or untracked and are retried by the next run.
            tracing::warn!(
                scanned = result.scanned,
                deleted = result.deleted,
                skipped = result.skipped,
                failed = result.failed,
                "Yggdrasil texture blob cleanup finished with failures"
            );
            ScheduledRunOutcome::Failed {
                code: "texture_cleanup",
                text: format!(
                    "registered {} bound textures, rebound {}, removed {} duplicates; scanned {}, deleted {}, skipped {}, failed {} texture blobs",
                    registration.converted_textures,
                    registration.rebound_bindings,
                    registration.removed_duplicate_textures,
                    result.scanned,
                    result.deleted,
                    result.skipped,
                    result.failed
                ),
            }
        }
        Ok(result)
            if registration.converted_textures > 0
                || registration.rebound_bindings > 0
                || registration.removed_duplicate_textures > 0
                || result.deleted > 0 =>
        {
            tracing::info!(
                scanned_bindings = registration.scanned_bindings,
                converted_textures = registration.converted_textures,
                rebound_bindings = registration.rebound_bindings,
                removed_duplicate_textures = registration.removed_duplicate_textures,
                scanned = result.scanned,
                deleted = result.deleted,
                skipped = result.skipped,
                "cleaned up orphan Yggdrasil texture blobs"
            );
            ScheduledRunOutcome::Worked {
                summary: format!(
                    "registered {} bound textures, rebound {}, removed {} duplicates; scanned {}, deleted {}, skipped {} texture blobs",
                    registration.converted_textures,
                    registration.rebound_bindings,
                    registration.removed_duplicate_textures,
                    result.scanned,
                    result.deleted,
                    result.skipped
                ),
            }
        }
        Ok(_) => ScheduledRunOutcome::Idle,
        Err(error) => ScheduledRunOutcome::Failed {
            code: "texture_cleanup",
            text: error.to_string(),
        },
    }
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
mod tests {
    use super::*;
    use crate::services::texture::{
        TextureStoreConsistencyIssue, TextureStoreConsistencyIssueKind,
        TextureStoreConsistencyReport,
    };
    use aster_forge_runtime::{HealthComponentReport, SystemHealthReport};

    #[tokio::test]
    async fn queue_and_scheduled_components_register_as_separate_task_groups() {
        let state = web::Data::new(crate::runtime::test_support::setup_state().await);
        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();
        registry.register_bundle(
            task_consumers_component(state.clone()).expect("the consumer component should build"),
        );
        registry.register_bundle(scheduled_tasks_component(state).0);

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
                if names.iter().any(|name| name == "com.astercosm.forge.tasks.upkeep") {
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
                let _ = stopped_tx.send(());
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

    /// The failure code tells degraded from unhealthy, and the text names each component.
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
            ScheduledRunOutcome::Failed {
                code: SYSTEM_DEGRADED,
                text: "cache=degraded: memory fallback active".to_string(),
            }
        );

        let unhealthy = system_health_outcome(&SystemHealthReport::new(vec![
            HealthComponentReport::unhealthy("cache", "cache unreachable"),
        ]));
        assert!(matches!(
            unhealthy,
            ScheduledRunOutcome::Failed {
                code: SYSTEM_UNHEALTHY,
                ..
            }
        ));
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
