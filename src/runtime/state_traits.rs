//! Capability traits exposed by the shared runtime state.

use std::sync::Arc;

use crate::config::{Config, RuntimeConfig};
use crate::texture_storage::TextureStore;
use aster_forge_cache::CacheBackend;
use aster_forge_config::system::{ConfigSyncRuntime, SystemConfigStore};
use aster_forge_db::clock::Clock;
use aster_forge_mail::{MailOutboxStore, MailSender};
use aster_yggdrasil_metrics::SharedMetricsRecorder;
use sea_orm::DatabaseConnection;

use super::state::AppState;

/// Exposes the database connections carried by runtime state. Implemented by
/// [`AppState`]; services and repositories accept this trait instead of the
/// concrete state so tests can supply minimal stand-ins.
pub trait DatabaseRuntimeState {
    /// Primary database connection used for writes.
    fn writer_db(&self) -> &DatabaseConnection;
    /// Connection for reads outside a write transaction. On PostgreSQL,
    /// MySQL, and in-memory SQLite it is the writer pool itself; on file
    /// SQLite it is a `query_only` pool on the same WAL file. There is no
    /// replica: every committed write is visible to the next read. Reads that
    /// decide a write belong inside that write's transaction instead.
    fn reader_db(&self) -> &DatabaseConnection;
    /// The process clock: read after a transaction's locks (`clock.now(&locked)`), or with the
    /// [`WaitBound`](aster_forge_db::clock::WaitBound) of what the statements after the reading
    /// may wait for.
    fn clock(&self) -> &Clock;
}

/// Exposes the static, file/CLI-loaded configuration.
pub trait AppConfigRuntimeState {
    /// Immutable process-lifetime configuration.
    fn config(&self) -> &Arc<Config>;
}

/// Exposes the database-backed runtime configuration.
pub trait RuntimeConfigRuntimeState {
    /// Hot-reloaded runtime configuration shared across processes.
    fn runtime_config(&self) -> &Arc<RuntimeConfig>;
    /// The store of the system settings the runtime configuration caches: every settings read
    /// and write goes through it.
    fn system_config(&self) -> &SystemConfigStore;
}

/// Exposes the cross-process runtime configuration change propagation runtime.
pub trait ConfigSyncRuntimeState {
    /// Config sync runtime this state participates in.
    fn config_sync(&self) -> &ConfigSyncRuntime;
}

/// Exposes the selected cache backend.
pub trait CacheRuntimeState {
    /// Cache backend (memory, noop, or Redis per static config).
    fn cache(&self) -> &Arc<dyn CacheBackend>;
}

/// Exposes the process's GCRA rate limiter: atomic per-key attempt budgets on
/// the same cache backend.
pub trait RateLimitRuntimeState {
    /// The limiter built at startup, past its GCRA support checks.
    fn rate_limiter(&self) -> &aster_forge_cache::GcraLimiter;
}

/// Exposes the CAPTCHA kernel enforcing the auth flows' image challenges.
pub trait CaptchaRuntimeState {
    /// The kernel built at startup over the process cache.
    fn captcha(&self) -> &aster_forge_auth::captcha::Captcha;
}

/// Exposes the object storage handle for Minecraft texture files.
pub trait TextureStorageRuntimeState {
    /// Texture object storage backend selected at startup.
    fn texture_storage(&self) -> &Arc<dyn TextureStore>;
}

/// Exposes the shared metrics recorder.
pub trait MetricsRuntimeState {
    /// Recorder every instrumented component reports through.
    fn metrics(&self) -> &SharedMetricsRecorder;
}

/// Exposes the buffered asynchronous audit log writer.
pub trait AuditRuntimeState {
    /// Audit writer all audit admissions go through.
    fn audit_writer(&self) -> &Arc<aster_forge_audit::AuditWriter>;
    /// Audit log store the admin queries read through.
    fn audit_store(&self) -> &aster_forge_audit::AuditLogStore;
}

/// Exposes the process logging guard's cumulative sink counters.
pub trait LoggingRuntimeState {
    /// Reads the non-blocking log outputs' dropped-line and refused-write counters.
    fn logging_health(&self) -> &crate::runtime::LoggingHealth;
}

/// Exposes the per-process baselines the diagnostics health checks carry between
/// runs: each run advances them, so growth between runs is counted and the
/// checks recover once a fault stops instead of latching on history.
pub trait HealthCheckRuntimeState {
    /// Audit writer refusal checkpoint advanced by every diagnostics run.
    fn audit_health_checkpoint(
        &self,
    ) -> &std::sync::Arc<std::sync::Mutex<aster_forge_audit::AuditWriterCheckpoint>>;
    /// Previous log sink counters the logging check diffs against.
    fn logging_sink_baseline(
        &self,
    ) -> &std::sync::Arc<std::sync::Mutex<aster_forge_logging::SinkHealth>>;
}

/// Exposes Forge's account kernel: accounts, sessions, the password verifier.
pub trait AccountRuntimeState {
    /// The kernel connected at startup.
    fn accounts(&self) -> &crate::runtime::accounts::AccountKernel;
}

/// Capability for driving Yggdrasil session-forward upstream calls.
/// Requires the full shared state because forwarding depends on several
/// components at once.
pub trait YggdrasilSessionForwardRuntimeState: SharedRuntimeState {
    /// Outbound HTTP client dedicated to session forwarding.
    fn yggdrasil_session_forward_http_client(&self) -> &aster_forge_http::HttpClient;
}

/// Composite capability bound covering the core runtime components. Any type
/// implementing all ten member traits implements this automatically, so
/// services can demand "the standard runtime state" with one bound.
pub trait SharedRuntimeState:
    DatabaseRuntimeState
    + AppConfigRuntimeState
    + RuntimeConfigRuntimeState
    + CacheRuntimeState
    + RateLimitRuntimeState
    + TextureStorageRuntimeState
    + MetricsRuntimeState
    + AuditRuntimeState
    + AccountRuntimeState
    + PermissionRegistryRuntimeState
{
}

impl<T> SharedRuntimeState for T where
    T: DatabaseRuntimeState
        + AppConfigRuntimeState
        + RuntimeConfigRuntimeState
        + CacheRuntimeState
        + RateLimitRuntimeState
        + TextureStorageRuntimeState
        + MetricsRuntimeState
        + AuditRuntimeState
        + AccountRuntimeState
        + PermissionRegistryRuntimeState
{
}

/// Capability for sending mail through the runtime-configured sender.
pub trait MailRuntimeState: SharedRuntimeState {
    /// Outbound mail client built from runtime SMTP configuration.
    fn mail_sender(&self) -> &Arc<dyn MailSender>;

    /// Forge's mail outbox store: queue mail with `create_in` in the business transaction.
    fn mail_outbox_store(&self) -> &MailOutboxStore;

    /// The outbox consumer's wakeup: notify it after a transaction that queued mail commits.
    fn mail_outbox_wakeup(&self) -> &aster_forge_tasks::TaskWakeup;
}

/// Capability for queuing background tasks on the product's task queue.
pub trait TaskQueueRuntimeState {
    /// The product's task queue: enqueue in the business transaction, wake it after the commit.
    fn task_queue(&self) -> &aster_forge_tasks::TaskQueue;
}

/// Exposes the process-wide permission registry that validates permission
/// identifiers at authorization boundaries.
pub trait PermissionRegistryRuntimeState {
    /// Registry of valid permission descriptors (built-ins plus any
    /// process-injected extras).
    fn permission_registry(&self) -> &aster_yggdrasil_model::types::permission::PermissionRegistry;
}

impl DatabaseRuntimeState for AppState {
    fn writer_db(&self) -> &DatabaseConnection {
        self.writer_db()
    }

    fn reader_db(&self) -> &DatabaseConnection {
        self.reader_db()
    }

    fn clock(&self) -> &Clock {
        self.clock()
    }
}

impl AppConfigRuntimeState for AppState {
    fn config(&self) -> &Arc<Config> {
        self.config()
    }
}

impl RuntimeConfigRuntimeState for AppState {
    fn runtime_config(&self) -> &Arc<RuntimeConfig> {
        self.runtime_config()
    }

    fn system_config(&self) -> &SystemConfigStore {
        self.system_config()
    }
}

impl ConfigSyncRuntimeState for AppState {
    fn config_sync(&self) -> &ConfigSyncRuntime {
        self.config_sync()
    }
}

impl CacheRuntimeState for AppState {
    fn cache(&self) -> &Arc<dyn CacheBackend> {
        self.cache()
    }
}

impl RateLimitRuntimeState for AppState {
    fn rate_limiter(&self) -> &aster_forge_cache::GcraLimiter {
        self.rate_limiter()
    }
}

impl CaptchaRuntimeState for AppState {
    fn captcha(&self) -> &aster_forge_auth::captcha::Captcha {
        self.captcha()
    }
}

impl TextureStorageRuntimeState for AppState {
    fn texture_storage(&self) -> &Arc<dyn TextureStore> {
        self.texture_storage()
    }
}

impl MetricsRuntimeState for AppState {
    fn metrics(&self) -> &SharedMetricsRecorder {
        self.metrics()
    }
}

impl AuditRuntimeState for AppState {
    fn audit_writer(&self) -> &Arc<aster_forge_audit::AuditWriter> {
        self.audit_writer()
    }

    fn audit_store(&self) -> &aster_forge_audit::AuditLogStore {
        self.audit_store()
    }
}

impl LoggingRuntimeState for AppState {
    fn logging_health(&self) -> &crate::runtime::LoggingHealth {
        self.logging_health()
    }
}

impl HealthCheckRuntimeState for AppState {
    fn audit_health_checkpoint(
        &self,
    ) -> &std::sync::Arc<std::sync::Mutex<aster_forge_audit::AuditWriterCheckpoint>> {
        self.audit_health_checkpoint()
    }

    fn logging_sink_baseline(
        &self,
    ) -> &std::sync::Arc<std::sync::Mutex<aster_forge_logging::SinkHealth>> {
        self.logging_sink_baseline()
    }
}

impl AccountRuntimeState for AppState {
    fn accounts(&self) -> &crate::runtime::accounts::AccountKernel {
        &self.accounts
    }
}

impl YggdrasilSessionForwardRuntimeState for AppState {
    fn yggdrasil_session_forward_http_client(&self) -> &aster_forge_http::HttpClient {
        self.yggdrasil_session_forward_http_client()
    }
}

impl MailRuntimeState for AppState {
    fn mail_sender(&self) -> &Arc<dyn MailSender> {
        self.mail_sender()
    }

    fn mail_outbox_store(&self) -> &MailOutboxStore {
        self.mail_outbox_store()
    }

    fn mail_outbox_wakeup(&self) -> &aster_forge_tasks::TaskWakeup {
        self.mail_outbox_wakeup()
    }
}

impl TaskQueueRuntimeState for AppState {
    fn task_queue(&self) -> &aster_forge_tasks::TaskQueue {
        self.task_queue()
    }
}

impl PermissionRegistryRuntimeState for AppState {
    fn permission_registry(&self) -> &aster_yggdrasil_model::types::permission::PermissionRegistry {
        self.permission_registry()
    }
}
