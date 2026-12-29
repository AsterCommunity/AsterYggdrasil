//! Database connection wiring backed by the shared AsterForge implementation.

use crate::errors::{AsterError, Result};
use aster_forge_db::{DatabaseConfig, DbWriter};
use aster_yggdrasil_metrics::SharedMetricsRecorder;

/// Opens the writer for `config`, recording DB client metrics when the shared
/// recorder has a provider. The reader attaches after the migrations
/// ([`DbWriter::attach_reader`]).
///
/// # Errors
/// Returns the refused configuration, the unreachable server or the
/// unsupported server version, classified by Forge ([`aster_forge_db::DbOpenError`]).
pub async fn open(config: &DatabaseConfig, metrics: &SharedMetricsRecorder) -> Result<DbWriter> {
    let mut opener = config.opener();
    if let Some(provider) = metrics.forge_recorder().provider() {
        let db_metrics = aster_forge_metrics::DbClientMetrics::new(&provider)
            .map_err(|error| AsterError::config_error(error.to_string()))?;
        opener = opener.metrics(std::sync::Arc::new(db_metrics));
    }
    opener.open().await.map_err(AsterError::from)
}

/// The writer connection of `config` alone, without metrics, for unit tests
/// that drive repositories directly.
#[cfg(test)]
pub(crate) async fn open_test_writer(
    config: &DatabaseConfig,
) -> Result<sea_orm::DatabaseConnection> {
    let writer = open(config, &aster_yggdrasil_metrics::NoopMetrics::arc()).await?;
    Ok(writer.writer().clone())
}
