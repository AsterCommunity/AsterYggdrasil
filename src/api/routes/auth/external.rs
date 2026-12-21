//! External authentication routes under `/auth/external-auth`.

use super::with_cookies;
use crate::api::dto::{ExternalAuthCallbackQuery, StartExternalAuthReq, validate_request};
use crate::api::middleware::auth::JwtAuth;
use crate::api::middleware::rate_limit::IpRateLimits;
use crate::api::response::ApiResponse;
use crate::config::frontend::app_path;
use crate::config::site_url;
use crate::errors::{AsterError, Result};
use crate::runtime::{AccountRuntimeState as _, AppState};
use crate::services::auth::local::AuthUserInfo;
use crate::services::ops::audit;
use crate::services::{auth::external, auth::local};
use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse, ResponseError as _, web};
use aster_forge_api::{
    CreatedAtCursorQuery, LimitQuery, parse_datetime_id_cursor, parse_string_id_cursor,
};
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_forge_api::{CursorPage, DateTimeIdCursor, StringIdCursor};
use aster_forge_auth::browser::RequestSourceMode;
use aster_forge_auth::cookies::{CookieHeaders, CookieIntent, CookieTransport};
use aster_forge_auth::external::store::Unlink;
use aster_forge_middleware::browser::BrowserHeaders;
use aster_yggdrasil_model::types::external_auth::ExternalAuthProviderKind;
use serde::{Deserialize, Serialize};

const AUTH_REDIRECT_PARAM: &str = "auth_redirect";
const AUTH_REDIRECT_LOGIN_SUCCESS: &str = "login_success";
/// The app page of the mail step (the mailed link opens it too, at Forge's link URL).
const EXTERNAL_MAIL_STEP_PAGE: &str = "/external-auth/confirm-email";
/// The app page where a signed-in account links a pending sign-in.
const EXTERNAL_LINK_PAGE: &str = "/external-auth/link";

/// Builds the external identity endpoints scope nested inside the `/auth`
/// scope (served at `/api/v1/auth/external-auth`): provider discovery, the
/// sign-in (start, callback, mail step, link page), and link management for
/// the signed-in user.
///
/// The per-IP `auth` tier (shared with the `/auth` credential endpoints)
/// wraps the flow endpoints: login start and the provider callback (it
/// carries the authorization code and state), the mail step (it sends mail
/// and confirms a mailed link) and the link page. Provider discovery carries the
/// `public` tier and the session-authenticated link management the `api`
/// tier, which runs before `JwtAuth` so an over-limit client is rejected
/// before its token is verified.
///
/// Nesting this scope inside [`super::configure`] instead of registering it
/// as a sibling of `/auth` keeps every URL identical while removing the
/// registration-order hazard: actix matches scope prefixes first and never
/// backtracks, so a `/auth` scope registered before a sibling
/// `/auth/external-auth` would swallow the subtree's requests into its own
/// 404.
pub(super) fn scope(rate_limits: &IpRateLimits) -> actix_web::Scope {
    web::scope("/external-auth")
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
            web::resource("/callback")
                .wrap(rate_limits.auth())
                .route(web::get().to(finish_login)),
        )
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
        (status = 403, description = "Provider is disabled, or the request does not come from a page of this site"),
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
    // A page starts the sign-in; its flow cookie is set only on a request from it.
    let _source = super::ensure_trusted_source(state.get_ref(), &req, RequestSourceMode::Required)?;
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
    Ok(
        with_cookies(state.get_ref(), &req, HttpResponse::Ok(), &started.cookies)?.json(
            ApiResponse::ok(external::ExternalAuthStartLoginResponse {
                authorization_url: started.answer.authorization_url,
            }),
        ),
    )
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/external-auth/callback",
    tag = "external-auth",
    operation_id = "auth_external_auth_finish_login",
    params(ExternalAuthCallbackQuery),
    responses(
        (status = 302, description = "Signed in, or sent to the mail step or the link page, or back to the login page with an error code"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Takes every provider's callback in the browser that started the sign-in (the provider is the
/// login flow's): signs in with session cookies, or sends the browser to the mail step (an address
/// to confirm) or the link page (an account has the address: its owner signs in and links).
pub async fn finish_login(
    state: web::Data<AppState>,
    req: HttpRequest,
    query: web::Query<ExternalAuthCallbackQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let query = external::ExternalAuthCallbackQuery {
        code: query.code.clone(),
        state: query.state.clone(),
        error: query.error.clone(),
        error_description: query.error_description.clone(),
    };
    let cookies = FlowCookies::of(state.get_ref(), &req)?;
    let finished = match external::finish_login(state.get_ref(), &req, &query, cookies.read()).await
    {
        Ok(finished) => finished,
        Err(error) => return Ok(error_redirect(state.get_ref(), &error)),
    };
    let mut cleared = finished.cookies;
    let location = match finished.answer {
        Ok(external::ExternalCallbackOutcome::SignedIn {
            session,
            return_path,
        }) => {
            let location = signed_in_location(state.get_ref(), &session, &return_path);
            cleared.splice(0..0, session.cookies().iter().cloned());
            location
        }
        Ok(external::ExternalCallbackOutcome::SignInToLink { pending }) => {
            page_location(state.get_ref(), EXTERNAL_LINK_PAGE, pending.as_str())
        }
        Ok(external::ExternalCallbackOutcome::VerificationRequired { pending }) => {
            page_location(state.get_ref(), EXTERNAL_MAIL_STEP_PAGE, pending.as_str())
        }
        Err(error) => error_location(state.get_ref(), &error),
    };
    let mut builder = HttpResponse::Found();
    builder.append_header((header::LOCATION, location));
    Ok(with_cookies(state.get_ref(), &req, builder, &cleared)?.finish())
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
        (status = 403, description = "Provider disabled, address not allowed, registration closed, or the request does not come from a page of this site"),
        (status = 429, description = "Too many mails for this sign-in, or the per-IP auth rate limit"),
    ),
)]
/// Mails a link confirming an address for a pending sign-in started in this browser.
pub async fn start_email_verification(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<external::ExternalAuthMailStepRequest>,
) -> Result<HttpResponse> {
    // No session is issued here: the check is the step's own.
    let _source = super::ensure_trusted_source(state.get_ref(), &req, RequestSourceMode::Required)?;
    let cookies = FlowCookies::of(state.get_ref(), &req)?;
    let requested = external::request_mail_step(
        state.get_ref(),
        &req,
        &body.pending,
        &body.email,
        cookies.read(),
    )
    .await?;
    respond(
        state.get_ref(),
        &req,
        requested.answer.map(|()| ApiResponse::<()>::ok_empty()),
        &requested.cookies,
    )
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
        (status = 403, description = "Provider disabled, address not allowed, registration closed, or the request does not come from a page of this site"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Confirms the mail step with its mailed link, in the browser that started the sign-in.
pub async fn confirm_email_verification(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<external::ExternalAuthMailStepConfirmRequest>,
) -> Result<HttpResponse> {
    let checked = super::ensure_trusted_source(state.get_ref(), &req, RequestSourceMode::Required)?;
    let cookies = FlowCookies::of(state.get_ref(), &req)?;
    let confirmed = external::confirm_mail_step(
        state.get_ref(),
        checked,
        &req,
        &body.pending,
        &body.token,
        cookies.read(),
    )
    .await?;
    let mut cleared = confirmed.cookies;
    let answer = |status| ExternalMailStepConfirmResponse {
        status,
        expires_in: None,
        return_path: None,
    };
    let body = confirmed.answer.map(|outcome| match outcome {
        external::MailStepOutcome::SignedIn {
            session,
            return_path,
        } => {
            let response = session.response();
            let status = match response.status {
                local::AuthTokenStatus::Authenticated => ExternalMailStepStatus::Authenticated,
                local::AuthTokenStatus::PasswordChangeRequired => {
                    ExternalMailStepStatus::PasswordChangeRequired
                }
                local::AuthTokenStatus::AccessReviewRequired => {
                    ExternalMailStepStatus::AccessReviewRequired
                }
            };
            cleared.splice(0..0, session.cookies().iter().cloned());
            ExternalMailStepConfirmResponse {
                status,
                expires_in: Some(response.expires_in),
                return_path: Some(return_path),
            }
        }
        external::MailStepOutcome::SignInToLink => answer(ExternalMailStepStatus::SignInToLink),
        external::MailStepOutcome::PasteInStartingWindow => {
            answer(ExternalMailStepStatus::PasteInStartingWindow)
        }
    });
    respond(state.get_ref(), &req, body.map(ApiResponse::ok), &cleared)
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
    let cookies = FlowCookies::of(state.get_ref(), &req)?;
    let description =
        external::describe_link(state.get_ref(), &proof, &query.pending, cookies.read()).await?;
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
        (status = 401, description = "Not signed in"),
        (status = 403, description = "Provider disabled, or the address is not allowed; or `auth.recent_sign_in_required`: signed in too long ago, confirm it's you (`/auth/reverify`) and repeat"),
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
    // The session's own check (source and CSRF for a cookie request) runs here.
    let proof = local::current_user(state.get_ref(), &req).await?.proof()?;
    let cookies = FlowCookies::of(state.get_ref(), &req)?;
    let completed =
        external::complete_link(state.get_ref(), &req, &proof, &body.pending, cookies.read())
            .await?;
    respond(
        state.get_ref(),
        &req,
        completed
            .answer
            .map(|status| ApiResponse::ok(ExternalLinkResponse { status })),
        &completed.cookies,
    )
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
        (status = 403, description = "The request does not come from a page of this site"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Declines the pending sign-in started in this browser.
pub async fn decline_link(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<external::ExternalAuthPendingSignInRequest>,
) -> Result<HttpResponse> {
    // No session is issued here: the check is the step's own.
    let _source = super::ensure_trusted_source(state.get_ref(), &req, RequestSourceMode::Required)?;
    let cookies = FlowCookies::of(state.get_ref(), &req)?;
    let declined = external::decline_link(state.get_ref(), &body.pending, cookies.read()).await?;
    respond(
        state.get_ref(),
        &req,
        declined.answer.map(|()| ApiResponse::<()>::ok_empty()),
        &declined.cookies,
    )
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
    let signed_in = local::current_user(state.get_ref(), &req).await?;
    let user_id = signed_in.user().id();
    let proof = signed_in.proof()?;
    // Snapshot before the unlink: afterwards the identity row is gone, and the entry names
    // what was removed (AsterDrive's unlink audit does the same). A link another session
    // removed between the snapshot and the delete is answered not-found and audits nothing.
    let snapshot = external::list_links_paginated(
        state.get_ref(),
        user_id,
        aster_forge_api::PageLimit::new(100, 100),
        None,
    )
    .await?
    .items
    .into_iter()
    .find(|link| link.id == id);
    if let Unlink::NotLinked = external::delete_link(state.get_ref(), &proof, id).await? {
        return Err(AsterError::record_not_found(format!(
            "external auth identity link #{id}"
        )));
    }
    audit::log_with_details(
        state.get_ref(),
        &audit::AuditContext::from_request(&req, user_id),
        audit::AuditAction::UserExternalAuthUnlink,
        audit::AuditEntityType::ExternalAuthIdentity,
        Some(id),
        snapshot.as_ref().map(|link| link.provider_key.as_str()),
        || {
            snapshot.as_ref().and_then(|link| {
                audit::details(ExternalAuthUnlinkAuditDetails {
                    provider_key: &link.provider_key,
                    issuer: &link.issuer,
                    subject: &link.subject,
                })
            })
        },
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::<()>::ok_empty()))
}

/// Audit details of one unlinked external identity, as the snapshot before the unlink saw it.
#[derive(Serialize)]
struct ExternalAuthUnlinkAuditDetails<'a> {
    /// Provider row the identity linked through.
    provider_key: &'a str,
    /// Issuer namespace the identity was created under.
    issuer: &'a str,
    /// Subject the provider named the account by.
    subject: &'a str,
}

/// A request's Forge cookies, as the external sign-in's steps read them: with the request's own
/// transport (its scheme and the configured public origins decide the `__Host-` names).
struct FlowCookies<'r> {
    headers: BrowserHeaders<'r>,
    transport: CookieTransport,
}

impl<'r> FlowCookies<'r> {
    /// The cookies of `req`.
    ///
    /// # Errors
    ///
    /// An internal error without the request's origin (the client-address middleware is
    /// missing).
    fn of(state: &AppState, req: &'r HttpRequest) -> Result<Self> {
        let headers = BrowserHeaders::from_actix(req)?;
        let transport = state
            .accounts()
            .browser(state.runtime_config())
            .transport(&headers.request());
        Ok(Self { headers, transport })
    }

    /// The request's `Cookie` headers, as Forge's flows read them.
    fn read(&self) -> CookieHeaders<'_> {
        CookieHeaders::new(self.headers.request().cookie_headers, self.transport)
    }
}

/// `body`'s `200`, or the error's own answer, with `cookies` set or cleared either way: a
/// refused step still clears what Forge cleared.
fn respond<T: Serialize>(
    state: &AppState,
    req: &HttpRequest,
    body: Result<ApiResponse<T>>,
    cookies: &[CookieIntent],
) -> Result<HttpResponse> {
    match body {
        Ok(body) => Ok(with_cookies(state, req, HttpResponse::Ok(), cookies)?.json(body)),
        Err(error) => {
            let refused = error.error_response();
            let mut builder = HttpResponse::build(refused.status());
            for (name, value) in refused.headers() {
                builder.append_header((name.clone(), value.clone()));
            }
            Ok(with_cookies(state, req, builder, cookies)?.body(refused.into_body()))
        }
    }
}

/// Back to the login page with the error, as a redirect without cookies (the sign-in never read
/// any).
fn error_redirect(state: &AppState, error: &AsterError) -> HttpResponse {
    found(error_location(state, error))
}

/// The login page with the error's code (none for a server error).
fn error_location(state: &AppState, error: &AsterError) -> String {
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
    site_url::public_app_url_or_path(state.runtime_config(), &path)
}

/// An app page of the pending sign-in `pending` (the mail step, the link page).
fn page_location(state: &AppState, page: &str, pending: &str) -> String {
    let path = app_path(&format!("{page}?pending={}", urlencoding::encode(pending)));
    site_url::public_app_url_or_path(state.runtime_config(), &path)
}

/// Signed in: on to `return_path`, or first to the access review or the forced password change
/// the session is restricted to.
fn signed_in_location(
    state: &AppState,
    session: &local::PanelSession,
    return_path: &str,
) -> String {
    let restricted = match session.response().status {
        local::AuthTokenStatus::Authenticated => None,
        local::AuthTokenStatus::PasswordChangeRequired => Some(app_path("/force-password-change")),
        local::AuthTokenStatus::AccessReviewRequired => Some(app_path("/access-review")),
    };
    let path = restricted.as_deref().unwrap_or(return_path);
    add_auth_redirect_status(
        site_url::public_app_url_or_path(state.runtime_config(), path),
        AUTH_REDIRECT_LOGIN_SUCCESS,
    )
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
