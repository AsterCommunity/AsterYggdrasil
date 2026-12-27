//! Yggdrasil authserver token lifecycle endpoints.

use super::yggdrasil_error_response;
use crate::api::dto::validate_request;
use crate::runtime::AppState;
use crate::services::yggdrasil::session_flow::{self, YggdrasilError, YggdrasilErrorKind};
use actix_web::{HttpRequest, HttpResponse, web};
#[cfg(all(debug_assertions, feature = "openapi"))]
#[cfg(all(debug_assertions, feature = "openapi"))]
use aster_yggdrasil_protocol::YggdrasilErrorBody;
use aster_yggdrasil_protocol::{
    YggdrasilAuthenticateReq, YggdrasilRefreshReq, YggdrasilSignoutReq, YggdrasilTokenReq,
};

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/authenticate",
    tag = "yggdrasil",
    operation_id = "yggdrasil_authenticate",
    request_body = YggdrasilAuthenticateReq,
    responses(
        (status = 200, description = "Yggdrasil access token and available profiles", body = aster_yggdrasil_protocol::YggdrasilAuthenticateResp),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid credentials or forbidden profile", body = YggdrasilErrorBody),
        (status = 429, description = "Per-IP rate limit, the identifier's attempt bucket or login failure backoff", body = YggdrasilErrorBody),
    ),
)]
/// Authenticates a player by name and password (`authserver/authenticate`),
/// returning a Yggdrasil access token and the account's available profiles.
///
/// Order: per-IP limit (route middleware) -> request validation -> Forge's
/// verifier (the identifier-and-source failure backoff, then the identifier's
/// attempt bucket) -> credentials. A request the IP limit rejects never reaches
/// the backoff, so it neither counts as a failure nor extends a running block.
pub async fn authenticate(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<YggdrasilAuthenticateReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        username_len = body.username.len(),
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        request_user = body.request_user,
        "received yggdrasil authenticate request"
    );
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil authenticate request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    // The per-account failure backoff is Forge's verifier's, keyed by the account's identifier
    // and the client address: it runs before any account lookup or password hash.
    match session_flow::authenticate(state.get_ref(), body, &req).await {
        Ok(session_flow::LauncherSignIn::Backoff {
            retry_after_seconds,
        }) => {
            tracing::warn!(
                retry_after_seconds,
                "yggdrasil authenticate rejected by login failure backoff"
            );
            crate::api::middleware::yggdrasil_rate_limit::too_many_requests_response(
                retry_after_seconds,
            )
        }
        Ok(session_flow::LauncherSignIn::Done(response)) => {
            tracing::debug!(
                available_profile_count = response.available_profiles.len(),
                selected_profile = response.selected_profile.is_some(),
                includes_user = response.user.is_some(),
                "yggdrasil authenticate request completed"
            );
            HttpResponse::Ok().json(response)
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/refresh",
    tag = "yggdrasil",
    operation_id = "yggdrasil_refresh",
    request_body = YggdrasilRefreshReq,
    responses(
        (status = 200, description = "Refreshed Yggdrasil access token", body = aster_yggdrasil_protocol::YggdrasilRefreshResp),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid or forbidden token", body = YggdrasilErrorBody),
    ),
)]
/// Renews a Yggdrasil access token with its client token
/// (`authserver/refresh`), optionally switching the selected profile.
pub async fn refresh(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<YggdrasilRefreshReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        has_selected_profile = body.selected_profile.is_some(),
        request_user = body.request_user,
        "received yggdrasil refresh request"
    );
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil refresh request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::refresh(state.get_ref(), body, &req).await {
        Ok(response) => {
            tracing::debug!(
                selected_profile = response.selected_profile.is_some(),
                includes_user = response.user.is_some(),
                "yggdrasil refresh request completed"
            );
            HttpResponse::Ok().json(response)
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/validate",
    tag = "yggdrasil",
    operation_id = "yggdrasil_validate",
    request_body = YggdrasilTokenReq,
    responses(
        (status = 204, description = "Token is valid"),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid token", body = YggdrasilErrorBody),
    ),
)]
/// Checks whether a Yggdrasil access token is still usable
/// (`authserver/validate`), answering 204 when it is.
pub async fn validate(
    state: web::Data<AppState>,
    body: web::Json<YggdrasilTokenReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        "received yggdrasil validate request"
    );
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil validate request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::validate(state.get_ref(), body).await {
        Ok(()) => {
            tracing::debug!("yggdrasil validate request completed");
            HttpResponse::NoContent().finish()
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/invalidate",
    tag = "yggdrasil",
    operation_id = "yggdrasil_invalidate",
    request_body = YggdrasilTokenReq,
    responses(
        (status = 204, description = "Token invalidated or already unusable"),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid token", body = YggdrasilErrorBody),
    ),
)]
/// Revokes one Yggdrasil access token (`authserver/invalidate`), succeeding
/// even when the token is already unusable.
pub async fn invalidate(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<YggdrasilTokenReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        "received yggdrasil invalidate request"
    );
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil invalidate request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::invalidate(state.get_ref(), body, &req).await {
        Ok(()) => {
            tracing::debug!("yggdrasil invalidate request completed");
            HttpResponse::NoContent().finish()
        }
        Err(error) => yggdrasil_error_response(error),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/yggdrasil/authserver/signout",
    tag = "yggdrasil",
    operation_id = "yggdrasil_signout",
    request_body = YggdrasilSignoutReq,
    responses(
        (status = 204, description = "All tokens for the account were revoked"),
        (status = 400, description = "Invalid request", body = YggdrasilErrorBody),
        (status = 403, description = "Invalid credentials", body = YggdrasilErrorBody),
        (status = 429, description = "Per-IP rate limit, the identifier's attempt bucket or login failure backoff", body = YggdrasilErrorBody),
    ),
)]
/// Revokes every launcher session of an account using name and password instead
/// of a token (`authserver/signout`); per-IP limited (route middleware), then
/// limited by Forge's verifier like `authenticate`.
pub async fn signout(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<YggdrasilSignoutReq>,
) -> HttpResponse {
    let body = body.into_inner();
    tracing::debug!(
        username_len = body.username.len(),
        "received yggdrasil signout request"
    );
    if let Err(error) = validate_request(&body) {
        tracing::debug!(
            message = %error.message(),
            "yggdrasil signout request validation failed"
        );
        return yggdrasil_error_response(YggdrasilError::with_detail(
            YggdrasilErrorKind::BadRequest,
            error.message(),
        ));
    }
    match session_flow::signout(state.get_ref(), &body.username, &body.password, &req).await {
        Ok(session_flow::LauncherSignIn::Backoff {
            retry_after_seconds,
        }) => crate::api::middleware::yggdrasil_rate_limit::too_many_requests_response(
            retry_after_seconds,
        ),
        Ok(session_flow::LauncherSignIn::Done(())) => {
            tracing::debug!("yggdrasil signout request completed");
            HttpResponse::NoContent().finish()
        }
        Err(error) => yggdrasil_error_response(error),
    }
}
