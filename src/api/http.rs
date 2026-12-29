//! HTTP runtime component construction.
//!
//! This module owns the Actix server assembly for the product API layer. The
//! runtime entrypoint provides already prepared state and runtime handles, while
//! this module turns them into the Forge service component consumed by
//! `AsterRuntime`.

use std::io;

use actix_web::body::MessageBody;
use actix_web::dev::{ServiceFactory, ServiceRequest, ServiceResponse};
use actix_web::error::JsonPayloadError;
use actix_web::{App, Error, HttpRequest, HttpServer, middleware, web};
use aster_forge_runtime::{
    RuntimeComponentKind, RuntimeServiceComponent, TryRuntimeComponentWithShutdown,
};
use aster_forge_utils::net::TrustedProxies;
use tokio_util::sync::CancellationToken;

/// Default JSON request body size limit in bytes (1 MiB), matching AsterDrive.
const JSON_BODY_LIMIT: usize = 1024 * 1024;

/// Maps JSON payload failures onto the product's error envelope: every
/// `web::Json` route answers malformed bodies with the same
/// `request.malformed` code instead of actix's bare-text default, keeping the
/// documented API contract uniform across extractors.
fn json_payload_error_handler(error: JsonPayloadError, _req: &HttpRequest) -> Error {
    let detail = match &error {
        JsonPayloadError::ContentType => "request content type must be application/json",
        JsonPayloadError::Serialize(_) => "request could not be serialized",
        JsonPayloadError::OverflowKnownLength { .. }
        | JsonPayloadError::Overflow { .. }
        | JsonPayloadError::Deserialize(_)
        | JsonPayloadError::Payload(_)
        | _ => "malformed JSON request body",
    };
    crate::errors::AsterError::validation_error_code(
        crate::api::error_code::AsterErrorCode::RequestMalformed,
        detail,
    )
    .into()
}

/// Configuration needed to build the HTTP service component.
pub struct HttpRuntimeConfig<'a> {
    /// Bind host.
    pub host: &'a str,
    /// Bind port.
    pub port: u16,
    /// Actix worker count.
    pub workers: usize,
    /// Drain budget for in-flight requests, in seconds.
    ///
    /// Currently shares `worker.drain_timeout_secs` with the background-task
    /// drain (issue #11). They bound different lifecycles — in-flight HTTP
    /// requests vs. background task drain — so if a deployment ever needs to
    /// tune them independently, split this into its own
    /// `http_shutdown_timeout_secs` field instead of stretching both.
    pub shutdown_timeout_secs: u64,
}

/// Builds the HTTP runtime component used by the product entrypoint.
///
/// Every role binds the listener: worker processes still answer health probes
/// for orchestrators. Roles that do not serve the API mount only the health
/// scope, and the role's [`crate::runtime::role::RoleHealth`] feeds both probes.
pub fn http_component(
    config: HttpRuntimeConfig<'_>,
    state: web::Data<crate::runtime::AppState>,
    metrics_data: web::Data<dyn aster_forge_metrics::MetricsRecorder>,
    mut role_health: crate::runtime::role::RoleHealth,
) -> TryRuntimeComponentWithShutdown<
    RuntimeServiceComponent<actix_web::dev::Server>,
    impl FnOnce(CancellationToken) -> io::Result<RuntimeServiceComponent<actix_web::dev::Server>>,
    io::Error,
> {
    aster_forge_runtime::try_runtime_component_with_shutdown(move |shutdown_token| {
        role_health.shutdown = shutdown_token.clone();
        build_http_service_component(config, state, shutdown_token, metrics_data, role_health)
    })
}

/// The product's app with its middleware stack: the one stack production and the integration
/// tests serve through.
///
/// Request observability follows AsterDrive: Prometheus metrics and request IDs. The product
/// [`crate::api::middleware::request_log::RequestResultLog`] writes one DEBUG completion event per
/// `/api/*` request inside the request-id span; health probes and static assets stay silent (the
/// contract is in `developer-docs/*/architecture/logging.md`). actix's `Logger::default()` is
/// not used: it would emit an INFO line for every asset request, and the embedded frontend's
/// service-worker prefetch makes that pure noise.
pub fn product_app(
    trusted_proxies: TrustedProxies,
) -> App<
    impl ServiceFactory<
        ServiceRequest,
        Config = (),
        Response = ServiceResponse<impl MessageBody>,
        Error = actix_web::Error,
        InitError = (),
    >,
> {
    App::new()
        .app_data(
            web::JsonConfig::default()
                .limit(JSON_BODY_LIMIT)
                .error_handler(json_payload_error_handler),
        )
        .wrap(middleware::Compress::default())
        .wrap(crate::api::middleware::request_log::RequestResultLog)
        .wrap(aster_forge_middleware::request_id::actix::RequestIdMiddleware)
        .wrap(crate::api::middleware::cors::RuntimeCors)
        .wrap(aster_forge_middleware::security_headers::actix::default_headers())
        .wrap(aster_forge_middleware::metrics::actix::MetricsMiddleware)
        // Outermost: every inner layer (rate limits, handlers, audit) reads the one
        // `ClientAddress` this resolves from the trusted proxies.
        .wrap(
            aster_forge_middleware::client_ip::actix::ClientAddressMiddleware::new(trusted_proxies),
        )
}

fn configure_product_api(
    cfg: &mut web::ServiceConfig,
    observability: &aster_forge_metrics::ObservabilityConfig,
    frontend: &web::Data<crate::api::routes::frontend::FrontendSite>,
    rate_limits: &crate::api::middleware::rate_limit::IpRateLimits,
    role: crate::runtime::role::ServeRole,
) {
    if role.serves_api() {
        crate::api::configure(cfg, observability, frontend, rate_limits);
    } else {
        cfg.service(crate::api::routes::health::routes(observability));
    }
}

#[cfg(feature = "metrics")]
fn prometheus_provider_data(
    metrics_data: &web::Data<dyn aster_forge_metrics::MetricsRecorder>,
    prometheus_enabled: bool,
) -> Option<web::Data<aster_forge_metrics::MetricsProvider>> {
    prometheus_enabled
        .then(|| metrics_data.provider())
        .flatten()
        .map(web::Data::new)
}

fn build_http_service_component(
    config: HttpRuntimeConfig<'_>,
    state: web::Data<crate::runtime::AppState>,
    shutdown_token: CancellationToken,
    metrics_data: web::Data<dyn aster_forge_metrics::MetricsRecorder>,
    role_health: crate::runtime::role::RoleHealth,
) -> io::Result<RuntimeServiceComponent<actix_web::dev::Server>> {
    let shutdown_data = web::Data::new(shutdown_token.clone());
    let role_health = web::Data::new(role_health);
    let role = role_health.role;
    let observability = state.config().observability.clone();
    let trusted_proxies = state.config().network_trust.trusted_proxies.clone();
    // Only roles that serve the API mount the frontend; workers must not fail
    // to start (and lose their health probes) over a directory they never use.
    let frontend = web::Data::new(if role.serves_api() {
        crate::api::routes::frontend::FrontendSite::from_config(&state.config().frontend)
            .map_err(io::Error::other)?
    } else {
        crate::api::routes::frontend::FrontendSite::embedded()
    });
    // One scrape-auth checker per process, shared by all HTTP workers and
    // independent of login's Argon2 work budget.
    #[cfg(feature = "metrics")]
    let metrics_auth = web::Data::new(
        aster_forge_middleware::metrics_auth::actix::MetricsBasicAuth::new(
            observability
                .prometheus
                .basic_auth
                .clone()
                .unwrap_or_default(),
            crate::api::routes::health::METRICS_REALM,
        ),
    );
    let server = HttpServer::new(move || {
        // The Prometheus export resource reads the instance-owned Forge provider
        // from app data. Only inject it when the pull exporter is configured.
        let app = product_app(trusted_proxies.clone());
        #[cfg(feature = "metrics")]
        let app = match prometheus_provider_data(&metrics_data, observability.prometheus.enabled) {
            Some(provider) => app.app_data(provider),
            None => app,
        };
        #[cfg(feature = "metrics")]
        let app = app.app_data(metrics_auth.clone());
        app.app_data(state.clone())
            .app_data(shutdown_data.clone())
            .app_data(metrics_data.clone())
            .app_data(role_health.clone())
            .configure(|cfg| {
                configure_product_api(cfg, &observability, &frontend, state.ip_rate_limits(), role)
            })
    })
    .workers(config.workers)
    .bind((config.host, config.port))?
    .shutdown_timeout(config.shutdown_timeout_secs)
    .disable_signals()
    .run();
    let handle = server.handle();
    let shutdown_timeout_secs = config.shutdown_timeout_secs;
    Ok(RuntimeServiceComponent::new(
        "http",
        RuntimeComponentKind::Core,
        server,
        shutdown_token,
        move || async move {
            tracing::info!(
                shutdown_timeout_secs,
                "stopping http server and draining in-flight requests"
            );
            handle.stop(true).await;
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::configure_product_api;
    use crate::runtime::role::ServeRole;
    use actix_web::{App, http::StatusCode, test as actix_test};

    #[actix_web::test]
    async fn configured_http_api_keeps_scrape_route_disabled_by_default() {
        let rate_limits = crate::runtime::test_support::default_ip_rate_limits().await;
        let app = actix_test::init_service(App::new().configure(|cfg| {
            configure_product_api(
                cfg,
                &crate::config::Config::default().observability,
                &actix_web::web::Data::new(crate::api::routes::frontend::FrontendSite::embedded()),
                &rate_limits,
                ServeRole::All,
            )
        }))
        .await;

        for (uri, expected) in [
            ("/health", StatusCode::OK),
            ("/health/metrics", StatusCode::NOT_FOUND),
        ] {
            let request = actix_test::TestRequest::get().uri(uri).to_request();
            assert_eq!(
                actix_test::call_service(&app, request).await.status(),
                expected
            );
        }
    }

    #[actix_web::test]
    async fn worker_role_mounts_only_the_health_scope() {
        let rate_limits = crate::runtime::test_support::default_ip_rate_limits().await;
        let app = actix_test::init_service(App::new().configure(|cfg| {
            configure_product_api(
                cfg,
                &crate::config::Config::default().observability,
                &actix_web::web::Data::new(crate::api::routes::frontend::FrontendSite::embedded()),
                &rate_limits,
                ServeRole::Worker,
            )
        }))
        .await;

        for (uri, expected) in [
            ("/health", StatusCode::OK),
            // Product surfaces must be absent from a worker-only process.
            ("/api/v1/me", StatusCode::NOT_FOUND),
            ("/.well-known/openid-configuration", StatusCode::NOT_FOUND),
            ("/textures/anything", StatusCode::NOT_FOUND),
            // The embedded frontend must not be served to probe traffic.
            ("/", StatusCode::NOT_FOUND),
            ("/assets/some-chunk.js", StatusCode::NOT_FOUND),
            ("/sw.js", StatusCode::NOT_FOUND),
        ] {
            let request = actix_test::TestRequest::get().uri(uri).to_request();
            assert_eq!(
                actix_test::call_service(&app, request).await.status(),
                expected,
                "worker role route matrix for {uri}"
            );
        }
    }

    #[cfg(feature = "metrics")]
    #[test]
    fn prometheus_provider_data_is_injected_only_when_scraping_is_enabled() {
        use super::prometheus_provider_data;
        use aster_forge_metrics::{
            InfrastructureMetricsRecorder, MetricsProvider, MetricsRecorder,
        };
        use std::sync::Arc;

        let provider = MetricsProvider::builder()
            .with_prometheus()
            .unwrap()
            .build()
            .unwrap();
        let recorder: Arc<dyn MetricsRecorder> =
            Arc::new(InfrastructureMetricsRecorder::new(provider).unwrap());
        let metrics_data = actix_web::web::Data::from(recorder);

        assert!(prometheus_provider_data(&metrics_data, false).is_none());
        assert!(
            prometheus_provider_data(&metrics_data, true)
                .is_some_and(|provider| provider.enabled())
        );
    }
}
