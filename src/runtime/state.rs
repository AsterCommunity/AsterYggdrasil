//! Shared product runtime state.

use crate::api::middleware::rate_limit::{IpRateLimits, rate_limit_metrics};
use crate::config::{Config, RuntimeConfig};
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::AccountKernel;
use crate::services::mail::outbox::MailOutbox;
use crate::texture_storage::TextureStore;
use aster_forge_cache::CacheBackend;
use aster_forge_config::system::{ConfigSyncRuntime, SystemConfigStore};
use aster_forge_db::DbHandles;
use aster_forge_db::clock::Clock;
use aster_forge_mail::{MailOutboxStore, MailSender};
use aster_forge_metrics::SharedMetricsRecorder;
use sea_orm::DatabaseConnection;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const YGGDRASIL_SESSION_FORWARD_USER_AGENT: &str = concat!(
    "AsterYggdrasil/",
    env!("CARGO_PKG_VERSION"),
    " yggdrasil-session-forward"
);

/// Reads the cumulative log-sink counters from the process logging guard. It is a
/// boxed closure because the guard exists only after logging is initialized in
/// bootstrap: the closure owns the `Arc<LoggingGuard>` it reads from, which a
/// bare function pointer cannot capture.
pub type LoggingHealth = Arc<dyn Fn() -> aster_forge_logging::SinkHealth + Send + Sync>;

/// Shared per-process runtime state handed to HTTP handlers, services, and
/// background workers. Built once during startup and cloned cheaply via `Arc`
/// members; capability access goes through the [`super::state_traits`] traits.
#[derive(Clone)]
pub struct AppState {
    /// Writer/reader database connections resolved at startup.
    pub db_handles: DbHandles,
    /// Static, file/CLI-loaded configuration; immutable for the process lifetime.
    pub config: Arc<Config>,
    /// Database-backed runtime configuration with cross-process hot reload.
    pub runtime_config: Arc<RuntimeConfig>,
    /// Selected cache backend (memory, noop, or Redis per static config).
    pub cache: Arc<dyn CacheBackend>,
    /// Object storage handle for Minecraft texture files.
    pub texture_storage: Arc<dyn TextureStore>,
    /// Outbound mail client driven by the current runtime SMTP configuration.
    pub mail_sender: Arc<dyn MailSender>,
    /// Cross-process runtime configuration change propagation runtime.
    pub config_sync: ConfigSyncRuntime,
    /// Shared metrics recorder used by every instrumented component.
    pub metrics: SharedMetricsRecorder,
    /// Buffered asynchronous audit log writer; admission is best-effort and
    /// overflow records fall back to direct writes.
    pub audit_writer: Arc<aster_forge_audit::AuditWriter>,
    /// Forge's audit log store, connected to the writer.
    pub audit_store: aster_forge_audit::AuditLogStore,
    /// Forge's system config store, connected to the writer.
    pub system_config: SystemConfigStore,
    /// Forge's mail outbox store: business transactions queue mail through it.
    pub mail_outbox_store: MailOutboxStore,
    /// The process clock the Forge stores read; product code dating rows after its locks reads
    /// it too.
    pub clock: Clock,
    /// Forge's runtime lease store: the leased scheduled maintenance group's lease.
    pub runtime_lease_store: aster_forge_runtime::RuntimeLeaseDbStore,
    /// Forge's scheduled task store: the maintenance tasks' due runs.
    pub scheduled_task_store: aster_forge_tasks::ScheduledTaskDbStore,
    /// The product's task queue on Forge's task table: enqueue in the business transaction,
    /// wake it after the commit.
    pub task_queue: aster_forge_tasks::TaskQueue,
    /// The mail outbox dispatcher; its wakeup is notified after a transaction that queued mail
    /// commits.
    pub mail_outbox: MailOutbox,
    /// Monotonic instant the process state was assembled, used for uptime.
    pub started_at: Instant,
    /// Per-IP rate limit tiers installed by route registration; built once so
    /// every HTTP worker shares one quota state.
    pub ip_rate_limits: IpRateLimits,
    /// The process's one GCRA limiter on `cache`: services with their own
    /// attempt budgets (the captcha's per-challenge buckets) acquire through
    /// it. `Clone` shares the backend's limiter state.
    pub rate_limiter: aster_forge_cache::GcraLimiter,
    /// The CAPTCHA kernel over the process cache: the auth flows' image
    /// challenges and their per-challenge attempt budgets.
    pub captcha: Arc<aster_forge_auth::captcha::Captcha>,
    /// Outbound HTTP client dedicated to Yggdrasil session forwarding.
    pub yggdrasil_session_forward_http_client: aster_forge_http::HttpClient,
    /// Registry of valid permission identifiers used at authorization
    /// boundaries; built-in table plus any injected extras.
    pub permission_registry: Arc<aster_yggdrasil_model::types::permission::PermissionRegistry>,
    /// Forge's account kernel: accounts, sessions, the password verifier.
    pub accounts: AccountKernel,
    /// Reads the process logging guard's cumulative dropped-line and refused-write counters.
    pub logging_health: LoggingHealth,
    /// Audit writer refusal checkpoint the diagnostics check advances across runs.
    pub audit_health_checkpoint: Arc<Mutex<aster_forge_audit::AuditWriterCheckpoint>>,
    /// Previous log sink counters the diagnostics logging check diffs against.
    pub logging_sink_baseline: Arc<Mutex<aster_forge_logging::SinkHealth>>,
}

/// Injectable subset of [`AppState`]: the components built during startup
/// phases that must be supplied rather than derived in-process. Consumed by
/// [`AppState::from_parts`], which constructs everything not listed here.
pub struct AppStateParts {
    /// Writer/reader database connections resolved at startup.
    pub db_handles: DbHandles,
    /// Static, file/CLI-loaded configuration.
    pub config: Arc<Config>,
    /// Database-backed runtime configuration.
    pub runtime_config: Arc<RuntimeConfig>,
    /// Selected cache backend.
    pub cache: Arc<dyn CacheBackend>,
    /// Object storage handle for Minecraft texture files.
    pub texture_storage: Arc<dyn TextureStore>,
    /// Outbound mail client built from runtime SMTP configuration.
    pub mail_sender: Arc<dyn MailSender>,
    /// Cross-process runtime configuration change propagation runtime.
    pub config_sync: ConfigSyncRuntime,
    /// Shared metrics recorder.
    pub metrics: SharedMetricsRecorder,
    /// Buffered asynchronous audit log writer.
    pub audit_writer: Arc<aster_forge_audit::AuditWriter>,
    /// Forge's audit log store, connected to the writer: the admin queries read through it.
    pub audit_store: aster_forge_audit::AuditLogStore,
    /// Forge's system config store, connected to the writer: every settings read and write.
    pub system_config: SystemConfigStore,
    /// Forge's mail outbox store, connected with the process's runtime id.
    pub mail_outbox_store: MailOutboxStore,
    /// The process clock the Forge stores were connected with.
    pub clock: Clock,
    /// Forge's runtime lease store.
    pub runtime_lease_store: aster_forge_runtime::RuntimeLeaseDbStore,
    /// Forge's scheduled task store.
    pub scheduled_task_store: aster_forge_tasks::ScheduledTaskDbStore,
    /// The mail outbox dispatcher, built before the account kernel, whose flows notify its
    /// wakeup.
    pub mail_outbox: MailOutbox,
    /// The product's task queue, over Forge's task store.
    pub task_queue: aster_forge_tasks::TaskQueue,
    /// The process's one GCRA limiter on `cache`, already past its startup
    /// checks; every rate-limit tier is built on it.
    pub rate_limiter: aster_forge_cache::GcraLimiter,
    /// The process's time source, the clock's: the captcha kernel reads it.
    pub time_source: Arc<dyn aster_forge_utils::time::TimeSource>,
    /// Forge's account kernel, connected from the migrated database.
    pub accounts: AccountKernel,
    /// Reads the process logging guard's cumulative sink counters.
    pub logging_health: LoggingHealth,
}

impl AppState {
    /// Assembles [`AppState`] from injectable parts, constructing the
    /// process-derived members (uptime instant, rate-limit tiers, session
    /// forward HTTP client, dispatch wakeup) that cannot be injected.
    pub fn from_parts(parts: AppStateParts) -> Result<Self> {
        let rate_limit_metrics = rate_limit_metrics(&parts.metrics)?;
        let ip_rate_limits = IpRateLimits::new(
            &parts.rate_limiter,
            &parts.config.rate_limit,
            &rate_limit_metrics,
        );
        let yggdrasil_session_forward_http_client =
            Self::new_yggdrasil_session_forward_http_client()?;
        let captcha = crate::services::auth::captcha::kernel(
            parts.cache.clone(),
            parts.rate_limiter.clone(),
            parts.time_source.clone(),
            *parts.runtime_config.captcha(),
        );
        Ok(Self {
            db_handles: parts.db_handles,
            config: parts.config,
            runtime_config: parts.runtime_config,
            cache: parts.cache,
            texture_storage: parts.texture_storage,
            mail_sender: parts.mail_sender,
            config_sync: parts.config_sync,
            metrics: parts.metrics,
            audit_health_checkpoint: Arc::new(Mutex::new(parts.audit_writer.checkpoint())),
            audit_writer: parts.audit_writer,
            accounts: parts.accounts,
            logging_health: parts.logging_health,
            logging_sink_baseline: Arc::new(Mutex::new(aster_forge_logging::SinkHealth::default())),
            audit_store: parts.audit_store,
            system_config: parts.system_config,
            mail_outbox_store: parts.mail_outbox_store,
            mail_outbox: parts.mail_outbox,
            clock: parts.clock,
            runtime_lease_store: parts.runtime_lease_store,
            scheduled_task_store: parts.scheduled_task_store,
            task_queue: parts.task_queue,
            started_at: Self::new_started_at(),
            ip_rate_limits,
            rate_limiter: parts.rate_limiter,
            captcha,
            yggdrasil_session_forward_http_client,
            permission_registry: Arc::new(
                aster_yggdrasil_model::types::permission::PermissionRegistry::builtin().map_err(
                    |error| {
                        AsterError::internal_error(format!("build permission registry: {error}"))
                    },
                )?,
            ),
        })
    }

    /// Captures the monotonic instant used as the process start time.
    pub fn new_started_at() -> Instant {
        Instant::now()
    }

    /// Builds the outbound HTTP client used for Yggdrasil session forwarding,
    /// pinned to the session-forward outbound profile and user agent.
    pub fn new_yggdrasil_session_forward_http_client() -> Result<aster_forge_http::HttpClient> {
        aster_yggdrasil_outbound::ClientConfig::new(
            aster_yggdrasil_outbound::Profile::SessionForward,
        )
        .user_agent(YGGDRASIL_SESSION_FORWARD_USER_AGENT)
        .build()
        .map_err(|error| {
            AsterError::internal_error(format!(
                "build Yggdrasil session forward HTTP client: {error}"
            ))
        })
    }

    /// Primary database connection used for writes.
    pub fn writer_db(&self) -> &DatabaseConnection {
        self.db_handles.writer()
    }

    /// Connection for reads outside a write transaction: the writer pool, or
    /// a `query_only` pool on the same file SQLite database. It observes
    /// every committed write; see
    /// [`DatabaseRuntimeState::reader_db`](crate::runtime::DatabaseRuntimeState::reader_db).
    pub fn reader_db(&self) -> &DatabaseConnection {
        self.db_handles.reader()
    }

    /// Static, file/CLI-loaded configuration.
    pub fn config(&self) -> &Arc<Config> {
        &self.config
    }

    /// Database-backed runtime configuration with hot reload.
    pub fn runtime_config(&self) -> &Arc<RuntimeConfig> {
        &self.runtime_config
    }

    /// Selected cache backend.
    pub fn cache(&self) -> &Arc<dyn CacheBackend> {
        &self.cache
    }

    /// The process's one GCRA limiter, shared with every rate-limit tier.
    pub fn rate_limiter(&self) -> &aster_forge_cache::GcraLimiter {
        &self.rate_limiter
    }

    /// The CAPTCHA kernel enforcing the auth flows' image challenges.
    pub fn captcha(&self) -> &aster_forge_auth::captcha::Captcha {
        &self.captcha
    }

    /// Object storage handle for Minecraft texture files.
    pub fn texture_storage(&self) -> &Arc<dyn TextureStore> {
        &self.texture_storage
    }

    /// Outbound mail client built from runtime SMTP configuration.
    pub fn mail_sender(&self) -> &Arc<dyn MailSender> {
        &self.mail_sender
    }

    /// Cross-process runtime configuration change propagation runtime.
    pub fn config_sync(&self) -> &ConfigSyncRuntime {
        &self.config_sync
    }

    /// Forge's system config store: every settings read and write.
    pub fn system_config(&self) -> &SystemConfigStore {
        &self.system_config
    }

    /// Forge's audit log store: the admin audit queries.
    pub fn audit_store(&self) -> &aster_forge_audit::AuditLogStore {
        &self.audit_store
    }

    /// Shared metrics recorder.
    pub fn metrics(&self) -> &SharedMetricsRecorder {
        &self.metrics
    }

    /// Buffered asynchronous audit log writer.
    pub fn audit_writer(&self) -> &Arc<aster_forge_audit::AuditWriter> {
        &self.audit_writer
    }

    /// The process clock: read after a transaction's locks (`clock.now(&locked)`).
    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// Forge's runtime lease store.
    pub fn runtime_lease_store(&self) -> &aster_forge_runtime::RuntimeLeaseDbStore {
        &self.runtime_lease_store
    }

    /// Forge's scheduled task store.
    pub fn scheduled_task_store(&self) -> &aster_forge_tasks::ScheduledTaskDbStore {
        &self.scheduled_task_store
    }

    /// Forge's mail outbox store: queue mail with `create_in` in the business transaction.
    pub fn mail_outbox_store(&self) -> &MailOutboxStore {
        &self.mail_outbox_store
    }

    /// The mail outbox dispatcher, registered as a runtime component by task-consuming roles.
    pub fn mail_outbox(&self) -> &MailOutbox {
        &self.mail_outbox
    }

    /// The dispatcher's wakeup: notify it after a transaction that queued mail commits. The
    /// account flows take a clone of this handle.
    pub fn mail_outbox_wakeup(&self) -> &aster_forge_tasks::TaskWakeup {
        self.mail_outbox.wakeup()
    }

    /// Time elapsed since the process state was assembled.
    pub fn uptime(&self) -> Duration {
        self.started_at.elapsed()
    }

    /// Per-IP rate limit tiers for route registration.
    pub fn ip_rate_limits(&self) -> &IpRateLimits {
        &self.ip_rate_limits
    }

    /// Outbound HTTP client dedicated to Yggdrasil session forwarding.
    pub fn yggdrasil_session_forward_http_client(&self) -> &aster_forge_http::HttpClient {
        &self.yggdrasil_session_forward_http_client
    }

    /// The product's task queue.
    pub fn task_queue(&self) -> &aster_forge_tasks::TaskQueue {
        &self.task_queue
    }

    /// Reads the process logging guard's cumulative sink counters.
    pub fn logging_health(&self) -> &LoggingHealth {
        &self.logging_health
    }

    /// Audit writer refusal checkpoint shared across diagnostics runs.
    pub fn audit_health_checkpoint(&self) -> &Arc<Mutex<aster_forge_audit::AuditWriterCheckpoint>> {
        &self.audit_health_checkpoint
    }

    /// Previous log sink counters shared across diagnostics runs.
    pub fn logging_sink_baseline(&self) -> &Arc<Mutex<aster_forge_logging::SinkHealth>> {
        &self.logging_sink_baseline
    }

    /// Registry of valid permission identifiers used at authorization
    /// boundaries.
    pub fn permission_registry(
        &self,
    ) -> &aster_yggdrasil_model::types::permission::PermissionRegistry {
        &self.permission_registry
    }
}
