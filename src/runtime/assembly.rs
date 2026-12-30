//! Runtime component assembly.
//!
//! This module turns prepared product state into the concrete Forge runtime.
//! It keeps the process entrypoint focused on bootstrap and execution while
//! centralizing the Yggdrasil-specific component graph. The serve role gates
//! which responsibilities each process mounts: task consumers only run when
//! the role consumes tasks, and the HTTP service degrades to health probes
//! when the role does not serve the API.

use std::io;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use actix_web::web;

use aster_forge_mail::MailOutboxComponent;
use aster_forge_runtime::{Registration, RuntimeComponentBundle, RuntimeComponentRegistry};
use aster_forge_tasks::{BackgroundTaskComponent, TaskRuntimeStatus};

use crate::runtime::AppState;
use crate::runtime::role::{RoleHealth, ServeRole};
use crate::services::mail::outbox::OutboxMailHandler;

/// Assembles and runs the Forge runtime from prepared product state.
pub async fn run(
    state: crate::runtime::AppState,
    flow_worker: crate::runtime::accounts::FlowWorker,
    role: ServeRole,
) -> io::Result<()> {
    let host = state.config.server.host.clone();
    let port = state.config.server.port;
    let workers = http_worker_count(state.config.server.workers, role.serves_api());
    let drain_timeout_secs = state.config.worker.drain_timeout_secs;
    let cancellation_timeout_secs = state.config.worker.cancellation_timeout_secs;

    tracing::info!(
        role = role.as_str(),
        host = %host,
        port,
        workers,
        drain_timeout_secs,
        cancellation_timeout_secs,
        "starting AsterYggdrasil"
    );

    let state = web::Data::new(state);
    let metrics_data: web::Data<dyn aster_forge_metrics::MetricsRecorder> =
        web::Data::from(state.get_ref().metrics.forge_recorder());
    let app_state = state.get_ref();
    let components = RoleComponents::new(&state, flow_worker, role).map_err(io::Error::other)?;

    let runtime = aster_forge_runtime::AsterRuntime::builder()
        .component(crate::api::http::http_component(
            crate::api::http::HttpRuntimeConfig {
                host: host.as_str(),
                port,
                workers,
                shutdown_timeout_secs: app_state.config.worker.drain_timeout_secs,
            },
            state.clone(),
            metrics_data,
            RoleHealth {
                role,
                consumers: components.consumer_statuses.clone(),
                scheduled: components.scheduled_statuses.clone(),
                shutdown: Default::default(),
                initialized: components.initialized.clone(),
            },
        ))?
        .component(components);

    runtime
        .run()
        .await
        .map_err(|error| io::Error::other(error.to_string()))?
}

/// The components a role runs besides its HTTP service, registered in this order: maintenance,
/// the task consumers and the leased scheduled group (task-consuming roles), the mail outbox
/// (task-consuming roles), the account flows' worker, audit, the database, and the role marker.
struct RoleComponents {
    maintenance: BackgroundTaskComponent,
    consumers: Option<BackgroundTaskComponent>,
    scheduled: Option<BackgroundTaskComponent>,
    mail: Option<MailOutboxComponent<OutboxMailHandler>>,
    account_flows: BackgroundTaskComponent,
    audit: aster_forge_audit::AuditComponent<AppState>,
    database: aster_forge_runtime::DatabaseRuntimeComponent,
    /// The queue consumers' and the mail outbox runner's statuses, for the role's health.
    consumer_statuses: Vec<TaskRuntimeStatus>,
    /// The leased scheduled group's status, for the role's health.
    scheduled_statuses: Vec<TaskRuntimeStatus>,
    /// Flipped by the role marker once every component started.
    initialized: Arc<AtomicBool>,
}

impl RoleComponents {
    /// The components of `role` over `state`.
    ///
    /// # Errors
    /// Returns the task error when a consumer lease or scheduled claim policy is refused.
    fn new(
        state: &web::Data<AppState>,
        flow_worker: crate::runtime::accounts::FlowWorker,
        role: ServeRole,
    ) -> crate::errors::Result<Self> {
        let app_state = state.get_ref();
        let consumers = role
            .consumes_tasks()
            .then(|| crate::runtime::tasks::task_consumers_component(state.clone()))
            .transpose()?;
        let (scheduled, scheduled_status) = role
            .consumes_tasks()
            .then(|| crate::runtime::tasks::scheduled_tasks_component(state.clone()))
            .transpose()?
            .unzip();
        let mail = crate::services::mail::outbox_runtime::mail_runtime_component(app_state, role);
        let mut consumer_statuses = consumers
            .as_ref()
            .map(BackgroundTaskComponent::consumer_statuses)
            .unwrap_or_default();
        consumer_statuses.extend(mail.as_ref().map(MailOutboxComponent::status));
        let audit_after: &'static [&'static str] = if mail.is_some() {
            &[aster_forge_mail::MAIL_OUTBOX_COMPONENT]
        } else {
            &[]
        };
        Ok(Self {
            maintenance: crate::runtime::tasks::maintenance_component(state.clone()),
            consumers,
            scheduled,
            mail,
            account_flows: crate::runtime::accounts::flow_worker_component(flow_worker),
            audit: crate::services::ops::audit::runtime::audit_runtime_component(
                app_state,
                audit_after,
            ),
            database: crate::db::runtime::database_component(
                app_state.db_handles.clone(),
                role.consumes_tasks(),
            ),
            consumer_statuses,
            scheduled_statuses: scheduled_status.into_iter().collect(),
            initialized: Arc::new(AtomicBool::new(false)),
        })
    }
}

impl RuntimeComponentBundle for RoleComponents {
    fn register(self, registry: &mut RuntimeComponentRegistry, _: Registration) {
        registry.register_bundle(self.maintenance);
        if let Some(consumers) = self.consumers {
            registry.register_bundle(consumers);
        }
        if let Some(scheduled) = self.scheduled {
            registry.register_bundle(scheduled);
        }
        if let Some(mail) = self.mail {
            registry.register_bundle(mail);
        }
        registry
            .register_bundle(self.account_flows)
            .register_bundle(self.audit)
            .register_bundle(self.database);
        register_role_marker(registry, self.initialized);
    }
}

fn http_worker_count(configured_workers: usize, serves_api: bool) -> usize {
    if configured_workers == 0 && !serves_api {
        1
    } else if configured_workers == 0 {
        num_cpus::get()
    } else {
        configured_workers
    }
}

/// Startup marker that flips [`RoleHealth`] to ready once every component has
/// started. Naming follows the AsterDrive `process_role` component so dashboards
/// can treat both products uniformly.
fn register_role_marker(registry: &mut RuntimeComponentRegistry, initialized: Arc<AtomicBool>) {
    registry
        .component("process_role")
        .kind(aster_forge_runtime::RuntimeComponentKind::Core)
        .startup(
            "role_initialized",
            aster_forge_runtime::StartupPhaseFailurePolicy::Required,
            move || {
                let initialized = initialized.clone();
                async move {
                    initialized.store(true, std::sync::atomic::Ordering::Release);
                    Ok(())
                }
            },
        );
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes."
)]
mod tests {
    use super::http_worker_count;
    use crate::runtime::role::ServeRole;

    #[test]
    fn worker_count_uses_cpu_count_when_configured_zero() {
        assert_eq!(http_worker_count(0, true), num_cpus::get());
    }

    #[test]
    fn worker_count_uses_explicit_value() {
        assert_eq!(http_worker_count(4, true), 4);
    }

    #[test]
    fn worker_role_operational_http_defaults_to_one_thread() {
        assert_eq!(http_worker_count(0, false), 1);
        assert_eq!(http_worker_count(3, false), 3);
    }

    #[tokio::test]
    async fn all_role_component_graph_matches_single_process_wiring() {
        let registry = role_registry(ServeRole::All).await;
        registry
            .validate()
            .expect("all-role runtime component graph should validate");
        assert_component_names(
            &registry,
            vec![
                aster_forge_tasks::BACKGROUND_TASKS_COMPONENT,
                crate::components::TASK_CONSUMERS_COMPONENT,
                crate::components::SCHEDULED_TASKS_COMPONENT,
                aster_forge_mail::MAIL_OUTBOX_COMPONENT,
                crate::components::ACCOUNT_FLOWS_COMPONENT,
                aster_forge_audit::AUDIT_COMPONENT,
                aster_forge_runtime::DATABASE_COMPONENT,
                "process_role",
            ],
        );
        assert_database_dependencies(
            &registry,
            vec![
                aster_forge_tasks::BACKGROUND_TASKS_COMPONENT.to_string(),
                crate::components::TASK_CONSUMERS_COMPONENT.to_string(),
                crate::components::SCHEDULED_TASKS_COMPONENT.to_string(),
                aster_forge_mail::MAIL_OUTBOX_COMPONENT.to_string(),
                crate::components::ACCOUNT_FLOWS_COMPONENT.to_string(),
                aster_forge_audit::AUDIT_COMPONENT.to_string(),
            ],
        );
    }

    #[tokio::test]
    async fn api_role_drops_task_consumers_from_the_graph() {
        let registry = role_registry(ServeRole::Api).await;
        registry
            .validate()
            .expect("api-role runtime component graph should validate");
        let names = component_names(&registry);
        for component in [
            crate::components::TASK_CONSUMERS_COMPONENT,
            crate::components::SCHEDULED_TASKS_COMPONENT,
            aster_forge_mail::MAIL_OUTBOX_COMPONENT,
        ] {
            assert!(
                !names.contains(&component),
                "api role must not register {component}: {names:?}"
            );
        }
        assert_database_dependencies(
            &registry,
            vec![
                aster_forge_tasks::BACKGROUND_TASKS_COMPONENT.to_string(),
                crate::components::ACCOUNT_FLOWS_COMPONENT.to_string(),
                aster_forge_audit::AUDIT_COMPONENT.to_string(),
            ],
        );
    }

    #[tokio::test]
    async fn worker_role_component_graph_keeps_consumers_without_product_api_components() {
        let registry = role_registry(ServeRole::Worker).await;
        registry
            .validate()
            .expect("worker-role runtime component graph should validate");
        let names = component_names(&registry);
        for component in [
            crate::components::TASK_CONSUMERS_COMPONENT,
            crate::components::SCHEDULED_TASKS_COMPONENT,
        ] {
            assert!(
                names.contains(&component),
                "worker role must consume tasks: {names:?}"
            );
        }
        assert_database_dependencies(
            &registry,
            vec![
                aster_forge_tasks::BACKGROUND_TASKS_COMPONENT.to_string(),
                crate::components::TASK_CONSUMERS_COMPONENT.to_string(),
                crate::components::SCHEDULED_TASKS_COMPONENT.to_string(),
                aster_forge_mail::MAIL_OUTBOX_COMPONENT.to_string(),
                crate::components::ACCOUNT_FLOWS_COMPONENT.to_string(),
                aster_forge_audit::AUDIT_COMPONENT.to_string(),
            ],
        );
    }

    #[tokio::test]
    async fn maintenance_component_registers_shutdown_phase_without_task_definitions() {
        let state = actix_web::web::Data::new(crate::runtime::test_support::setup_state().await);
        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();
        registry.register_bundle(crate::runtime::tasks::maintenance_component(state));

        let descriptor = registry
            .descriptor(aster_forge_tasks::BACKGROUND_TASKS_COMPONENT)
            .expect("maintenance component should keep the shared tasks name");
        assert_eq!(descriptor.shutdown.len(), 1);
        assert_eq!(
            descriptor.shutdown[0].phase_name,
            aster_forge_tasks::BACKGROUND_TASKS_SHUTDOWN_PHASE
        );
    }

    async fn role_registry(role: ServeRole) -> aster_forge_runtime::RuntimeComponentRegistry {
        let (state, flow_worker) = crate::runtime::test_support::setup_state_and_flow_worker(
            crate::runtime::test_support::connect_in_memory().await,
            std::sync::Arc::new(crate::config::Config::default()),
        )
        .await;
        let components =
            super::RoleComponents::new(&actix_web::web::Data::new(state), flow_worker, role)
                .expect("the role's components should build");
        let mut registry = aster_forge_runtime::RuntimeComponentRegistry::new();
        registry.register_bundle(components);
        registry
    }

    fn component_names(
        registry: &aster_forge_runtime::RuntimeComponentRegistry,
    ) -> Vec<&'static str> {
        registry
            .descriptors()
            .iter()
            .map(|descriptor| descriptor.name)
            .collect()
    }

    fn assert_component_names(
        registry: &aster_forge_runtime::RuntimeComponentRegistry,
        expected: Vec<&'static str>,
    ) {
        assert_eq!(component_names(registry), expected);
    }

    fn assert_database_dependencies(
        registry: &aster_forge_runtime::RuntimeComponentRegistry,
        expected: Vec<String>,
    ) {
        assert_eq!(
            registry
                .descriptor(aster_forge_runtime::DATABASE_COMPONENT)
                .expect("database component should be registered")
                .dependencies,
            expected
        );
    }
}
