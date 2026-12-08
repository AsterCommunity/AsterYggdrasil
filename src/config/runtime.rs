//! Runtime configuration startup helpers.

use std::sync::Arc;

use crate::config::{AuthConfig, RuntimeConfig};
use crate::errors::Result;
use secrecy::ExposeSecret;

/// Loads the runtime configuration cache and installs auth runtimes. A stored
/// value the instance can't run with refuses startup
/// ([`RuntimeConfig::load_at_startup`]).
///
/// Callers are responsible for bootstrapping system configuration defaults
/// (see `services::ops::config::ensure_defaults`) before invoking this; the
/// config module stays a pure definition/reader layer.
pub async fn prepare_runtime_config(
    store: &aster_forge_config::SystemConfigStore,
    auth_config: &AuthConfig,
    time_source: Arc<dyn aster_forge_utils::time::TimeSource>,
) -> Result<Arc<RuntimeConfig>> {
    let runtime_config = Arc::new(RuntimeConfig::new());
    runtime_config.load_at_startup(store).await?;
    runtime_config
        .install_auth_runtimes(
            auth_config.jwt_secret.expose_secret(),
            auth_config.password_hash_max_concurrency,
            time_source,
        )
        .await?;
    Ok(runtime_config)
}
