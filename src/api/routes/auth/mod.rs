//! Authentication routes.
//!
//! Handlers are grouped by responsibility: [`public`] serves unauthenticated
//! account flows (setup, registration, contact verification, password reset,
//! invitations), [`session`] the login session lifecycle, [`profile`] the
//! signed-in user's profile and email, and [`passkeys`] WebAuthn credentials.
//! This module owns route registration and the helpers the groups share: the
//! session cookies Forge sets, copied onto the response, and Forge's source
//! check for the steps no session authenticates.

pub mod external;
pub mod passkeys;
pub mod profile;
pub mod public;
pub mod reverify;
pub mod session;

use crate::api::middleware::rate_limit::IpRateLimits;
use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::{AccountRuntimeState as _, AppState};
use crate::services::auth::local;
use crate::services::auth::request::refusal_error;
use actix_web::{HttpRequest, HttpResponse, HttpResponseBuilder, web};
use aster_forge_auth::browser::{RequestSourceMode, SourceChecked};
use aster_forge_auth::cookies::CookieIntent;
use aster_forge_middleware::browser::BrowserHeaders;
use serde::Serialize;

/// Configures the user-facing account endpoints under `/auth`: registration and
/// login, password and email flows, profile/avatar, sessions, passkeys, and the
/// nested external-auth subtree.
///
/// The per-IP `auth` tier wraps every endpoint that takes a credential or a
/// single-use auth-flow token, or that sends account mail: setup, login,
/// registration, its resend and activation, invitations, password reset and
/// change, email change (request, resend, cancel, confirm), and passkey login. They
/// share one bucket per client IP. The remaining routes are kept off that strict
/// tier: `refresh` (a server-issued random refresh token the SPA presents
/// whenever its access token expires, often from several tabs at once),
/// `logout`, and the session-authenticated profile, session and passkey
/// management routes carry the `api` tier; the bootstrap `check` and the
/// captcha policy and challenge (solved by the login it precedes, which is
/// limited) carry the `public` tier. Every route carries exactly one tier.
///
/// The external-auth subtree ([`external::scope`]) is nested inside this
/// scope so actix's prefix-first matching serves `/auth/external-auth/**`
/// regardless of how the sibling scopes around this one are ordered.
pub fn configure(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.service(
        web::scope("/auth")
            .service(external::scope(rate_limits))
            .service(
                web::resource("/check")
                    .wrap(rate_limits.public())
                    .route(web::get().to(public::check)),
            )
            .service(
                web::scope("/captcha")
                    .wrap(rate_limits.public())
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
                web::resource("/register/activate")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(public::activate_account)),
            )
            .service(
                web::scope("/password/reset")
                    .wrap(rate_limits.auth())
                    .route("/request", web::post().to(public::request_password_reset))
                    .route("/preview", web::get().to(public::preview_password_reset))
                    .route("/confirm", web::post().to(public::confirm_password_reset)),
            )
            .service(
                web::resource("/password")
                    .wrap(rate_limits.auth())
                    .route(web::put().to(session::change_password)),
            )
            .service(
                web::scope("/reverify")
                    .wrap(rate_limits.auth())
                    .route("", web::post().to(reverify::reverify_with_password))
                    .route(
                        "/passkey/start",
                        web::post().to(reverify::start_passkey_reverify),
                    )
                    .route(
                        "/passkey/finish",
                        web::post().to(reverify::finish_passkey_reverify),
                    ),
            )
            .service(
                web::resource("/access-review/finish")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(session::finish_access_review)),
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
            .service(
                web::resource("/refresh")
                    .wrap(rate_limits.api())
                    .route(web::post().to(session::refresh)),
            )
            .service(
                web::resource("/logout")
                    .wrap(rate_limits.api())
                    .route(web::post().to(session::logout)),
            )
            .service(
                web::resource("/me")
                    .wrap(rate_limits.api())
                    .route(web::get().to(session::me)),
            )
            .service(
                web::scope("/email/change")
                    .wrap(rate_limits.auth())
                    .route("", web::post().to(profile::request_email_change))
                    .route("", web::delete().to(profile::cancel_email_change))
                    .route("/resend", web::post().to(profile::resend_email_change))
                    .route("/confirm", web::post().to(profile::confirm_email_change)),
            )
            .service(
                web::scope("/profile")
                    .wrap(rate_limits.api())
                    .route("", web::patch().to(profile::patch_profile))
                    .route("/avatar/upload", web::post().to(profile::upload_avatar))
                    .route("/avatar/source", web::put().to(profile::put_avatar_source))
                    .route("/avatar/{size}", web::get().to(profile::get_self_avatar)),
            )
            .service(
                web::scope("/sessions")
                    .wrap(rate_limits.api())
                    .route("", web::get().to(session::sessions))
                    .route("/others", web::delete().to(session::delete_other_sessions))
                    .route("/{id}", web::delete().to(session::delete_session)),
            )
            .service(
                web::scope("/passkeys")
                    .service(
                        web::resource("")
                            .wrap(rate_limits.api())
                            .route(web::get().to(passkeys::list_passkeys)),
                    )
                    .service(
                        web::resource("/register/start")
                            .wrap(rate_limits.api())
                            .route(web::post().to(passkeys::start_passkey_registration)),
                    )
                    .service(
                        web::resource("/register/finish")
                            .wrap(rate_limits.api())
                            .route(web::post().to(passkeys::finish_passkey_registration)),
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
                    .service(
                        web::resource("/{id}")
                            .wrap(rate_limits.api())
                            .route(web::patch().to(passkeys::rename_passkey))
                            .route(web::delete().to(passkeys::delete_passkey)),
                    ),
            ),
    );
}

/// `builder` with the cookies Forge set or cleared, rendered with the request's own transport
/// (its scheme and the configured public origins decide `__Host-` and `Secure`), and
/// `Cache-Control: no-store`.
///
/// # Errors
///
/// An internal error without the request's origin (the client-address middleware is missing).
pub(super) fn with_cookies(
    state: &AppState,
    req: &HttpRequest,
    mut builder: HttpResponseBuilder,
    cookies: &[CookieIntent],
) -> Result<HttpResponseBuilder> {
    for header in cookie_headers(state, req, cookies)? {
        builder.append_header(header);
    }
    Ok(builder)
}

/// The headers that set or clear `cookies` on this request's transport, with
/// `Cache-Control: no-store`.
///
/// # Errors
///
/// An internal error without the request's origin (the client-address middleware is missing).
pub(super) fn cookie_headers(
    state: &AppState,
    req: &HttpRequest,
    cookies: &[CookieIntent],
) -> Result<Vec<(&'static str, String)>> {
    let headers = BrowserHeaders::from_actix(req)?;
    Ok(state
        .accounts()
        .browser(state.runtime_config())
        .transport(&headers.request())
        .response_headers(cookies))
}

/// A new session's `200` answer with `body`, its cookies set.
pub(super) fn authenticated_response_with_body<T: Serialize>(
    state: &AppState,
    req: &HttpRequest,
    session: &local::PanelSession,
    body: T,
) -> Result<HttpResponse> {
    Ok(
        with_cookies(state, req, HttpResponse::Ok(), session.cookies())?
            .json(ApiResponse::ok(body)),
    )
}

/// A new session's `200` answer: its status and the access token's lifetime, its cookies set.
fn authenticated_response(
    state: &AppState,
    req: &HttpRequest,
    session: &local::PanelSession,
) -> Result<HttpResponse> {
    authenticated_response_with_body(state, req, session, session.response())
}

/// Refuses an unsafe step no session authenticates but that issues one (a sign-in, setup, a
/// registration that signs in, an activation or reset link, a passkey sign-in, an external
/// sign-in step) from an untrusted source: Forge's source check, whose proof is what issuing
/// the step's session cookies takes (AsterForge#839).
///
/// # Errors
///
/// The forbidden answer of a refused source.
pub(super) fn ensure_trusted_source(
    state: &AppState,
    req: &HttpRequest,
    mode: RequestSourceMode,
) -> Result<SourceChecked> {
    let headers = BrowserHeaders::from_actix(req)?;
    state
        .accounts()
        .browser(state.runtime_config())
        .check_source(&headers.request(), mode)
        .map_err(refusal_error)
}
