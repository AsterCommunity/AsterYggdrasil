//! External authentication routes under `/auth/external-auth`.

use super::cookies::{build_external_sign_in_cookie, external_sign_in_cookie_values};
use crate::api::dto::{ExternalAuthCallbackQuery, StartExternalAuthReq, validate_request};
use crate::api::middleware::auth::JwtAuth;
use crate::api::middleware::csrf;
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::api::response::ApiResponse;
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
use aster_forge_auth::external::sign_in::BrowserProofs;
use aster_forge_middleware::csrf::RequestSourceMode;
use aster_yggdrasil_model::types::external_auth::ExternalAuthProviderKind;
use serde::{Deserialize, Serialize};

const AUTH_REDIRECT_PARAM: &str = "auth_redirect";
const AUTH_REDIRECT_LOGIN_SUCCESS: &str = "login_success";
/// The app page of the mail step (the mailed link opens it too).
const EXTERNAL_MAIL_STEP_PAGE: &str = crate::services::mail::template::EXTERNAL_MAIL_STEP_PAGE;
/// The app page where a signed-in account links a pending sign-in.
const EXTERNAL_LINK_PAGE: &str = "/external-auth/link";

/// Configures the external identity endpoints under `/auth/external-auth`:
/// provider discovery, the sign-in (start, callback, mail step, link page),
/// and link management for the signed-in user.
///
/// The per-IP `auth` tier (shared with the `/auth` credential endpoints)
/// wraps the flow endpoints: login start and the provider callback (it
/// carries the authorization code and state), the mail step (it sends mail
/// and confirms a mailed link) and the link page. Provider discovery carries the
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
                    .route(web::post().to(confirm_email_verification)),
            )
            .service(
                web::resource("/link")
                    .wrap(rate_limits.auth())
                    .route(web::get().to(describe_link))
                    .route(web::post().to(complete_link)),
            )
            .service(
                web::resource("/link/decline")
                    .wrap(rate_limits.auth())
                    .route(web::post().to(decline_link)),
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
        (status = 200, description = "The provider's authorization URL; the response sets the sign-in's browser cookie", body = inline(ApiResponse<external::ExternalAuthStartLoginResponse>)),
        (status = 400, description = "Provider is misconfigured or request is invalid"),
        (status = 403, description = "Provider is disabled"),
        (status = 404, description = "Provider not found"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Starts a sign-in through the given provider: answers its authorization URL and binds the
/// sign-in to this browser with a cookie of its own.
pub async fn start_login(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<(String, String)>,
    body: web::Json<StartExternalAuthReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let (kind, provider) = path.into_inner();
    let kind = parse_kind(&kind)?;
    let started = external::start_login(
        state.get_ref(),
        &req,
        kind,
        &provider,
        body.return_path.as_deref(),
    )
    .await?;
    let secure = state.get_ref().runtime_config().auth().cookie_secure;
    Ok(HttpResponse::Ok()
        .cookie_0_18(build_external_sign_in_cookie(
            &started.browser_secret,
            secure,
        ))
        .json(ApiResponse::ok(external::ExternalAuthStartLoginResponse {
            authorization_url: started.authorization_url,
        })))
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
        (status = 302, description = "Signed in, or sent to the mail step or the link page, or back to the login page with an error code"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Takes the provider's callback in the browser that started the sign-in: signs in with session
/// cookies, or sends the browser to the mail step (an address to confirm) or the link page (an
/// account has the address: its owner signs in and links).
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
        Err(error) => return Ok(error_redirect(state.get_ref(), &error)),
    };
    let query = external::ExternalAuthCallbackQuery {
        code: query.code.clone(),
        state: query.state.clone(),
        error: query.error.clone(),
        error_description: query.error_description.clone(),
    };
    let cookies = browser_cookies(state.get_ref(), &req);
    let proofs = cookies.iter().map(String::as_str).collect::<Vec<_>>();
    let outcome = match external::finish_login(
        state.get_ref(),
        &req,
        kind,
        &provider,
        &query,
        BrowserProofs::new(&proofs),
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(error) => return Ok(error_redirect(state.get_ref(), &error)),
    };
    match outcome {
        external::ExternalCallbackOutcome::SignedIn {
            session,
            return_path,
        } => signed_in_redirect(state.get_ref(), session, &return_path),
        external::ExternalCallbackOutcome::SignInToLink { pending } => Ok(page_redirect(
            state.get_ref(),
            EXTERNAL_LINK_PAGE,
            pending.as_str(),
        )),
        external::ExternalCallbackOutcome::VerificationRequired { pending } => Ok(page_redirect(
            state.get_ref(),
            EXTERNAL_MAIL_STEP_PAGE,
            pending.as_str(),
        )),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/external-auth/email-verification/start",
    tag = "external-auth",
    operation_id = "auth_external_auth_start_email_verification",
    request_body = external::ExternalAuthMailStepRequest,
    responses(
        (status = 200, description = "Check your mail (also when the address's own allowance let none go)"),
        (status = 400, description = "Not an address, or the sign-in is gone: start again"),
        (status = 403, description = "Provider disabled, address not allowed, or registration closed"),
        (status = 429, description = "Too many mails for this sign-in, or the per-IP auth rate limit"),
    ),
)]
/// Mails a link confirming an address for a pending sign-in started in this browser.
pub async fn start_email_verification(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<external::ExternalAuthMailStepRequest>,
) -> Result<HttpResponse> {
    csrf::ensure_request_source_allowed(
        &req,
        state.get_ref().runtime_config(),
        RequestSourceMode::Required,
    )?;
    let cookies = browser_cookies(state.get_ref(), &req);
    let proofs = cookies.iter().map(String::as_str).collect::<Vec<_>>();
    external::request_mail_step(
        state.get_ref(),
        &req,
        &body.pending,
        &body.email,
        BrowserProofs::new(&proofs),
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::<()>::ok_empty()))
}

#[derive(Debug, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
/// How the mail step's confirmation ended.
pub enum ExternalMailStepStatus {
    /// Signed in (the response sets the session cookies), with no restriction.
    Authenticated,
    /// Signed in, and the password must be changed first.
    PasswordChangeRequired,
    /// Signed in, and the account's access must be reviewed first.
    AccessReviewRequired,
    /// An account has the address: sign in, then link on the link page.
    SignInToLink,
    /// The link was opened elsewhere: paste it in the window where the sign-in started.
    PasteInStartingWindow,
}

#[derive(Debug, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// The mail step's confirmation.
pub struct ExternalMailStepConfirmResponse {
    /// How it ended.
    pub status: ExternalMailStepStatus,
    /// The access token's lifetime in seconds, when signed in.
    pub expires_in: Option<u64>,
    /// Where the app goes after a sign-in.
    pub return_path: Option<String>,
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/external-auth/email-verification/confirm",
    tag = "external-auth",
    operation_id = "auth_external_auth_confirm_email_verification",
    request_body = external::ExternalAuthMailStepConfirmRequest,
    responses(
        (status = 200, description = "Signed in (session cookies set), sign in and link, or paste the link in the starting window", body = inline(ApiResponse<ExternalMailStepConfirmResponse>)),
        (status = 400, description = "The sign-in is gone: start again"),
        (status = 403, description = "Provider disabled, address not allowed, or registration closed"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Confirms the mail step with its mailed link, in the browser that started the sign-in.
pub async fn confirm_email_verification(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<external::ExternalAuthMailStepConfirmRequest>,
) -> Result<HttpResponse> {
    csrf::ensure_request_source_allowed(
        &req,
        state.get_ref().runtime_config(),
        RequestSourceMode::Required,
    )?;
    let cookies = browser_cookies(state.get_ref(), &req);
    let proofs = cookies.iter().map(String::as_str).collect::<Vec<_>>();
    let outcome = external::confirm_mail_step(
        state.get_ref(),
        &req,
        &body.pending,
        &body.token,
        BrowserProofs::new(&proofs),
    )
    .await?;
    let answer = |status| ExternalMailStepConfirmResponse {
        status,
        expires_in: None,
        return_path: None,
    };
    match outcome {
        external::MailStepOutcome::SignedIn {
            session,
            return_path,
        } => {
            let status = match session.status {
                local::AuthTokenStatus::Authenticated => ExternalMailStepStatus::Authenticated,
                local::AuthTokenStatus::PasswordChangeRequired => {
                    ExternalMailStepStatus::PasswordChangeRequired
                }
                local::AuthTokenStatus::AccessReviewRequired => {
                    ExternalMailStepStatus::AccessReviewRequired
                }
            };
            let expires_in = Some(session.expires_in);
            super::authenticated_response_with_body(
                state.get_ref(),
                session,
                ExternalMailStepConfirmResponse {
                    status,
                    expires_in,
                    return_path: Some(return_path),
                },
            )
        }
        external::MailStepOutcome::SignInToLink => Ok(HttpResponse::Ok().json(ApiResponse::ok(
            answer(ExternalMailStepStatus::SignInToLink),
        ))),
        external::MailStepOutcome::PasteInStartingWindow => Ok(HttpResponse::Ok().json(
            ApiResponse::ok(answer(ExternalMailStepStatus::PasteInStartingWindow)),
        )),
    }
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/external-auth/link",
    tag = "external-auth",
    operation_id = "auth_external_auth_describe_link",
    params(external::ExternalAuthPendingSignInQuery),
    responses(
        (status = 200, description = "What the link page shows", body = inline(ApiResponse<external::ExternalLinkDescription>)),
        (status = 400, description = "The sign-in is gone: start again"),
        (status = 401, description = "Not signed in"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Describes the pending sign-in started in this browser, for the signed-in account's link page.
pub async fn describe_link(
    state: web::Data<AppState>,
    req: HttpRequest,
    query: web::Query<external::ExternalAuthPendingSignInQuery>,
) -> Result<HttpResponse> {
    let proof = local::current_user(state.get_ref(), &req).await?.proof()?;
    let cookies = browser_cookies(state.get_ref(), &req);
    let proofs = cookies.iter().map(String::as_str).collect::<Vec<_>>();
    let description = external::describe_link(
        state.get_ref(),
        &proof,
        &query.pending,
        BrowserProofs::new(&proofs),
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(description)))
}

#[derive(Debug, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// The link page's answer.
pub struct ExternalLinkResponse {
    /// Linked now, or already.
    pub status: external::ExternalLinkStatus,
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/external-auth/link",
    tag = "external-auth",
    operation_id = "auth_external_auth_complete_link",
    request_body = external::ExternalAuthPendingSignInRequest,
    responses(
        (status = 200, description = "Linked", body = inline(ApiResponse<ExternalLinkResponse>)),
        (status = 400, description = "The sign-in is gone: start again"),
        (status = 401, description = "Not signed in, or signed in too long ago: sign in again"),
        (status = 403, description = "Provider disabled, or the address is not allowed"),
        (status = 409, description = "The external account or the provider's slot is taken"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Links the pending sign-in started in this browser to the signed-in account.
pub async fn complete_link(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<external::ExternalAuthPendingSignInRequest>,
) -> Result<HttpResponse> {
    let proof = local::current_user(state.get_ref(), &req).await?.proof()?;
    super::ensure_cookie_write_allowed(state.get_ref(), &req)?;
    let cookies = browser_cookies(state.get_ref(), &req);
    let proofs = cookies.iter().map(String::as_str).collect::<Vec<_>>();
    let status = external::complete_link(
        state.get_ref(),
        &req,
        &proof,
        &body.pending,
        BrowserProofs::new(&proofs),
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ExternalLinkResponse { status })))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/external-auth/link/decline",
    tag = "external-auth",
    operation_id = "auth_external_auth_decline_link",
    request_body = external::ExternalAuthPendingSignInRequest,
    responses(
        (status = 200, description = "Declined: nothing links this sign-in later"),
        (status = 400, description = "Not a pending sign-in id"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Declines the pending sign-in started in this browser.
pub async fn decline_link(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<external::ExternalAuthPendingSignInRequest>,
) -> Result<HttpResponse> {
    csrf::ensure_request_source_allowed(
        &req,
        state.get_ref().runtime_config(),
        RequestSourceMode::Required,
    )?;
    let cookies = browser_cookies(state.get_ref(), &req);
    let proofs = cookies.iter().map(String::as_str).collect::<Vec<_>>();
    external::decline_link(state.get_ref(), &body.pending, BrowserProofs::new(&proofs)).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::<()>::ok_empty()))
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
    req: HttpRequest,
    path: web::Path<i64>,
) -> Result<HttpResponse> {
    let id = path.into_inner();
    let proof = local::current_user(state.get_ref(), &req).await?.proof()?;
    if !external::delete_link(state.get_ref(), &proof, id).await? {
        return Err(AsterError::record_not_found(format!(
            "external auth identity link #{id}"
        )));
    }
    Ok(HttpResponse::Ok().json(ApiResponse::<()>::ok_empty()))
}

/// The external sign-in cookies the request carries.
fn browser_cookies(state: &AppState, req: &HttpRequest) -> Vec<String> {
    external_sign_in_cookie_values(req, state.runtime_config().auth().cookie_secure)
}

/// Back to the login page with the error's code (none for a server error).
fn error_redirect(state: &AppState, error: &AsterError) -> HttpResponse {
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
    found(site_url::public_app_url_or_path(
        state.runtime_config(),
        &path,
    ))
}

/// To an app page of the pending sign-in `pending` (the mail step, the link page).
fn page_redirect(state: &AppState, page: &str, pending: &str) -> HttpResponse {
    let path = app_path(&format!("{page}?pending={}", urlencoding::encode(pending)));
    found(site_url::public_app_url_or_path(
        state.runtime_config(),
        &path,
    ))
}

/// Signed in: the session cookies, and on to `return_path`, or first to the access review or the
/// forced password change the session is restricted to.
fn signed_in_redirect(
    state: &AppState,
    session: local::AuthTokenBundle,
    return_path: &str,
) -> Result<HttpResponse> {
    let restricted = match session.status {
        local::AuthTokenStatus::Authenticated => None,
        local::AuthTokenStatus::PasswordChangeRequired => Some(app_path("/force-password-change")),
        local::AuthTokenStatus::AccessReviewRequired => Some(app_path("/access-review")),
    };
    let path = restricted.as_deref().unwrap_or(return_path);
    let location = add_auth_redirect_status(
        site_url::public_app_url_or_path(state.runtime_config(), path),
        AUTH_REDIRECT_LOGIN_SUCCESS,
    );
    super::authenticated_redirect_response(state, session, location)
}

fn found(location: String) -> HttpResponse {
    HttpResponse::Found()
        .append_header((header::LOCATION, location))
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
