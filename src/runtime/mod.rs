//! Runtime state and lifecycle modules.

pub mod accounts;
pub mod assembly;
pub(crate) mod audit_recovery;
pub mod bootstrap;
pub mod clock;
pub mod entrypoint;
pub mod metrics;
pub(crate) mod metrics_sampler;
pub mod role;
pub mod shutdown;
pub mod startup;
pub mod state;
pub mod state_traits;
// The task consumers' wiring is crate-private; the integration tests reach it through the
// `test-support` feature, which only the crate's dev-dependency on itself enables.
#[cfg(feature = "test-support")]
pub mod tasks;
#[cfg(not(feature = "test-support"))]
pub(crate) mod tasks;

#[cfg(test)]
pub(crate) mod test_support;

pub use state::{AppState, AppStateParts, LoggingHealth};
pub use state_traits::{
    AccountRuntimeState, AppConfigRuntimeState, AuditRuntimeState, CacheRuntimeState,
    CaptchaRuntimeState, ConfigSyncRuntimeState, DatabaseRuntimeState, HealthCheckRuntimeState,
    LoggingRuntimeState, MailRuntimeState, MetricsRuntimeState, PermissionRegistryRuntimeState,
    RateLimitRuntimeState, RuntimeConfigRuntimeState, SharedRuntimeState, TaskQueueRuntimeState,
    TextureStorageRuntimeState, YggdrasilSessionForwardRuntimeState,
};
