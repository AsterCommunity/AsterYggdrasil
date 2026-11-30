//! Generic administrator API route registration.

use crate::api::middleware::{admin::RequireAdminOrScope, auth::JwtAuth, rate_limit};
use crate::config::{NetworkTrustConfig, RateLimitConfig};
use actix_web::middleware::Condition;
use actix_web::web;
use aster_forge_middleware::actix::rate_limit::RateLimit;
use aster_yggdrasil_model::types::permission::permission;

pub mod audit_logs;
pub mod avatars;
pub mod config;
pub mod external_auth;
pub mod overview;
pub mod profiles;
pub mod system_info;
pub mod tasks;
pub mod texture_library;
pub mod user_bans;
pub mod users;
pub mod yggdrasil;

pub use audit_logs::list_audit_logs;
pub use avatars::get_user_avatar;
pub use config::{
    config_schema, config_template_variables, delete_config, execute_config_action, get_config,
    list_config, set_config,
};
pub use external_auth::{
    create_external_auth_provider, delete_external_auth_provider, get_external_auth_provider,
    list_external_auth_provider_kinds, list_external_auth_providers, test_external_auth_provider,
    test_external_auth_provider_params, update_external_auth_provider,
};
pub use overview::get_overview;
pub use profiles::{
    delete_minecraft_profile, delete_minecraft_profile_texture, delete_minecraft_textures_by_hash,
    get_minecraft_profile, list_minecraft_profile_textures, list_minecraft_profiles,
    list_user_minecraft_profiles, rename_minecraft_profile,
};
pub use system_info::get_system_info;
pub use tasks::{cleanup_tasks, list_tasks, retry_task};
pub use texture_library::{
    accept_texture_library_report, approve_texture_library_texture, create_texture_library_tag,
    delete_texture_library_tag, delete_texture_library_texture, get_texture_library_report,
    get_texture_library_texture, list_texture_library_reports, list_texture_library_tags,
    list_texture_library_textures, reject_texture_library_report, reject_texture_library_texture,
    unpublish_texture_library_texture, update_texture_library_tag,
};
pub use user_bans::{
    create_user_ban, get_user_ban, list_user_ban_events, list_user_bans, revoke_user_ban,
    update_user_ban,
};
pub use users::{
    create_user, create_user_invitation, delete_user, get_user, list_user_invitations, list_users,
    revoke_user_invitation, revoke_user_sessions, update_user,
};
pub use yggdrasil::{
    create_session_forward_server, delete_session_forward_server, get_session_forward_server,
    list_session_forward_servers, update_session_forward_server,
};

/// Builds the `/admin` API scope: JWT-authenticated administration endpoints
/// grouped per operator scope (overview, config, audit logs, tasks, texture
/// library, users and bans, Minecraft profiles, external auth, session forward).
pub fn routes(
    rl: &RateLimitConfig,
    network_trust: &NetworkTrustConfig,
) -> impl actix_web::dev::HttpServiceFactory + use<> {
    let limiter = rate_limit::build_rate_limit(&rl.write, &network_trust.trusted_proxies);

    web::scope("/admin")
        .wrap(Condition::new(rl.enabled, RateLimit::new(&limiter)))
        .service(
            web::scope("")
                .wrap(JwtAuth)
                .service(
                    web::scope("/overview")
                        .wrap(RequireAdminOrScope::new(permission::admin::OVERVIEW))
                        .route("", web::get().to(get_overview)),
                )
                .service(
                    web::scope("/system-info")
                        .wrap(RequireAdminOrScope::new(permission::admin::OVERVIEW))
                        .route("", web::get().to(get_system_info)),
                )
                .service(
                    web::scope("/config")
                        .wrap(RequireAdminOrScope::new(permission::admin::SETTINGS))
                        .route("", web::get().to(list_config))
                        .route("/schema", web::get().to(config_schema))
                        .route(
                            "/template-variables",
                            web::get().to(config_template_variables),
                        )
                        .route("/{key}", web::get().to(get_config))
                        .route("/{key}", web::put().to(set_config))
                        .route("/{key}", web::delete().to(delete_config))
                        .route("/{key}/action", web::post().to(execute_config_action)),
                )
                .service(
                    web::scope("/audit-logs")
                        .wrap(RequireAdminOrScope::new(permission::admin::AUDIT))
                        .route("", web::get().to(list_audit_logs)),
                )
                .service(
                    web::scope("/tasks")
                        .wrap(RequireAdminOrScope::new(permission::admin::TASKS))
                        .route("", web::get().to(list_tasks))
                        .route("/cleanup", web::post().to(cleanup_tasks))
                        .route("/{id}/retry", web::post().to(retry_task)),
                )
                .service(
                    web::scope("/texture-library")
                        .wrap(RequireAdminOrScope::new(permission::admin::TEXTURE_LIBRARY))
                        .route("/reports", web::get().to(list_texture_library_reports))
                        .route(
                            "/reports/{report_id}",
                            web::get().to(get_texture_library_report),
                        )
                        .route(
                            "/reports/{report_id}/accept",
                            web::post().to(accept_texture_library_report),
                        )
                        .route(
                            "/reports/{report_id}/reject",
                            web::post().to(reject_texture_library_report),
                        )
                        .route("/tags", web::get().to(list_texture_library_tags))
                        .route("/tags", web::post().to(create_texture_library_tag))
                        .route("/textures", web::get().to(list_texture_library_textures))
                        .route(
                            "/textures/{texture_id}",
                            web::get().to(get_texture_library_texture),
                        )
                        .route(
                            "/textures/{texture_id}",
                            web::delete().to(delete_texture_library_texture),
                        )
                        .route(
                            "/rounds/{round_id}/approve",
                            web::post().to(approve_texture_library_texture),
                        )
                        .route(
                            "/rounds/{round_id}/reject",
                            web::post().to(reject_texture_library_texture),
                        )
                        .route(
                            "/rounds/{round_id}/unpublish",
                            web::post().to(unpublish_texture_library_texture),
                        )
                        .route(
                            "/tags/{tag_id}",
                            web::patch().to(update_texture_library_tag),
                        )
                        .route(
                            "/tags/{tag_id}",
                            web::delete().to(delete_texture_library_tag),
                        ),
                )
                .service(
                    web::scope("/users")
                        .wrap(RequireAdminOrScope::new(permission::admin::USERS))
                        .route("", web::get().to(list_users))
                        .route("", web::post().to(create_user))
                        .route("/invitations", web::get().to(list_user_invitations))
                        .route("/invitations", web::post().to(create_user_invitation))
                        .route(
                            "/invitations/{id}/revoke",
                            web::post().to(revoke_user_invitation),
                        )
                        .route("/{id}", web::get().to(get_user))
                        .route("/{id}/bans", web::post().to(create_user_ban))
                        .route("/{id}", web::patch().to(update_user))
                        .route("/{id}", web::delete().to(delete_user))
                        .route(
                            "/{id}/sessions/revoke",
                            web::post().to(revoke_user_sessions),
                        )
                        .route(
                            "/{user_id}/minecraft-profiles",
                            web::get().to(list_user_minecraft_profiles),
                        ),
                )
                .service(
                    web::scope("/user-bans")
                        .wrap(RequireAdminOrScope::new(permission::admin::USERS))
                        .route("", web::get().to(list_user_bans))
                        .route("/{ban_id}", web::get().to(get_user_ban))
                        .route("/{ban_id}", web::patch().to(update_user_ban))
                        .route("/{ban_id}/revoke", web::post().to(revoke_user_ban))
                        .route("/{ban_id}/events", web::get().to(list_user_ban_events)),
                )
                .service(
                    web::scope("/avatars")
                        .wrap(RequireAdminOrScope::new(permission::admin::USERS))
                        .route("/users/{id}/{size}", web::get().to(get_user_avatar)),
                )
                .service(
                    web::scope("/minecraft-profiles")
                        .wrap(RequireAdminOrScope::new(permission::admin::PROFILES))
                        .route("", web::get().to(list_minecraft_profiles))
                        .route("/{uuid}", web::get().to(get_minecraft_profile))
                        .route("/{uuid}/name", web::put().to(rename_minecraft_profile))
                        .route("/{uuid}", web::delete().to(delete_minecraft_profile))
                        .route(
                            "/{uuid}/textures",
                            web::get().to(list_minecraft_profile_textures),
                        )
                        .route(
                            "/{uuid}/textures/{texture_type}",
                            web::delete().to(delete_minecraft_profile_texture),
                        ),
                )
                .service(
                    web::scope("/minecraft-textures")
                        .wrap(RequireAdminOrScope::new(permission::admin::PROFILES))
                        .route(
                            "/{hash}",
                            web::delete().to(delete_minecraft_textures_by_hash),
                        ),
                )
                .service(
                    web::scope("/external-auth")
                        .wrap(RequireAdminOrScope::new(permission::admin::EXTERNAL_AUTH))
                        .route(
                            "/provider-kinds",
                            web::get().to(list_external_auth_provider_kinds),
                        )
                        .route("/providers", web::get().to(list_external_auth_providers))
                        .route("/providers", web::post().to(create_external_auth_provider))
                        .route(
                            "/providers/test",
                            web::post().to(test_external_auth_provider_params),
                        )
                        .route("/providers/{id}", web::get().to(get_external_auth_provider))
                        .route(
                            "/providers/{id}",
                            web::patch().to(update_external_auth_provider),
                        )
                        .route(
                            "/providers/{id}",
                            web::delete().to(delete_external_auth_provider),
                        )
                        .route(
                            "/providers/{id}/test",
                            web::post().to(test_external_auth_provider),
                        ),
                )
                .service(
                    web::scope("/yggdrasil")
                        .wrap(RequireAdminOrScope::new(permission::admin::SETTINGS))
                        .route(
                            "/session-forward-servers",
                            web::get().to(list_session_forward_servers),
                        )
                        .route(
                            "/session-forward-servers",
                            web::post().to(create_session_forward_server),
                        )
                        .route(
                            "/session-forward-servers/{id}",
                            web::get().to(get_session_forward_server),
                        )
                        .route(
                            "/session-forward-servers/{id}",
                            web::patch().to(update_session_forward_server),
                        )
                        .route(
                            "/session-forward-servers/{id}",
                            web::delete().to(delete_session_forward_server),
                        ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{App, HttpRequest, test};

    const PROBE_PATH: &str = "/__resource-map-probe";

    /// Answers with the full resource pattern each requested path resolves
    /// to. The app-wide resource map follows actix's routing rules (a scope
    /// whose prefix matches is never searched sideways) but sits beneath the
    /// middleware stack, so `JwtAuth` rejecting every unauthenticated request
    /// cannot make an unregistered path look registered.
    async fn resolve_patterns(
        req: HttpRequest,
        paths: web::Json<Vec<String>>,
    ) -> web::Json<Vec<Option<String>>> {
        let resource_map = req.resource_map();
        web::Json(
            paths
                .iter()
                .map(|path| resource_map.match_pattern(path))
                .collect(),
        )
    }

    async fn resolved_patterns(paths: &[&str]) -> Vec<Option<String>> {
        let rate_limit = RateLimitConfig {
            enabled: false,
            ..Default::default()
        };
        let network_trust = NetworkTrustConfig::default();
        let app = test::init_service(
            App::new()
                .service(routes(&rate_limit, &network_trust))
                .route(PROBE_PATH, web::post().to(resolve_patterns)),
        )
        .await;
        let req = test::TestRequest::post()
            .uri(PROBE_PATH)
            .set_json(paths)
            .to_request();
        test::call_and_read_body_json(&app, req).await
    }

    #[actix_web::test]
    async fn admin_prefixed_scopes_do_not_shadow_each_other() {
        let cases = [
            ("/admin/overview", "/admin/overview"),
            ("/admin/config", "/admin/config"),
            ("/admin/config/schema", "/admin/config/schema"),
            ("/admin/tasks", "/admin/tasks"),
            ("/admin/tasks/1/retry", "/admin/tasks/{id}/retry"),
            ("/admin/texture-library/tags", "/admin/texture-library/tags"),
            (
                "/admin/texture-library/textures",
                "/admin/texture-library/textures",
            ),
            (
                "/admin/texture-library/textures/1",
                "/admin/texture-library/textures/{texture_id}",
            ),
            (
                "/admin/texture-library/rounds/1/approve",
                "/admin/texture-library/rounds/{round_id}/approve",
            ),
            (
                "/admin/texture-library/rounds/1/reject",
                "/admin/texture-library/rounds/{round_id}/reject",
            ),
            (
                "/admin/texture-library/rounds/1/unpublish",
                "/admin/texture-library/rounds/{round_id}/unpublish",
            ),
            ("/admin/users", "/admin/users"),
            ("/admin/users/invitations", "/admin/users/invitations"),
            ("/admin/users/1", "/admin/users/{id}"),
            ("/admin/user-bans", "/admin/user-bans"),
            (
                "/admin/avatars/users/1/512",
                "/admin/avatars/users/{id}/{size}",
            ),
            ("/admin/minecraft-profiles", "/admin/minecraft-profiles"),
            (
                "/admin/minecraft-textures/abc",
                "/admin/minecraft-textures/{hash}",
            ),
            (
                "/admin/external-auth/providers",
                "/admin/external-auth/providers",
            ),
            (
                "/admin/external-auth/providers/test",
                "/admin/external-auth/providers/test",
            ),
            (
                "/admin/yggdrasil/session-forward-servers",
                "/admin/yggdrasil/session-forward-servers",
            ),
        ];
        let paths: Vec<&str> = cases.iter().map(|(path, _)| *path).collect();
        let resolved = resolved_patterns(&paths).await;
        for ((path, expected), actual) in cases.iter().zip(resolved) {
            assert_eq!(actual.as_deref(), Some(*expected), "{path}");
        }
    }

    #[actix_web::test]
    async fn admin_unregistered_paths_do_not_resolve() {
        // Negative control: every one of these sits under the `JwtAuth`
        // scope, so a status-based probe would see a rejection and wrongly
        // report them as registered.
        let paths = [
            "/admin/not-a-route",
            // Retired pre-round moderation path.
            "/admin/texture-library/textures/1/approve",
            "/admin/texture-library/rounds/1",
            "/admin/users/1/unknown",
        ];
        let resolved = resolved_patterns(&paths).await;
        for (path, actual) in paths.iter().zip(resolved) {
            assert_eq!(actual, None, "{path}");
        }
    }
}
