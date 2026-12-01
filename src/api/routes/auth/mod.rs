//! Authentication routes.
//!
//! Handlers are grouped by responsibility: [`public`] serves unauthenticated
//! account flows (setup, registration, contact verification, password reset,
//! invitations), [`session`] the login session lifecycle, [`profile`] the
//! signed-in user's profile and email, and [`passkeys`] WebAuthn credentials.
//! This module owns route registration and the response/CSRF helpers the
//! groups share.

mod cookies;
pub mod external;
pub mod passkeys;
pub mod profile;
pub mod public;
pub mod session;

use crate::api::middleware::csrf;
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::api::response::ApiResponse;
use crate::config::auth_runtime::RuntimeAuthPolicy;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::auth::local;
use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse, web};
use aster_forge_middleware::actix::csrf::{RequestSourceMode, build_csrf_token};
use aster_forge_utils::numbers::u64_to_i64;
use serde::Serialize;

use self::cookies::{build_access_cookie, build_csrf_cookie, build_refresh_cookie};

/// Configures the user-facing account endpoints under `/auth`: registration and
/// login, password and email flows, profile/avatar, sessions, and passkeys.
///
/// The per-IP `auth` tier wraps every endpoint that takes a credential or a
/// single-use auth-flow token, or that sends account mail: setup, login,
/// registration and its resend, contact verification, invitations, password
/// reset and change, email change and its resend, and passkey login. They
/// share one bucket per client IP. Exempt: `refresh` (a server-issued random
/// refresh token the SPA presents whenever its access token expires, often
/// from several tabs at once), `logout`, the bootstrap `check`, the captcha
/// policy and challenge
/// (the challenge is solved by the login it precedes, which is limited), and
/// the session-authenticated profile, session and passkey management routes.
pub fn configure(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.service(
        web::scope("/auth")
            .route("/check", web::get().to(public::check))
            .service(
                web::scope("/captcha")
                    .route("/policy", web::get().to(public::captcha_policy))
                    .route("", web::post().to(public::issue_captcha)),
            )
            .service(
                web::resource("/setup")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(public::setup)),
            )
            .service(
                web::resource("/register")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(public::register)),
            )
            .service(
                web::resource("/register/resend")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(public::resend_register_activation)),
            )
            .service(
                web::resource("/contact-verification/confirm")
                    .wrap(rate_limits.auth())
                    .route(web::get().to(public::confirm_contact_verification)),
            )
            .service(
                web::scope("/password/reset")
                    .wrap(rate_limits.auth())
                    .route("/request", web::post().to(public::request_password_reset))
                    .route("/confirm", web::post().to(public::confirm_password_reset)),
            )
            .service(
                web::resource("/password")
                    .wrap(rate_limits.auth())
                    .route(web::put().to(session::change_password)),
            )
            .service(
                web::resource("/invitations/{token}")
                    .wrap(rate_limits.auth())
                    .route(web::get().to(public::verify_user_invitation)),
            )
            .service(
                web::resource("/invitations/{token}/accept")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(public::accept_user_invitation)),
            )
            .service(
                web::resource("/login")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(session::login)),
            )
            .route("/refresh", web::post().to(session::refresh))
            .route("/logout", web::post().to(session::logout))
            .route("/me", web::get().to(session::me))
            .service(
                web::scope("/email/change")
                    .wrap(rate_limits.auth())
                    .route("", web::post().to(profile::request_email_change))
                    .route("/resend", web::post().to(profile::resend_email_change)),
            )
            .route("/profile", web::patch().to(profile::patch_profile))
            .route(
                "/profile/avatar/upload",
                web::post().to(profile::upload_avatar),
            )
            .route(
                "/profile/avatar/source",
                web::put().to(profile::put_avatar_source),
            )
            .route(
                "/profile/avatar/{size}",
                web::get().to(profile::get_self_avatar),
            )
            .service(
                web::scope("/sessions")
                    .route("", web::get().to(session::sessions))
                    .route("/others", web::delete().to(session::delete_other_sessions))
                    .route("/{id}", web::delete().to(session::delete_session)),
            )
            .service(
                web::scope("/passkeys")
                    .route("", web::get().to(passkeys::list_passkeys))
                    .route(
                        "/register/start",
                        web::post().to(passkeys::start_passkey_registration),
                    )
                    .route(
                        "/register/finish",
                        web::post().to(passkeys::finish_passkey_registration),
                    )
                    .service(
                        web::resource("/login/start")
                            .wrap(rate_limits.auth())
                            .route(web::post().to(passkeys::start_passkey_login)),
                    )
                    .service(
                        web::resource("/login/finish")
                            .wrap(rate_limits.auth())
                            .route(web::post().to(passkeys::finish_passkey_login)),
                    )
                    .route("/{id}", web::patch().to(passkeys::rename_passkey))
                    .route("/{id}", web::delete().to(passkeys::delete_passkey)),
            ),
    );
}

pub(super) fn authenticated_response_with_body<T: Serialize>(
    state: &AppState,
    session: local::AuthTokenBundle,
    body: T,
) -> Result<HttpResponse> {
    let auth_policy = RuntimeAuthPolicy::from_runtime_config(state.runtime_config());
    let secure = auth_policy.cookie_secure;
    let csrf_token = build_csrf_token();
    let access_ttl = u64_to_i64(auth_policy.access_token_ttl_secs, "access token ttl")?;
    let refresh_ttl = u64_to_i64(auth_policy.refresh_token_ttl_secs, "refresh token ttl")?;

    Ok(HttpResponse::Ok()
        .cookie(build_access_cookie(
            &session.access_token,
            access_ttl,
            secure,
        ))
        .cookie(build_refresh_cookie(
            &session.refresh_token,
            refresh_ttl,
            secure,
        ))
        .cookie(build_csrf_cookie(&csrf_token, refresh_ttl, secure))
        .json(ApiResponse::ok(body)))
}

fn authenticated_response(
    state: &AppState,
    session: local::AuthTokenBundle,
) -> Result<HttpResponse> {
    let response = session.response();
    authenticated_response_with_body(state, session, response)
}

pub(super) fn authenticated_redirect_response(
    state: &AppState,
    session: local::AuthTokenBundle,
    location: String,
) -> Result<HttpResponse> {
    let auth_policy = RuntimeAuthPolicy::from_runtime_config(state.runtime_config());
    let secure = auth_policy.cookie_secure;
    let csrf_token = build_csrf_token();
    let access_ttl = u64_to_i64(auth_policy.access_token_ttl_secs, "access token ttl")?;
    let refresh_ttl = u64_to_i64(auth_policy.refresh_token_ttl_secs, "refresh token ttl")?;

    Ok(HttpResponse::Found()
        .append_header((header::LOCATION, location))
        .cookie(build_access_cookie(
            &session.access_token,
            access_ttl,
            secure,
        ))
        .cookie(build_refresh_cookie(
            &session.refresh_token,
            refresh_ttl,
            secure,
        ))
        .cookie(build_csrf_cookie(&csrf_token, refresh_ttl, secure))
        .finish())
}

fn ensure_cookie_write_allowed(state: &AppState, req: &HttpRequest) -> Result<()> {
    csrf::ensure_request_source_allowed(
        req,
        state.runtime_config(),
        RequestSourceMode::OptionalWhenPresent,
    )?;
    csrf::ensure_double_submit_token(req)
}
