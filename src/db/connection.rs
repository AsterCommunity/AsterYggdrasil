//! Opening the product database through Forge.

use std::sync::Arc;

use aster_forge_db::{DatabaseConfig, DbHandles};
use aster_forge_metrics::SharedMetricsRecorder;

use crate::errors::{AsterError, Result};

/// Opens the writer for `config`. The reader stays the writer until
/// [`DbHandles::attach_reader`], which runs after the migrations. DB client metrics are
/// recorded when the shared recorder has a provider.
pub async fn open_database(
    config: &DatabaseConfig,
    metrics: &SharedMetricsRecorder,
) -> Result<DbHandles> {
    let mut open = aster_forge_db::Database::connect(config);
    if let Some(provider) = metrics.provider() {
        let db_metrics = aster_forge_metrics::DbClientMetrics::new(&provider).map_err(|error| {
            AsterError::internal_error(format!("database client metrics: {error}"))
        })?;
        open = open.metrics(Arc::new(db_metrics));
    }
    open.open().await.map_err(AsterError::from)
}
