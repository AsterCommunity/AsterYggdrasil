//! The process log outputs' health: [`aster_forge_logging::LoggingGuard::sink_health`]
//! counts the lines a full non-blocking queue dropped and the writes or flushes
//! an output refused. Non-zero is an extreme sink failure (full disk, closed
//! pipe), so this reports in diagnostics without gating readiness.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::runtime::LoggingHealth;
use aster_forge_logging::SinkHealth;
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
    baseline: Arc<Mutex<SinkHealth>>,
}

impl LoggingHealthComponent {
    /// Builds the logging health check from the reader of the process guard's
    /// counters and the baseline the runtime state carries across diagnostics runs.
    #[must_use = "a component does nothing until it is registered"]
    pub const fn new(health: LoggingHealth, baseline: Arc<Mutex<SinkHealth>>) -> Self {
        Self { health, baseline }
    }
}

impl RuntimeComponentBundle for LoggingHealthComponent {
    fn register(self, registry: &mut RuntimeComponentRegistry, _: Registration) {
        // The baseline lives on the runtime state, not in this registration:
        // every diagnostics run rebuilds the registry and must compare against
        // the previous run's counters.
        registry
            .component(LOGGING_HEALTH_CHECK)
            .kind(RuntimeComponentKind::Product)
            .health(
                LOGGING_HEALTH_CHECK,
                HealthCheckOptions::required(Some(LOGGING_HEALTH_CHECK_TIMEOUT))
                    .with_scopes(HealthCheckScopes::diagnostics()),
                move || {
                    let health = self.health.clone();
                    let baseline = Arc::clone(&self.baseline);
                    async move { logging_health_report(&health, &baseline) }
                },
            );
    }
}

/// Builds the `logging` component report from the guard's cumulative counters:
/// the component degrades on growth since the previous check and recovers once
/// no further line is lost, while the cumulative counters stay named either way.
fn logging_health_report(
    health: &LoggingHealth,
    baseline: &Mutex<SinkHealth>,
) -> HealthComponentReport {
    let sink = health();
    let grew = {
        let mut baseline = baseline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let grew = sink.dropped_lines > baseline.dropped_lines
            || sink.write_errors > baseline.write_errors;
        *baseline = sink;
        grew
    };
    let message = format!(
        "dropped_lines {}, write_errors {}",
        sink.dropped_lines, sink.write_errors
    );
    if grew {
        HealthComponentReport::degraded(LOGGING_HEALTH_CHECK, message)
    } else {
        HealthComponentReport::healthy(LOGGING_HEALTH_CHECK, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aster_forge_runtime::HealthStatus;

    struct SinkSource {
        current: Arc<Mutex<SinkHealth>>,
        health: LoggingHealth,
        baseline: Arc<Mutex<SinkHealth>>,
    }

    impl SinkSource {
        fn new() -> Self {
            let current = Arc::new(Mutex::new(SinkHealth::default()));
            let health: LoggingHealth = {
                let current = Arc::clone(&current);
                Arc::new(move || {
                    *current
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                })
            };
            Self {
                current,
                health,
                baseline: Arc::new(Mutex::new(SinkHealth::default())),
            }
        }

        fn set(&self, sink: SinkHealth) {
            *self
                .current
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = sink;
        }

        fn report(&self) -> HealthComponentReport {
            logging_health_report(&self.health, &self.baseline)
        }
    }

    #[test]
    fn zero_counters_report_healthy_with_the_counters_named() {
        let report = SinkSource::new().report();
        assert_eq!(report.name, LOGGING_HEALTH_CHECK);
        assert_eq!(report.status, HealthStatus::Healthy);
        assert!(
            report.message.contains("dropped_lines 0") && report.message.contains("write_errors 0"),
            "the counters stay readable when healthy: {}",
            report.message
        );
    }

    #[test]
    fn dropped_lines_degrades_and_recovers_when_drops_stop() {
        let source = SinkSource::new();

        source.set(SinkHealth {
            dropped_lines: 3,
            write_errors: 0,
        });
        let report = source.report();
        assert_eq!(report.status, HealthStatus::Degraded);
        assert!(
            report.message.contains("dropped_lines 3") && report.message.contains("write_errors 0"),
            "the dropped-line count must be visible: {}",
            report.message
        );

        // No further drop: the cumulative counter stays named, and the
        // component returns to healthy instead of latching degraded.
        let report = source.report();
        assert_eq!(report.status, HealthStatus::Healthy);
        assert!(
            report.message.contains("dropped_lines 3"),
            "the historical count stays readable: {}",
            report.message
        );
    }

    #[test]
    fn refused_writes_degrade_and_stay_named() {
        let source = SinkSource::new();

        source.set(SinkHealth {
            dropped_lines: 1,
            write_errors: 2,
        });
        let report = source.report();
        assert_eq!(report.status, HealthStatus::Degraded);
        assert!(
            report.message.contains("dropped_lines 1") && report.message.contains("write_errors 2"),
            "the refused-write count must be visible: {}",
            report.message
        );

        // A refused write growing while dropped lines stay flat still degrades.
        source.set(SinkHealth {
            dropped_lines: 1,
            write_errors: 3,
        });
        let report = source.report();
        assert_eq!(report.status, HealthStatus::Degraded);
        assert!(
            report.message.contains("write_errors 3"),
            "the new refusal must be visible: {}",
            report.message
        );
    }
}
