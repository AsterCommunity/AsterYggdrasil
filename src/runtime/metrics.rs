//! Runtime metrics recorder initialization.
//!
//! Provider assembly and validation live in Forge
//! ([`aster_forge_metrics::ObservabilityConfig::create_provider`]); this module
//! only wraps the Forge provider into the instance-owned recorder used across
//! the application.

use aster_forge_metrics::ObservabilityConfig;
use aster_yggdrasil_metrics::SharedMetricsRecorder;

use crate::errors::{AsterError, Result};

/// Creates one recorder from the startup configuration.
///
/// The Forge provider is instance-owned: the Prometheus export path reads it from
/// the recorder (`MetricsRecorder::forge_recorder().provider()`), and no global SDK
/// provider is installed. The product recorder registers Yggdrasil's domain
/// instruments on the same provider as Forge's infrastructure instruments.
pub fn create_metrics_recorder(
    config: &ObservabilityConfig,
    instance_id: &str,
    role: &str,
) -> Result<SharedMetricsRecorder> {
    if config.prometheus.enabled && !cfg!(feature = "metrics") {
        tracing::warn!("Prometheus is configured but this build lacks the metrics feature");
    }
    if config.otlp_metrics.enabled && !cfg!(feature = "otlp-metrics") {
        tracing::warn!("OTLP metrics are configured but this build lacks the otlp-metrics feature");
    }
    let provider =
        crate::config::metrics::create_provider(config, instance_id, role).map_err(|error| {
            AsterError::config_error(format!("failed to configure observability: {error}"))
        })?;
    if !provider.enabled() {
        return Ok(aster_yggdrasil_metrics::NoopMetrics::arc());
    }
    aster_yggdrasil_metrics::create_metrics_recorder(provider).map_err(|error| {
        AsterError::internal_error(format!("failed to initialize metrics recorder: {error}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(feature = "metrics", feature = "otlp-metrics"))]
    use actix_web::web;
    use actix_web::{App, http::StatusCode, test as actix_test};

    /// Production shape: the HTTP component registers one process-wide
    /// checker (api/http.rs); tests that mount the scrape route do the same.
    #[cfg(feature = "metrics")]
    fn scrape_auth_data(
        config: &aster_forge_metrics::MetricsBasicAuthConfig,
    ) -> web::Data<aster_forge_middleware::metrics_auth::actix::MetricsBasicAuth> {
        web::Data::new(
            aster_forge_middleware::metrics_auth::actix::MetricsBasicAuth::new(
                config.clone(),
                crate::api::routes::health::METRICS_REALM,
            ),
        )
    }

    fn test_frontend() -> actix_web::web::Data<crate::api::routes::frontend::FrontendSite> {
        actix_web::web::Data::new(crate::api::routes::frontend::FrontendSite::embedded())
    }

    #[actix_web::test]
    async fn disabled_metrics_leave_health_up_and_scrape_unavailable() {
        let config = ObservabilityConfig::default();
        assert!(
            create_metrics_recorder(&config, "test-instance", "all")
                .unwrap()
                .forge_recorder()
                .provider()
                .is_none()
        );

        let rate_limits = crate::runtime::test_support::default_ip_rate_limits().await;
        let app = actix_test::init_service(App::new().configure(|cfg| {
            crate::api::configure(cfg, &config, &test_frontend(), &rate_limits);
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

    #[test]
    fn uncompiled_exporters_do_not_start_or_validate_inactive_settings() {
        let mut config = ObservabilityConfig::default();
        config.prometheus.enabled = !cfg!(feature = "metrics");
        config.otlp_metrics.enabled = !cfg!(feature = "otlp-metrics");
        config.otlp_metrics.endpoint = "not an endpoint".into();
        assert!(
            create_metrics_recorder(&config, "test-instance", "all")
                .unwrap()
                .forge_recorder()
                .provider()
                .is_none()
        );
    }

    #[cfg(feature = "metrics")]
    #[actix_web::test]
    async fn configured_prometheus_route_exports_metrics_and_environment() {
        let mut config = ObservabilityConfig {
            environment: "staging".into(),
            ..ObservabilityConfig::default()
        };
        config.prometheus.enabled = true;
        let recorder = create_metrics_recorder(&config, "test-instance", "all").unwrap();
        recorder
            .forge_recorder()
            .record_http_request("GET", "http", "/health", 200, 0.01);
        let rate_limits = crate::runtime::test_support::default_ip_rate_limits().await;
        let app = actix_test::init_service(
            App::new()
                .app_data(web::Data::new(
                    recorder.forge_recorder().provider().unwrap(),
                ))
                .app_data(scrape_auth_data(&Default::default()))
                .configure(|cfg| {
                    crate::api::configure(cfg, &config, &test_frontend(), &rate_limits)
                }),
        )
        .await;
        let req = actix_test::TestRequest::get()
            .uri("/health/metrics")
            .to_request();
        let response = actix_test::call_service(&app, req).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = actix_test::read_body(response).await;
        let exposition = std::str::from_utf8(&body).unwrap();
        assert!(exposition.contains("deployment_environment_name=\"staging\""));
        assert!(exposition.contains("service_name=\"asteryggdrasil\""));
        assert!(exposition.contains("service_namespace=\"com.astercosm.yggdrasil\""));
        assert!(exposition.contains("service_instance_id=\"test-instance\""));
        assert!(exposition.contains("aster_role=\"all\""));
        assert!(
            exposition.contains(&format!(
                "aster_metrics_schema_version=\"{}\"",
                aster_forge_metrics::METRICS_PROFILE_VERSION
            )),
            "exposition must carry the Forge profile schema token"
        );
        crate::runtime::shutdown::shutdown_metrics(&recorder)
            .await
            .unwrap();
    }

    #[cfg(feature = "otlp-metrics")]
    #[test]
    fn invalid_active_otlp_config_fails_without_echoing_credentials() {
        let mut config = ObservabilityConfig::default();
        config.otlp_metrics.enabled = true;
        config.otlp_metrics.timeout_seconds = config.otlp_metrics.interval_seconds + 1;
        config
            .otlp_metrics
            .headers
            .insert("Authorization".into(), "Bearer test-secret".into());
        let error = create_metrics_recorder(&config, "test-instance", "all")
            .err()
            .unwrap();
        assert!(error.message().contains("observability"));
        assert!(!error.message().contains("test-secret"));
    }

    #[cfg(feature = "otlp-metrics")]
    #[actix_web::test]
    async fn otlp_push_works_independently_of_the_prometheus_route() {
        use actix_web::{HttpResponse, HttpServer};
        use std::{net::TcpListener, time::Duration};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1/metrics", listener.local_addr().unwrap());
        let (send, mut received) = tokio::sync::mpsc::unbounded_channel();
        let server = HttpServer::new(move || {
            let send = send.clone();
            App::new().route(
                "/v1/metrics",
                web::post().to(move |body: web::Bytes| {
                    let send = send.clone();
                    async move {
                        drop(send.send(body));
                        HttpResponse::Ok().finish()
                    }
                }),
            )
        })
        .workers(1)
        .disable_signals()
        .listen(listener)
        .unwrap()
        .run();
        let handle = server.handle();
        let task = actix_web::rt::spawn(server);

        // In a combined build, verify the second exporter does not disable OTLP.
        for prometheus in [false, true] {
            if prometheus && !cfg!(feature = "metrics") {
                continue;
            }
            let mut config = ObservabilityConfig {
                environment: format!("otlp-test-{prometheus}"),
                ..ObservabilityConfig::default()
            };
            config.prometheus.enabled = prometheus;
            config.otlp_metrics.enabled = true;
            config.otlp_metrics.endpoint = endpoint.clone();
            let recorder = create_metrics_recorder(&config, "test-instance", "all").unwrap();
            let provider = recorder.forge_recorder().provider().unwrap();
            assert!(provider.enabled());
            recorder
                .forge_recorder()
                .record_http_request("GET", "http", "/health", 200, 0.01);
            provider.force_flush(Duration::from_secs(6)).await.unwrap();
            let body = tokio::time::timeout(Duration::from_secs(2), received.recv())
                .await
                .unwrap()
                .unwrap();
            assert!(
                body.windows(config.environment.len())
                    .any(|bytes| bytes == config.environment.as_bytes())
            );
            // The OTLP Resource must carry the product namespace and the Forge
            // profile schema token (issue #21 acceptance).
            for identity_marker in [
                "com.astercosm.yggdrasil",
                aster_forge_metrics::METRICS_PROFILE_VERSION,
            ] {
                assert!(
                    body.windows(identity_marker.len())
                        .any(|bytes| bytes == identity_marker.as_bytes()),
                    "OTLP payload must carry {identity_marker}"
                );
            }

            let app = App::new().app_data(web::Data::new(provider.clone()));
            #[cfg(feature = "metrics")]
            let app = app.app_data(scrape_auth_data(&Default::default()));
            let rate_limits = crate::runtime::test_support::default_ip_rate_limits().await;
            let app = actix_test::init_service(app.configure(|cfg| {
                crate::api::configure(cfg, &config, &test_frontend(), &rate_limits)
            }))
            .await;
            let request = actix_test::TestRequest::get()
                .uri("/health/metrics")
                .to_request();
            let expected = if prometheus {
                StatusCode::OK
            } else {
                StatusCode::NOT_FOUND
            };
            assert_eq!(
                actix_test::call_service(&app, request).await.status(),
                expected
            );
            crate::runtime::shutdown::shutdown_metrics(&recorder)
                .await
                .unwrap();
            while received.try_recv().is_ok() {}
        }

        handle.stop(true).await;
        task.await.unwrap().unwrap();
    }
    #[cfg(feature = "metrics")]
    #[actix_web::test]
    async fn product_events_from_state_reach_the_prometheus_provider() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        use aster_forge_auth::sessions::Actor;
        use aster_yggdrasil_model::types::permission::capability;
        use aster_yggdrasil_model::types::user::UserRole;
        use aster_yggdrasil_protocol::YggdrasilTokenReq;

        use crate::runtime::role::{RoleHealth, ServeRole};
        use crate::services::auth::captcha::{self, CaptchaRequirement};
        use crate::services::auth::local::sign_in_with_password;
        use crate::services::ops::audit::AuditRequestInfo;
        use crate::services::texture::texture_blob_by_hash;
        use crate::services::user::ban::{
            CreateUserBanInput, create_user_ban, ensure_user_not_banned,
        };
        use crate::services::yggdrasil::{has_joined, validate};

        fn assert_series(body: &str, selector: &str, value: &str) {
            let selector = selector.strip_suffix('}').unwrap_or(selector);
            let prefixes = if selector.contains('{') {
                [format!("{selector},"), format!("{selector}}}")]
            } else {
                [format!("{selector}{{"), format!("{selector} ")]
            };
            let suffixes = [format!("}} {value}"), format!(" {value}")];
            assert!(
                body.lines().any(|line| {
                    prefixes.iter().any(|prefix| line.starts_with(prefix))
                        && suffixes.iter().any(|suffix| line.ends_with(suffix))
                }),
                "missing {selector} = {value} in {body}"
            );
        }

        let mut config = crate::config::Config::default();
        config.observability.prometheus.enabled = true;
        let config = Arc::new(config);
        let recorder =
            create_metrics_recorder(&config.observability, "state-test-instance", "all").unwrap();
        let database =
            crate::runtime::test_support::connect_in_memory_with_metrics(&recorder).await;
        let state = crate::runtime::test_support::setup_state_with_metrics(
            database,
            config,
            recorder.clone(),
        )
        .await;

        let challenge = captcha::issue_challenge(&state)
            .await
            .expect("the test captcha challenge should issue");
        assert!(!challenge.challenge_id.is_empty());
        captcha::verify_if_required(&state, CaptchaRequirement::Login, None, None)
            .await
            .expect("disabled captcha policy passes without a proof");

        assert!(
            !state
                .texture_storage()
                .exists("textures/aa/none.png")
                .await
                .unwrap()
        );
        assert!(
            aster_yggdrasil_texture_storage::TextureStore::metadata(
                state.texture_storage().as_ref(),
                "textures/aa/none.png"
            )
            .await
            .is_err()
        );

        let absent_hash = "ab".repeat(32);
        assert!(
            texture_blob_by_hash(&state, &absent_hash)
                .await
                .unwrap()
                .is_none()
        );

        assert!(
            validate(
                &state,
                YggdrasilTokenReq {
                    access_token: "not-a-token".to_string(),
                    client_token: None,
                }
            )
            .await
            .is_err()
        );
        assert!(
            has_joined(
                &state,
                "probe-player",
                "probe-server",
                None,
                AuditRequestInfo {
                    ip_address: None,
                    user_agent: None,
                }
            )
            .await
            .unwrap()
            .is_none()
        );

        let account = crate::runtime::test_support::create_account(
            &state,
            "probe-user",
            "probe-user@example.test",
            UserRole::User,
        )
        .await;
        let request = crate::runtime::test_support::client_request();
        let checked = crate::runtime::test_support::source_checked(&state, &request);
        assert!(
            sign_in_with_password(&state, "probe-user", "wrong-password", checked, &request)
                .await
                .is_err()
        );
        let checked = crate::runtime::test_support::source_checked(&state, &request);
        sign_in_with_password(
            &state,
            "probe-user",
            crate::runtime::test_support::TEST_ACCOUNT_PASSWORD,
            checked,
            &request,
        )
        .await
        .expect("the correct password signs in");

        let target = crate::runtime::test_support::create_account(
            &state,
            "ban-target",
            "ban-target@example.test",
            UserRole::User,
        )
        .await;
        create_user_ban(
            &state,
            Actor::Offline,
            CreateUserBanInput {
                target_user_id: target.id(),
                scopes: vec![capability::texture::UPLOAD],
                reason: "metrics probe".to_string(),
                public_reason: None,
                admin_note: None,
                starts_at: None,
                expires_at: None,
            },
        )
        .await
        .expect("the probe ban should be created");
        assert!(
            ensure_user_not_banned(&state, target.id(), capability::texture::UPLOAD)
                .await
                .is_err()
        );
        assert_eq!(account.username(), "probe-user");

        let data = web::Data::new(state);
        let initialized = Arc::new(AtomicBool::new(false));
        let role = RoleHealth {
            role: ServeRole::Api,
            consumers: Vec::new(),
            scheduled: Vec::new(),
            shutdown: tokio_util::sync::CancellationToken::new(),
            initialized: Arc::clone(&initialized),
        };
        assert_eq!(
            crate::api::routes::health::ready(data.clone(), Some(web::Data::new(role.clone())))
                .await
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        initialized.store(true, Ordering::Release);
        assert_eq!(
            crate::api::routes::health::ready(data, Some(web::Data::new(role)))
                .await
                .status(),
            StatusCode::OK
        );

        let provider = recorder.forge_recorder().provider().unwrap();
        let body = provider
            .export_prometheus(std::time::Duration::from_secs(1))
            .await
            .unwrap();
        let ban_scope_id = capability::texture::UPLOAD;
        let ban_scope = ban_scope_id.as_str();
        for (selector, value) in [
            (
                "aster_yggdrasil_captcha_events_total{event=\"challenge\",status=\"issued\"}",
                "1",
            ),
            (
                "aster_yggdrasil_captcha_events_total{event=\"verify\",status=\"passed\"}",
                "1",
            ),
            (
                "aster_yggdrasil_texture_storage_operations_total{driver=\"local\",operation=\"exists\",status=\"success\"}",
                "1",
            ),
            (
                "aster_yggdrasil_texture_storage_operations_total{driver=\"local\",operation=\"metadata\",status=\"not_found\"}",
                "1",
            ),
            (
                "aster_yggdrasil_cache_events_total{cache=\"texture_blob_lookup\",result=\"miss\"}",
                "1",
            ),
            (
                "aster_yggdrasil_protocol_events_total{action=\"validate\",outcome=\"invalid_token\"}",
                "1",
            ),
            (
                "aster_yggdrasil_protocol_events_total{action=\"has_joined\",outcome=\"no_match\"}",
                "1",
            ),
            (
                "aster_auth_events_total{action=\"login\",reason=\"invalid_credentials\",status=\"failure\"}",
                "1",
            ),
            (
                "aster_auth_events_total{action=\"login\",reason=\"ok\",status=\"success\"}",
                "1",
            ),
            ("aster_runtime_ready", "1"),
        ] {
            assert_series(&body, selector, value);
        }
        assert_series(
            &body,
            &format!("aster_yggdrasil_ban_rejections_total{{scope=\"{ban_scope}\"}}"),
            "1",
        );

        crate::runtime::shutdown::shutdown_metrics(&recorder)
            .await
            .unwrap();
    }

    #[cfg(feature = "metrics")]
    #[actix_web::test]
    async fn basic_auth_gates_the_scrape_route() {
        use actix_web::http::header;
        use base64::{Engine, prelude::BASE64_STANDARD};

        fn basic(user: &str, password: &str) -> String {
            format!(
                "Basic {}",
                BASE64_STANDARD.encode(format!("{user}:{password}"))
            )
        }

        let state = crate::runtime::test_support::setup_state().await;
        let config = ObservabilityConfig {
            prometheus: aster_forge_metrics::PrometheusSettings {
                enabled: true,
                basic_auth: Some(aster_forge_metrics::MetricsBasicAuthConfig {
                    enabled: true,
                    username: "prometheus".to_owned(),
                    password_hash: aster_forge_crypto::hash_password(
                        "scrape-pass",
                        &aster_forge_crypto::PasswordHashPolicy::default(),
                    )
                    .unwrap(),
                }),
            },
            ..ObservabilityConfig::default()
        };
        let recorder = create_metrics_recorder(&config, "test-instance", "all").unwrap();
        let rate_limits = crate::runtime::test_support::default_ip_rate_limits().await;
        let app = actix_test::init_service(
            App::new()
                .app_data(web::Data::new(state))
                .app_data(web::Data::new(
                    recorder.forge_recorder().provider().unwrap(),
                ))
                .app_data(scrape_auth_data(
                    config.prometheus.basic_auth.as_ref().unwrap(),
                ))
                .configure(|cfg| {
                    crate::api::configure(cfg, &config, &test_frontend(), &rate_limits)
                }),
        )
        .await;

        // Every rejected shape: empty 401, challenge header, no caching.
        for header_value in [
            None,
            Some("Bearer jwt".to_owned()),
            Some("Basic".to_owned()),
            Some("Basic ".to_owned()),
            Some("Basic !!".to_owned()),
            Some("Basic Og==".to_owned()),
            Some(format!("Basic {}", BASE64_STANDARD.encode("no-colon"))),
            Some(format!(
                "Basic {}",
                BASE64_STANDARD.encode([0xff, b':', b'x'])
            )),
            Some(basic("prometheus", "wrong-pass")),
            Some(basic("other", "scrape-pass")),
        ] {
            let mut request = actix_test::TestRequest::get().uri("/health/metrics");
            if let Some(value) = header_value {
                request = request.insert_header((header::AUTHORIZATION, value));
            }
            let response = actix_test::call_service(&app, request.to_request()).await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert_eq!(
                response.headers().get(header::WWW_AUTHENTICATE).unwrap(),
                "Basic realm=\"AsterYggdrasil metrics\", charset=\"UTF-8\""
            );
            assert_eq!(
                response.headers().get(header::CACHE_CONTROL).unwrap(),
                "no-store"
            );
            assert!(actix_test::read_body(response).await.is_empty());
        }

        // Valid credentials submitted twice in one request are rejected.
        let value = basic("prometheus", "scrape-pass");
        let duplicate = actix_test::TestRequest::get()
            .uri("/health/metrics")
            .append_header((header::AUTHORIZATION, value.clone()))
            .append_header((header::AUTHORIZATION, value))
            .to_request();
        let response = actix_test::call_service(&app, duplicate).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(actix_test::read_body(response).await.is_empty());

        // Mixed-case scheme succeeds; success responses are not cacheable.
        let valid = actix_test::TestRequest::get()
            .uri("/health/metrics")
            .insert_header((
                header::AUTHORIZATION,
                format!("bAsIc {}", BASE64_STANDARD.encode("prometheus:scrape-pass")),
            ))
            .to_request();
        let response = actix_test::call_service(&app, valid).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/plain; version=0.0.4; charset=utf-8"
        );
        assert!(!actix_test::read_body(response).await.is_empty());

        // Authentication stays scoped to the scrape route.
        let health = actix_test::call_service(
            &app,
            actix_test::TestRequest::get().uri("/health").to_request(),
        )
        .await;
        assert_eq!(health.status(), StatusCode::OK);

        crate::runtime::shutdown::shutdown_metrics(&recorder)
            .await
            .unwrap();
    }
}
