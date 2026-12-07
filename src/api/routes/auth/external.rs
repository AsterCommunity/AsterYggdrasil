//! External authentication routes under `/auth/external-auth`.

use super::cookies::{
    RECOVERY_BINDING_COOKIE_PREFIX, build_recovery_binding_cookie, clear_recovery_binding_cookie,
    recovery_binding_cookie_name,
};
use crate::api::dto::{ExternalAuthCallbackQuery, StartExternalAuthReq, validate_request};
use crate::api::error_code::AsterErrorCode;
use crate::api::middleware::auth::JwtAuth;
use crate::api::middleware::csrf;
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::api::response::ApiResponse;
use crate::config::auth_runtime::RuntimeAuthPolicy;
use crate::config::frontend::app_path;
use crate::config::site_url;
use crate::errors::{AsterError, Result};
use crate::runtime::AppState;
use crate::services::auth::local::AuthUserInfo;
use crate::services::{auth::external, auth::local};
use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse, web};
use aster_forge_api::{
    CreatedAtCursorQuery, LimitQuery, parse_datetime_id_cursor, parse_string_id_cursor,
};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeIdCursor, StringIdCursor};
use aster_forge_middleware::actix::csrf::RequestSourceMode;
use aster_forge_utils::numbers::u64_to_i64;
use aster_yggdrasil_model::types::external_auth::ExternalAuthProviderKind;
use serde::{Deserialize, Serialize};

const AUTH_REDIRECT_PARAM: &str = "auth_redirect";
/// Recovery redirect status: the provider gave no usable email; verify one or link by password.
const RECOVERY_STATUS_EMAIL_REQUIRED: &str = "email_required";
/// Recovery redirect status: the confirmed email belongs to an existing account; sign in to
/// that account through password link to finish.
const RECOVERY_STATUS_LINK_PENDING: &str = "link_pending";
const AUTH_REDIRECT_LOGIN_SUCCESS: &str = "login_success";

/// Configures the external identity endpoints under `/auth/external-auth`:
/// provider discovery, browser login flows, email verification, and
/// link management for the signed-in user.
///
/// The per-IP `auth` tier (shared with the `/auth` credential endpoints)
/// wraps the flow endpoints: login start and the provider callback (it
/// carries the authorization code and state), the password link (it takes a
/// local password) and the email verification start and confirm (they send
/// mail and consume a single-use token). Provider discovery carries the
/// `public` tier and the session-authenticated link management the `api`
/// tier, which runs before `JwtAuth` so an over-limit client is rejected
/// before its token is verified.
pub fn configure(cfg: &mut web::ServiceConfig, rate_limits: &IpRateLimits) {
    cfg.service(
        web::scope("/auth/external-auth")
            .service(
                web::resource("/providers")
                    .wrap(rate_limits.public())
                    .route(web::get().to(list_providers)),
            )
            .service(
                web::resource("/{kind}/providers")
                    .wrap(rate_limits.public())
                    .route(web::get().to(list_providers_by_kind)),
            )
            .service(
                web::resource("/email-verification/start")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(start_email_verification)),
            )
            .service(
                web::resource("/email-verification/confirm")
                    .wrap(rate_limits.auth())
                    .route(web::get().to(confirm_email_verification)),
            )
            .service(
                web::resource("/password-link")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(link_with_password)),
            )
            .service(
                web::scope("/links")
                    .wrap(JwtAuth)
                    .wrap(rate_limits.api())
                    .route("", web::get().to(list_links))
                    .route("/{id}", web::delete().to(delete_link)),
            )
            .service(
                web::resource("/{kind}/{provider}/start")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(start_login)),
            )
            .service(
                web::resource("/{kind}/{provider}/callback")
                    .wrap(rate_limits.auth())
                    .route(web::get().to(finish_login)),
            ),
    );
}

fn parse_kind(value: &str) -> Result<ExternalAuthProviderKind> {
    ExternalAuthProviderKind::parse(value).ok_or_else(|| {
        AsterError::record_not_found(format!("external auth provider kind '{value}'"))
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(
    all(debug_assertions, feature = "openapi"),
    derive(utoipa::IntoParams, utoipa::ToSchema)
)]
/// Cursor query for paginating public external auth providers.
pub struct ExternalAuthProviderCursorQuery {
    /// Resume listing after providers ordered at or after this display name.
    pub after_display_name: Option<String>,
    /// Tiebreaker provider ID for entries sharing the same display name.
    pub after_id: Option<i64>,
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/external-auth/providers",
    tag = "external-auth",
    operation_id = "auth_external_auth_list_providers",
    params(LimitQuery, ExternalAuthProviderCursorQuery),
    responses(
        (status = 200, description = "Enabled external auth providers", body = inline(ApiResponse<CursorPage<external::ExternalAuthPublicProvider, StringIdCursor>>)),
        (status = 429, description = "Per-IP public rate limit"),
    ),
)]
/// Lists enabled external auth providers so unauthenticated clients can
/// discover the available login options.
pub async fn list_providers(
    state: web::Data<AppState>,
    page: web::Query<LimitQuery>,
    cursor: web::Query<ExternalAuthProviderCursorQuery>,
) -> Result<HttpResponse> {
    let after = parse_string_id_cursor(
        cursor.after_display_name.clone(),
        cursor.after_id,
        "external auth provider",
    )?;
    let providers =
        external::list_public_providers_paginated(state.get_ref(), page.limit_or(20, 100), after)
            .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(providers)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/external-auth/{kind}/providers",
    tag = "external-auth",
    operation_id = "auth_external_auth_list_providers_by_kind",
    params(("kind" = ExternalAuthProviderKind, Path, description = "External auth provider kind"), LimitQuery, ExternalAuthProviderCursorQuery),
    responses(
        (status = 200, description = "Enabled external auth providers for kind", body = inline(ApiResponse<CursorPage<external::ExternalAuthPublicProvider, StringIdCursor>>)),
        (status = 404, description = "Provider kind not found"),
        (status = 429, description = "Per-IP public rate limit"),
    ),
)]
/// Lists enabled external auth providers filtered to one provider kind.
pub async fn list_providers_by_kind(
    state: web::Data<AppState>,
    path: web::Path<String>,
    page: web::Query<LimitQuery>,
    cursor: web::Query<ExternalAuthProviderCursorQuery>,
) -> Result<HttpResponse> {
    let kind = parse_kind(&path)?;
    let after = parse_string_id_cursor(
        cursor.after_display_name.clone(),
        cursor.after_id,
        "external auth provider",
    )?;
    let providers = external::list_public_providers_by_kind_paginated(
        state.get_ref(),
        kind,
        page.limit_or(20, 100),
        after,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(providers)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/external-auth/{kind}/{provider}/start",
    tag = "external-auth",
    operation_id = "auth_external_auth_start_login",
    params(
        ("kind" = ExternalAuthProviderKind, Path, description = "External auth provider kind"),
        ("provider" = String, Path, description = "External auth provider slug"),
    ),
    request_body = StartExternalAuthReq,
    responses(
        (status = 200, description = "External auth authorization start response", body = inline(ApiResponse<external::ExternalAuthStartLoginResponse>)),
        (status = 400, description = "Provider is misconfigured or request is invalid"),
        (status = 404, description = "Provider not found"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Starts an external login for the given provider, returning the provider's
/// authorization target with the flow state carried through the callback.
pub async fn start_login(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<(String, String)>,
    body: web::Json<StartExternalAuthReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let (kind, provider) = path.into_inner();
    let kind = parse_kind(&kind)?;
    ensure_provider_kind(state.get_ref(), kind, &provider).await?;
    let data = external::start_login(
        state.get_ref(),
        &req,
        kind,
        &provider,
        body.return_path.as_deref(),
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(data)))
}

#[derive(Debug, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// Response body describing the session state after an external-auth flow
/// completes without a browser redirect.
pub struct ExternalAuthFinishLoginResponse {
    /// Login outcome, e.g. `authenticated` or `password_change_required`.
    pub status: &'static str,
    /// Access token lifetime in seconds, when a session was established.
    pub expires_in: Option<u64>,
    /// Pending email-verification flow token, when verification is required.
    pub flow_token: Option<String>,
    /// Frontend path to return the user to once login completes.
    pub return_path: Option<String>,
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/external-auth/{kind}/{provider}/callback",
    tag = "external-auth",
    operation_id = "auth_external_auth_finish_login",
    params(
        ("kind" = ExternalAuthProviderKind, Path, description = "External auth provider kind"),
        ("provider" = String, Path, description = "External auth provider slug"),
        ExternalAuthCallbackQuery,
    ),
    responses(
        (status = 302, description = "External auth callback completed and redirected"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Completes an external login from the provider callback: issues session
/// cookies on success or redirects into email verification / a status-bearing
/// login URL when the flow requires it.
pub async fn finish_login(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<(String, String)>,
    query: web::Query<ExternalAuthCallbackQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let (kind, provider) = path.into_inner();
    let kind = match parse_kind(&kind) {
        Ok(kind) => kind,
        Err(error) => {
            return Ok(external_auth_error_redirect_response(
                state.get_ref(),
                &error,
            ));
        }
    };
    if let Err(error) = ensure_provider_kind(state.get_ref(), kind, &provider).await {
        return Ok(external_auth_error_redirect_response(
            state.get_ref(),
            &error,
        ));
    }
    let query = external::ExternalAuthCallbackQuery {
        code: query.code.clone(),
        state: query.state.clone(),
        error: query.error.clone(),
        error_description: query.error_description.clone(),
    };
    let outcome =
        match external::finish_callback(state.get_ref(), kind, &provider, &query, None, None).await
        {
            Ok(outcome) => outcome,
            Err(error) => {
                return Ok(external_auth_error_redirect_response(
                    state.get_ref(),
                    &error,
                ));
            }
        };
    match outcome {
        external::ExternalAuthCallbackOutcome::Login(result) => {
            let session = local::issue_tokens_for_user(
                state.get_ref(),
                state.get_ref().writer_db(),
                result.primary_login.user,
                &req,
            )
            .await?;
            let redirect_path = if matches!(
                session.status,
                local::AuthTokenStatus::PasswordChangeRequired
            ) {
                &app_path("/force-password-change")
            } else {
                &result.primary_login.return_path
            };
            let redirect_url = add_auth_redirect_status(
                site_url::public_app_url_or_path(state.get_ref().runtime_config(), redirect_path),
                AUTH_REDIRECT_LOGIN_SUCCESS,
            );
            Ok(super::authenticated_redirect_response(
                state.get_ref(),
                session,
                redirect_url,
            )?)
        }
        external::ExternalAuthCallbackOutcome::EmailVerificationRequired(pending) => {
            external_auth_recovery_redirect_response(
                state.get_ref(),
                RECOVERY_STATUS_EMAIL_REQUIRED,
                &pending,
                None,
            )
        }
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/external-auth/email-verification/start",
    tag = "external-auth",
    operation_id = "auth_external_auth_start_email_verification",
    request_body = external::ExternalAuthEmailVerificationStartRequest,
    responses(
        (status = 200, description = "External auth email verification email queued", body = inline(ApiResponse<external::ExternalAuthEmailVerificationStartResponse>)),
        (status = 400, description = "Invalid flow or email"),
        (status = 403, description = "External auth linking or registration is not allowed"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Queues the verification email for a pending external login so the address
/// can be confirmed before the session is issued.
pub async fn start_email_verification(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<external::ExternalAuthEmailVerificationStartRequest>,
) -> Result<HttpResponse> {
    csrf::ensure_request_source_allowed(
        &req,
        state.get_ref().runtime_config(),
        RequestSourceMode::Required,
    )?;
    let proof = recovery_browser_proof(&req, &body.flow_token);
    let response =
        external::start_email_verification(state.get_ref(), body.into_inner(), proof.as_ref())
            .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(response)))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/external-auth/email-verification/confirm",
    tag = "external-auth",
    operation_id = "auth_external_auth_confirm_email_verification",
    params(external::ExternalAuthEmailVerificationConfirmQuery),
    responses(
        (status = 302, description = "External auth email verification completed and redirected"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Consumes an external-login email verification token, completing the login
/// with session cookies or redirecting to a status-bearing login URL.
pub async fn confirm_email_verification(
    state: web::Data<AppState>,
    req: HttpRequest,
    query: web::Query<external::ExternalAuthEmailVerificationConfirmQuery>,
) -> Result<HttpResponse> {
    let Some(token) = query
        .token
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty())
    else {
        return Ok(external_auth_status_redirect_response(
            state.get_ref(),
            "email_verification_missing",
        ));
    };

    let proofs = recovery_browser_proofs(&req);
    let confirmed =
        match external::confirm_email_verification(state.get_ref(), token, &proofs).await {
            Ok(confirmed) => confirmed,
            Err(error) if error.api_error_code() == AsterErrorCode::ContactVerificationExpired => {
                return Ok(external_auth_status_redirect_response(
                    state.get_ref(),
                    "email_verification_expired",
                ));
            }
            Err(error) if error.api_error_code() == AsterErrorCode::ContactVerificationInvalid => {
                return Ok(external_auth_status_redirect_response(
                    state.get_ref(),
                    "email_verification_invalid",
                ));
            }
            Err(error) => {
                return Ok(external_auth_error_redirect_response(
                    state.get_ref(),
                    &error,
                ));
            }
        };
    let result = match confirmed.outcome {
        external::ExternalAuthEmailVerificationConfirmOutcome::Login(result) => result,
        external::ExternalAuthEmailVerificationConfirmOutcome::SignInRequired(pending) => {
            return external_auth_recovery_redirect_response(
                state.get_ref(),
                RECOVERY_STATUS_LINK_PENDING,
                &pending,
                Some(&confirmed.spent_binding_key),
            );
        }
    };
    let session = local::issue_tokens_for_user(
        state.get_ref(),
        state.get_ref().writer_db(),
        result.primary_login.user,
        &req,
    )
    .await?;
    let redirect_path = if matches!(
        session.status,
        local::AuthTokenStatus::PasswordChangeRequired
    ) {
        &app_path("/force-password-change")
    } else {
        &result.primary_login.return_path
    };
    let redirect_url = add_auth_redirect_status(
        site_url::public_app_url_or_path(state.get_ref().runtime_config(), redirect_path),
        AUTH_REDIRECT_LOGIN_SUCCESS,
    );
    let mut response =
        super::authenticated_redirect_response(state.get_ref(), session, redirect_url)?;
    clear_recovery_binding(state.get_ref(), &mut response, &confirmed.spent_binding_key)?;
    Ok(response)
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/external-auth/password-link",
    tag = "external-auth",
    operation_id = "auth_external_auth_link_with_password",
    request_body = external::ExternalAuthPasswordLinkRequest,
    responses(
        (status = 200, description = "External auth identity linked", body = inline(ApiResponse<ExternalAuthFinishLoginResponse>)),
        (status = 400, description = "Invalid flow or request"),
        (status = 401, description = "Invalid credentials"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Links an external identity from a pending login flow to an existing account
/// by password confirmation, issuing session cookies on success.
pub async fn link_with_password(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<external::ExternalAuthPasswordLinkRequest>,
) -> Result<HttpResponse> {
    csrf::ensure_request_source_allowed(
        &req,
        state.get_ref().runtime_config(),
        RequestSourceMode::Required,
    )?;
    let spent_binding_key = external::binding_key(body.flow_token.trim());
    let proof = recovery_browser_proof(&req, &body.flow_token);
    let result =
        external::link_with_password(state.get_ref(), body.into_inner(), proof.as_ref(), &req)
            .await?;
    let session = result.session;
    let expires_in = session.expires_in;
    let status = if matches!(
        session.status,
        local::AuthTokenStatus::PasswordChangeRequired
    ) {
        "password_change_required"
    } else {
        "authenticated"
    };
    let mut response = super::authenticated_response_with_body(
        state.get_ref(),
        session,
        ExternalAuthFinishLoginResponse {
            status,
            expires_in: Some(expires_in),
            flow_token: None,
            return_path: Some(result.return_path),
        },
    )?;
    clear_recovery_binding(state.get_ref(), &mut response, &spent_binding_key)?;
    Ok(response)
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/external-auth/links",
    tag = "external-auth",
    operation_id = "auth_external_auth_list_links",
    params(LimitQuery, CreatedAtCursorQuery),
    responses(
        (status = 200, description = "Linked external auth identities", body = inline(ApiResponse<CursorPage<external::ExternalAuthLinkInfo, DateTimeIdCursor>>)),
        (status = 401, description = "Not authenticated"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Lists the external identities linked to the current user's account with
/// cursor pagination.
pub async fn list_links(
    state: web::Data<AppState>,
    user: web::ReqData<AuthUserInfo>,
    page: web::Query<LimitQuery>,
    cursor_query: web::Query<CreatedAtCursorQuery>,
) -> Result<HttpResponse> {
    let cursor = parse_datetime_id_cursor(
        cursor_query.after_created_at,
        cursor_query.after_id,
        "external auth link",
    )?;
    let links =
        external::list_links_paginated(state.get_ref(), user.id, page.limit_or(20, 100), cursor)
            .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(links)))
}

#[aster_forge_api_docs_macros::path(
    delete,
    path = "/api/v1/auth/external-auth/links/{id}",
    tag = "external-auth",
    operation_id = "auth_external_auth_delete_link",
    params(("id" = i64, Path, description = "External auth identity link ID")),
    responses(
        (status = 200, description = "External auth identity unlinked"),
        (status = 401, description = "Not authenticated"),
        (status = 404, description = "External auth identity link not found"),
        (status = 429, description = "Per-IP api rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Unlinks one external identity from the current user's account.
pub async fn delete_link(
    state: web::Data<AppState>,
    user: web::ReqData<AuthUserInfo>,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let id = path.into_inner();
    if !external::delete_link(state.get_ref(), user.id, id).await? {
        return Err(AsterError::record_not_found(format!(
            "external auth identity link #{id}"
        )));
    }
    Ok(HttpResponse::Ok().json(ApiResponse::<()>::ok_empty()))
}

fn external_auth_error_redirect_response(state: &AppState, error: &AsterError) -> HttpResponse {
    tracing::warn!(error = %error, "external auth callback failed");
    let path = if error.status_code().is_server_error() {
        app_path("/login?external_auth=error")
    } else {
        format!(
            "{}?external_auth=error&code={}",
            app_path("/login"),
            error.api_error_code().as_str()
        )
    };
    let redirect_url = site_url::public_app_url_or_path(state.runtime_config(), &path);
    HttpResponse::Found()
        .append_header((header::LOCATION, redirect_url))
        .finish()
}

/// Redirects the browser to the login page to continue a recovery flow and
/// stores the flow's browser proof in its per-flow binding cookie. When the
/// flow moved to a new token (`spent_binding_key`), the cookie named after the
/// old one is cleared.
fn external_auth_recovery_redirect_response(
    state: &AppState,
    status: &str,
    pending: &external::PendingExternalAuthEmailVerification,
    spent_binding_key: Option<&str>,
) -> Result<HttpResponse> {
    let path = format!(
        "{}?external_auth={status}&flow={}&return_path={}",
        app_path("/login"),
        urlencoding::encode(&pending.flow_token),
        urlencoding::encode(&pending.return_path)
    );
    let redirect_url = site_url::public_app_url_or_path(state.runtime_config(), &path);
    let secure = RuntimeAuthPolicy::from_runtime_config(state.runtime_config()).cookie_secure;
    let max_age = u64_to_i64(
        external::EMAIL_VERIFICATION_FLOW_TTL_SECS,
        "external auth recovery binding cookie max age",
    )?;
    let mut response = HttpResponse::Found();
    response.append_header((header::LOCATION, redirect_url));
    response.cookie_0_18(build_recovery_binding_cookie(
        &external::binding_key(&pending.flow_token),
        pending.browser_proof.cookie_value(),
        max_age,
        secure,
    ));
    if let Some(spent) = spent_binding_key {
        response.cookie_0_18(clear_recovery_binding_cookie(spent, secure));
    }
    Ok(response.finish())
}

/// The binding proof the request carries for the flow named by `flow_token`.
fn recovery_browser_proof(
    req: &HttpRequest,
    flow_token: &str,
) -> Option<external::RecoveryBrowserProof> {
    req.cookie_0_18(&recovery_binding_cookie_name(&external::binding_key(
        flow_token.trim(),
    )))
    .map(|cookie| external::RecoveryBrowserProof::from_cookie_value(cookie.value()))
}

/// Every recovery binding proof the request carries. A malformed cookie header
/// yields none, which every recovery step refuses.
fn recovery_browser_proofs(req: &HttpRequest) -> external::RecoveryBrowserProofs {
    let cookies = req.cookies_0_18().unwrap_or_default();
    external::RecoveryBrowserProofs::from_pairs(cookies.iter().filter_map(|cookie| {
        cookie
            .name()
            .strip_prefix(RECOVERY_BINDING_COOKIE_PREFIX)
            .map(|key| (key, cookie.value()))
    }))
}

/// Clears the binding cookie of a recovery flow the request just finished.
fn clear_recovery_binding(
    state: &AppState,
    response: &mut HttpResponse,
    binding_key: &str,
) -> Result<()> {
    let secure = RuntimeAuthPolicy::from_runtime_config(state.runtime_config()).cookie_secure;
    response
        .add_cookie_0_18(&clear_recovery_binding_cookie(binding_key, secure))
        .map_err(|error| {
            AsterError::internal_error(format!(
                "failed to clear the external auth recovery binding cookie: {error}"
            ))
        })
}

fn external_auth_status_redirect_response(state: &AppState, status: &str) -> HttpResponse {
    let path = format!(
        "{}?external_auth={}",
        app_path("/login"),
        urlencoding::encode(status)
    );
    let redirect_url = site_url::public_app_url_or_path(state.runtime_config(), &path);
    HttpResponse::Found()
        .append_header((header::LOCATION, redirect_url))
        .finish()
}

fn add_auth_redirect_status(location: String, status: &str) -> String {
    let (base, hash) = location
        .split_once('#')
        .map_or((location.as_str(), ""), |(base, hash)| (base, hash));
    let separator = if base.contains('?') { '&' } else { '?' };
    let mut next = format!(
        "{base}{separator}{AUTH_REDIRECT_PARAM}={}",
        urlencoding::encode(status)
    );
    if !hash.is_empty() {
        next.push('#');
        next.push_str(hash);
    }
    next
}

async fn ensure_provider_kind(
    state: &AppState,
    kind: ExternalAuthProviderKind,
    provider: &str,
) -> Result<()> {
    let providers = external::list_public_providers_by_kind(state, kind).await?;
    if providers.iter().any(|item| item.key == provider) {
        return Ok(());
    }
    Err(AsterError::record_not_found(format!(
        "external auth provider {provider}"
    )))
}

#[cfg(test)]
mod tests {
    use super::add_auth_redirect_status;

    #[test]
    fn add_auth_redirect_status_preserves_existing_query_and_hash() {
        assert_eq!(
            add_auth_redirect_status("/account".to_string(), "login_success"),
            "/account?auth_redirect=login_success"
        );
        assert_eq!(
            add_auth_redirect_status("/account?tab=skins".to_string(), "login_success"),
            "/account?tab=skins&auth_redirect=login_success"
        );
        assert_eq!(
            add_auth_redirect_status(
                "http://localhost:8080/account?tab=skins#profile".to_string(),
                "login_success",
            ),
            "http://localhost:8080/account?tab=skins&auth_redirect=login_success#profile"
        );
    }
}
