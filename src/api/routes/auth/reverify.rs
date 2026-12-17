//! "Confirm it's you" routes: an operation that needs a recent sign-in answers
//! `403 auth.recent_sign_in_required`; the signed-in user confirms with the account's password or
//! a passkey here, and the client repeats the operation. The session goes on as it is: no cookie
//! is set, no session ends.

use crate::api::dto::{PasskeyLoginFinishReq, ReverifyPasswordReq, validate_request};
use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::auth::{local, passkey};
use actix_web::{HttpRequest, HttpResponse, web};

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/reverify",
    tag = "auth",
    operation_id = "reverify_with_password",
    request_body = ReverifyPasswordReq,
    responses(
        (status = 200, description = "Confirmed: the session counts as just signed in; repeat the operation"),
        (status = 401, description = "Wrong password (`auth.credentials_failed`), or the session has ended (`auth.sign_in_again`)"),
        (status = 403, description = "CSRF token missing or invalid, or the request names another site as its source"),
        (status = 429, description = "Per-IP auth rate limit or login failure backoff"),
    ),
    security(("bearer" = [])),
)]
/// Confirms the signed-in user with the account's password, through the sign-in's verifier and
/// backoff: the session counts as just signed in.
pub async fn reverify_with_password(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<ReverifyPasswordReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    // A cookie request's source and CSRF token are checked here.
    let user = local::current_user(state.get_ref(), &req).await?;
    match local::reverify_with_password(state.get_ref(), &user, &body.password, &req).await? {
        local::PasswordReverification::Confirmed => {
            Ok(HttpResponse::Ok().json(ApiResponse::<()>::ok_empty()))
        }
        local::PasswordReverification::Backoff {
            retry_after_seconds,
        } => {
            tracing::warn!(
                retry_after_seconds,
                "reverify rejected by login failure backoff"
            );
            Ok(crate::api::middleware::rate_limit::too_many_requests_response(retry_after_seconds))
        }
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/reverify/passkey/start",
    tag = "auth",
    operation_id = "start_passkey_reverify",
    responses(
        (status = 200, description = "Passkey assertion challenge", body = inline(ApiResponse<passkey::PasskeyLoginStartResp>)),
        (status = 401, description = "Not signed in"),
        (status = 403, description = "CSRF token missing or invalid, passkey sign-in is off, or the request names another site as its source"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Begins a confirmation with a passkey: a `WebAuthn` assertion challenge.
pub async fn start_passkey_reverify(
    state: web::Data<AppState>,
    req: HttpRequest,
) -> Result<HttpResponse> {
    local::current_user(state.get_ref(), &req).await?;
    let resp = passkey::start_reverify(state.get_ref()).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(resp)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/reverify/passkey/finish",
    tag = "auth",
    operation_id = "finish_passkey_reverify",
    request_body = PasskeyLoginFinishReq,
    responses(
        (status = 200, description = "Confirmed: the session counts as just signed in; repeat the operation"),
        (status = 401, description = "The assertion does not verify or the passkey is another account's (`auth.credentials_failed`), or the session has ended (`auth.sign_in_again`)"),
        (status = 403, description = "CSRF token missing or invalid, passkey sign-in is off, or the request names another site as its source"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
    security(("bearer" = [])),
)]
/// Confirms the signed-in user with one of the account's passkeys.
pub async fn finish_passkey_reverify(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<PasskeyLoginFinishReq>,
) -> Result<HttpResponse> {
    let user = local::current_user(state.get_ref(), &req).await?;
    passkey::finish_reverify(
        state.get_ref(),
        &user,
        &body.flow_id,
        body.credential.clone(),
        &req,
    )
    .await?;
    Ok(HttpResponse::Ok().json(ApiResponse::<()>::ok_empty()))
}
