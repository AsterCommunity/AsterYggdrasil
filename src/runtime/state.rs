//! Shared product runtime state.

use crate::api::middleware::rate_limit::{IpRateLimits, rate_limit_metrics};
use crate::api::middleware::yggdrasil_rate_limit::YggdrasilRateLimiter;
use crate::config::{Config, RuntimeConfig};
use crate::errors::{AsterError, Result};
use crate::runtime::accounts::AccountKernel;
use crate::services::mail::outbox::{
    MailOutbox, OutboxMailHandler, OutboxMailHandlerParts, mail_outbox,
};
use crate::texture_storage::TextureStore;
use aster_forge_cache::CacheBackend;
use aster_forge_config::system::{ConfigSyncRuntime, SystemConfigStore};
use aster_forge_db::DbHandles;
use aster_forge_db::clock::Clock;
use aster_forge_mail::{MailOutboxStore, MailSender};
use aster_forge_metrics::SharedMetricsRecorder;
use sea_orm::DatabaseConnection;
use std::sync::Arc;
use std::time::{Duration, Instant};

const YGGDRASIL_SESSION_FORWARD_USER_AGENT: &str = concat!(
    "AsterYggdrasil/",
    env!("CARGO_PKG_VERSION"),
    " yggdrasil-session-forward"
);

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
    /// The mail outbox dispatcher; its wakeup is notified after a transaction that queued mail
    /// commits.
    pub mail_outbox: MailOutbox,
    /// Monotonic instant the process state was assembled, used for uptime.
    pub started_at: Instant,
    /// Rate limiter for Yggdrasil protocol endpoints, seeded from static config.
    pub yggdrasil_rate_limiter: YggdrasilRateLimiter,
    /// Per-IP rate limit tiers installed by route registration; built once so
    /// every HTTP worker shares one quota state.
    pub ip_rate_limits: IpRateLimits,
    /// Outbound HTTP client dedicated to Yggdrasil session forwarding.
    pub yggdrasil_session_forward_http_client: aster_forge_http::HttpClient,
    /// Coalescing broadcast signal woken when a task is enqueued or task
    /// configuration changes; every queue consumer subscribes independently.
    pub background_task_dispatch_wakeup: aster_forge_tasks::TaskWakeup,
    /// Registry of valid permission identifiers used at authorization
    /// boundaries; built-in table plus any injected extras.
    pub permission_registry: Arc<aster_yggdrasil_model::types::permission::PermissionRegistry>,
    /// Forge's account kernel: accounts, sessions, the password verifier.
    pub accounts: AccountKernel,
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
    /// The process's one GCRA limiter on `cache`, already past its startup
    /// checks; every rate-limit tier is built on it.
    pub rate_limiter: aster_forge_cache::GcraLimiter,
    /// Forge's account kernel, connected from the migrated database.
    pub accounts: AccountKernel,
}

impl AppState {
    /// Assembles [`AppState`] from injectable parts, constructing the
    /// process-derived members (uptime instant, rate-limit tiers, session
    /// forward HTTP client, dispatch wakeup) that cannot be injected.
    pub fn from_parts(parts: AppStateParts) -> Result<Self> {
        let rate_limit_metrics = rate_limit_metrics(&parts.metrics)?;
        let yggdrasil_rate_limiter = YggdrasilRateLimiter::new(
            &parts.rate_limiter,
            &parts.config.rate_limit,
            &rate_limit_metrics,
        );
        let ip_rate_limits = IpRateLimits::new(
            &parts.rate_limiter,
            &parts.config.rate_limit,
            &parts.config.network_trust.trusted_proxies,
            &rate_limit_metrics,
        );
        let yggdrasil_session_forward_http_client =
            Self::new_yggdrasil_session_forward_http_client()?;
        let mail_outbox = mail_outbox(
            parts.mail_outbox_store.clone(),
            OutboxMailHandler::new(OutboxMailHandlerParts {
                runtime_config: Arc::clone(&parts.runtime_config),
                system_config: parts.system_config.clone(),
                mail_sender: Arc::clone(&parts.mail_sender),
                audit_writer: Arc::clone(&parts.audit_writer),
                audit_store: parts.audit_store.clone(),
            }),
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
            audit_writer: parts.audit_writer,
            accounts: parts.accounts,
            audit_store: parts.audit_store,
            system_config: parts.system_config,
            mail_outbox_store: parts.mail_outbox_store,
            mail_outbox,
            clock: parts.clock,
            runtime_lease_store: parts.runtime_lease_store,
            scheduled_task_store: parts.scheduled_task_store,
            started_at: Self::new_started_at(),
            yggdrasil_rate_limiter,
            ip_rate_limits,
            yggdrasil_session_forward_http_client,
            background_task_dispatch_wakeup: Self::new_background_task_dispatch_wakeup(),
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

    /// Creates a fresh dispatcher wakeup handle; tests use this to build
    /// isolated states without sharing wake signals.
    pub fn new_background_task_dispatch_wakeup() -> aster_forge_tasks::TaskWakeup {
        aster_forge_tasks::TaskWakeup::default()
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
    /// every committed write; see [`DatabaseRuntimeState::reader_db`].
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

    /// Rate limiter shared by Yggdrasil protocol endpoints.
    pub fn yggdrasil_rate_limiter(&self) -> &YggdrasilRateLimiter {
        &self.yggdrasil_rate_limiter
    }

    /// Per-IP rate limit tiers for route registration.
    pub fn ip_rate_limits(&self) -> &IpRateLimits {
        &self.ip_rate_limits
    }

    /// Outbound HTTP client dedicated to Yggdrasil session forwarding.
    pub fn yggdrasil_session_forward_http_client(&self) -> &aster_forge_http::HttpClient {
        &self.yggdrasil_session_forward_http_client
    }

    /// Wake signal broadcast to all background task queue consumers.
    pub fn background_task_dispatch_wakeup(&self) -> &aster_forge_tasks::TaskWakeup {
        &self.background_task_dispatch_wakeup
    }

    /// Registry of valid permission identifiers used at authorization
    /// boundaries.
    pub fn permission_registry(
        &self,
    ) -> &aster_yggdrasil_model::types::permission::PermissionRegistry {
        &self.permission_registry
    }
}
