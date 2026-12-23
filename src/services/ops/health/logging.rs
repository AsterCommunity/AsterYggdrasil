//! The process log outputs' health: [`aster_forge_logging::LoggingGuard::sink_health`]
//! counts the lines a full non-blocking queue dropped and the writes or flushes
//! an output refused. Non-zero is an extreme sink failure (full disk, closed
//! pipe), so this reports in diagnostics without gating readiness.

use std::time::Duration;

use crate::runtime::LoggingHealth;
use aster_forge_runtime::{
    HealthCheckOptions, HealthCheckScopes, HealthComponentReport, Registration,
    RuntimeComponentBundle, RuntimeComponentKind, RuntimeComponentRegistry,
};

/// Health-report name of the log output sink check.
pub const LOGGING_HEALTH_CHECK: &str = "logging";

const LOGGING_HEALTH_CHECK_TIMEOUT: Duration = Duration::from_secs(5);

/// The diagnostics bundle for the process log outputs: one `logging` health
/// check that reports the cumulative dropped-line and refused-write counters.
pub struct LoggingHealthComponent {
    health: LoggingHealth,
}

impl LoggingHealthComponent {
    /// Builds the logging health check from the reader of the process guard's counters.
    #[must_use = "a component does nothing until it is registered"]
    pub const fn new(health: LoggingHealth) -> Self {
        Self { health }
    }
}

impl RuntimeComponentBundle for LoggingHealthComponent {
    fn register(self, registry: &mut RuntimeComponentRegistry, _: Registration) {
        registry
            .component(LOGGING_HEALTH_CHECK)
            .kind(RuntimeComponentKind::Product)
            .health(
                LOGGING_HEALTH_CHECK,
                HealthCheckOptions::required(Some(LOGGING_HEALTH_CHECK_TIMEOUT))
                    .with_scopes(HealthCheckScopes::diagnostics()),
                move || {
                    let health = self.health.clone();
                    async move { logging_health_report(&health) }
                },
            );
    }
}

/// Builds the `logging` component report from the guard's cumulative counters:
/// zero lost lines is healthy; any dropped line or refused write degrades
/// until the process restarts from a working sink.
fn logging_health_report(health: &LoggingHealth) -> HealthComponentReport {
    let sink = health();
    let message = format!(
        "dropped_lines {}, write_errors {}",
        sink.dropped_lines, sink.write_errors
    );
    if sink == aster_forge_logging::SinkHealth::default() {
        HealthComponentReport::healthy(LOGGING_HEALTH_CHECK, message)
    } else {
        HealthComponentReport::degraded(LOGGING_HEALTH_CHECK, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aster_forge_logging::SinkHealth;
    use aster_forge_runtime::HealthStatus;
    use std::sync::Arc;

    fn report_for(sink: SinkHealth) -> HealthComponentReport {
        let health: LoggingHealth = Arc::new(move || sink);
        logging_health_report(&health)
    }

    #[test]
    fn zero_counters_report_healthy_with_the_counters_named() {
        let report = report_for(SinkHealth::default());
        assert_eq!(report.name, LOGGING_HEALTH_CHECK);
        assert_eq!(report.status, HealthStatus::Healthy);
        assert!(
            report.message.contains("dropped_lines 0") && report.message.contains("write_errors 0"),
            "the counters stay readable when healthy: {}",
            report.message
        );
    }

    #[test]
    fn dropped_lines_degrade_and_stay_named() {
        let report = report_for(SinkHealth {
            dropped_lines: 3,
            write_errors: 0,
        });
        assert_eq!(report.status, HealthStatus::Degraded);
        assert!(
            report.message.contains("dropped_lines 3") && report.message.contains("write_errors 0"),
            "the dropped-line count must be visible: {}",
            report.message
        );
    }

    #[test]
    fn refused_writes_degrade_and_stay_named() {
        let report = report_for(SinkHealth {
            dropped_lines: 1,
            write_errors: 2,
        });
        assert_eq!(report.status, HealthStatus::Degraded);
        assert!(
            report.message.contains("dropped_lines 1") && report.message.contains("write_errors 2"),
            "the refused-write count must be visible: {}",
            report.message
        );
    }
}
