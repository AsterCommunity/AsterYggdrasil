//! Unauthenticated account routes: bootstrap check, captcha, first-admin
//! setup, registration and activation, password reset,
//! and invitation acceptance.

use super::{authenticated_response, authenticated_response_with_body, ensure_trusted_source};
use crate::api::dto::{
    AcceptUserInvitationReq, ActionMessageResp, ActivateAccountReq, CheckResp,
    PasswordResetConfirmReq, PasswordResetPreviewQuery, PasswordResetRequestReq, RegisterReq,
    ResendRegisterActivationReq, SetupReq, validate_request,
};
use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::{AccountRuntimeState as _, AppState};
use crate::services::auth::request::request_origin;
use crate::services::{auth::captcha, auth::local, ops::audit, user};
use actix_web::{HttpRequest, HttpResponse, web};
use aster_forge_auth::browser::RequestSourceMode;

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/check",
    tag = "auth",
    operation_id = "check_auth_state",
    responses(
        (status = 200, description = "Authentication bootstrap state", body = inline(ApiResponse<CheckResp>)),
        (status = 429, description = "Per-IP public rate limit"),
    ),
)]
/// Reports the auth bootstrap state: whether any user exists, so the frontend
/// can choose between first-time setup and the normal login flow.
pub async fn check(state: web::Data<AppState>) -> Result<HttpResponse> {
    tracing::debug!("auth check request received");
    let initialized = crate::services::auth::local::has_any_user(state.get_ref()).await?;
    tracing::debug!(initialized, "auth check request completed");
    Ok(HttpResponse::Ok().json(ApiResponse::ok(CheckResp { initialized })))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/captcha/policy",
    tag = "auth",
    operation_id = "get_captcha_policy",
    responses(
        (status = 200, description = "Public captcha requirement policy", body = inline(ApiResponse<crate::api::dto::PublicCaptchaPolicyResp>)),
        (status = 429, description = "Per-IP public rate limit"),
    ),
)]
/// Returns which flows currently require a captcha challenge, letting clients
/// render the captcha UI before login, registration, or invitation acceptance.
pub async fn captcha_policy(state: web::Data<AppState>) -> Result<HttpResponse> {
    let policy = state.captcha().public_policy();
    Ok(
        HttpResponse::Ok().json(ApiResponse::ok(crate::api::dto::PublicCaptchaPolicyResp {
            enabled: policy.enabled,
            login_required: policy.login_required,
            register_required: policy.register_required,
            invitation_accept_required: policy.invitation_accept_required,
            register_activation_resend_required: policy.register_activation_resend_required,
        })),
    )
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/captcha",
    tag = "auth",
    operation_id = "issue_captcha",
    responses(
        (status = 200, description = "Captcha challenge issued", body = inline(ApiResponse<captcha::CaptchaChallengeResponse>)),
        (status = 429, description = "Per-IP public rate limit"),
    ),
)]
/// Issues a captcha challenge to be answered by a subsequent
/// captcha-protected request.
pub async fn issue_captcha(state: web::Data<AppState>) -> Result<HttpResponse> {
    let challenge = captcha::issue_challenge(state.get_ref()).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(challenge)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/setup",
    tag = "auth",
    operation_id = "setup_first_admin",
    request_body = SetupReq,
    responses(
        (status = 200, description = "First admin account created and session cookies issued", body = inline(ApiResponse<local::AuthTokenResponse>)),
        (status = 400, description = "System is already initialized or input is invalid"),
        (status = 403, description = "The request names another site as its source"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Creates the first admin account on an uninitialized instance and issues
/// session cookies; rejected once any user account already exists. No session vouches for it,
/// so a request naming another site as its source is refused, as at sign-in.
pub async fn setup(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<SetupReq>,
) -> Result<HttpResponse> {
    tracing::debug!(
        username_len = body.username.len(),
        has_public_site_url = body.public_site_url.is_some(),
        "auth setup request received"
    );
    validate_request(&*body)?;
    let checked = ensure_trusted_source(
        state.get_ref(),
        &req,
        RequestSourceMode::OptionalWhenPresent,
    )?;
    let session = local::setup_first_admin(
        state.get_ref(),
        checked,
        &body.username,
        &body.email,
        &body.password,
        body.public_site_url.as_deref(),
        &req,
    )
    .await?;
    authenticated_response(state.get_ref(), &req, &session)
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/register",
    tag = "auth",
    operation_id = "register",
    request_body = RegisterReq,
    responses(
        (status = 200, description = "User account created; session cookies are issued when activation is not required", body = inline(ApiResponse<local::RegisterResponse>)),
        (status = 400, description = "Input is invalid"),
        (status = 403, description = "Registration is disabled, or a registration that signs in names another site as its source"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Registers a new account, issuing session cookies immediately when activation
/// is not required and otherwise leaving the account pending email activation. A registration
/// that signs in (no activation, or the instance's first account, which is setup by another
/// door) is refused when it names another site as its source, as at sign-in; one awaiting
/// activation issues no session.
pub async fn register(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<RegisterReq>,
) -> Result<HttpResponse> {
    tracing::debug!(
        username_len = body.username.len(),
        "auth register request received"
    );
    validate_request(&*body)?;
    // A registration signs in when it needs no activation, or when it creates the instance's
    // first account. One reading of the policy decides both the check and the registration; an
    // account that ever existed keeps counting, so a later registration is never the first.
    let policy = *state.runtime_config().auth();
    let checked =
        if !policy.register_activation_enabled || !local::has_any_user(state.get_ref()).await? {
            Some(ensure_trusted_source(
                state.get_ref(),
                &req,
                RequestSourceMode::OptionalWhenPresent,
            )?)
        } else {
            None
        };
    captcha::verify_if_required(
        state.get_ref(),
        captcha::CaptchaRequirement::Register,
        body.captcha_challenge_id.as_deref(),
        body.captcha_answer.as_deref(),
    )
    .await?;
    let data = local::register(
        state.get_ref(),
        policy,
        checked,
        &body.username,
        &body.email,
        &body.password,
        &req,
    )
    .await?;
    let response = data.response();
    match data {
        local::RegisterOutcome::SignedIn(session) => {
            authenticated_response_with_body(state.get_ref(), &req, &session, response)
        }
        local::RegisterOutcome::CheckYourMail => {
            Ok(HttpResponse::Ok().json(ApiResponse::ok(response)))
        }
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/register/resend",
    tag = "auth",
    operation_id = "resend_register_activation",
    request_body = ResendRegisterActivationReq,
    responses(
        (status = 200, description = "Activation resend request accepted", body = inline(ApiResponse<ActionMessageResp>)),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Re-sends the registration activation email for a pending account; the
/// response does not reveal whether the identifier matches a real account.
pub async fn resend_register_activation(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<ResendRegisterActivationReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    captcha::verify_if_required(
        state.get_ref(),
        captcha::CaptchaRequirement::RegisterActivationResend,
        body.captcha_challenge_id.as_deref(),
        body.captcha_answer.as_deref(),
    )
    .await?;
    local::request_activation(
        state.get_ref(),
        &body.identifier,
        &request_origin(&req)?,
        audit::AuditRequestInfo::from_request(&req),
    )?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ActionMessageResp {
        message: "If the account can be reactivated, an activation email will be sent".to_string(),
    })))
}

fn link_not_valid() -> crate::errors::AsterError {
    crate::errors::AsterError::validation_error_code(
        AsterErrorCode::AuthLinkNotValid,
        "the link is not valid any more",
    )
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/register/activate",
    tag = "auth",
    operation_id = "activate_account",
    request_body = ActivateAccountReq,
    responses(
        (status = 200, description = "Account activated and session cookies issued", body = inline(ApiResponse<local::AuthTokenResponse>)),
        (status = 400, description = "The link is not valid any more"),
        (status = 401, description = "Wrong password"),
        (status = 403, description = "The request names another site as its source"),
        (status = 429, description = "Per-IP auth rate limit or sign-in backoff"),
    ),
)]
/// Activates a self-registered account with its mailed link and its password, and signs it in.
pub async fn activate_account(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<ActivateAccountReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    // It signs in without a session: checked before the link is used, as at sign-in.
    let checked = ensure_trusted_source(
        state.get_ref(),
        &req,
        RequestSourceMode::OptionalWhenPresent,
    )?;
    match local::confirm_activation(state.get_ref(), checked, &body.token, &body.password, &req)
        .await?
    {
        local::ActivationOutcome::SignedIn(session) => {
            authenticated_response(state.get_ref(), &req, &session)
        }
        local::ActivationOutcome::LinkNotValid => Err(link_not_valid()),
    }
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/password/reset/request",
    tag = "auth",
    operation_id = "request_password_reset",
    request_body = PasswordResetRequestReq,
    responses(
        (status = 200, description = "Password reset request accepted", body = inline(ApiResponse<ActionMessageResp>)),
        (status = 400, description = "Invalid email input"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Accepts a password reset request; a reset link is mailed when the address belongs to an
/// account that may have one. The response is the same for every address.
pub async fn request_password_reset(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<PasswordResetRequestReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    local::request_password_reset(
        state.get_ref(),
        &body.email,
        &request_origin(&req)?,
        audit::AuditRequestInfo::from_request(&req),
    )?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ActionMessageResp {
        message: "If the account is eligible, a password reset email will be sent".to_string(),
    })))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/password/reset/preview",
    tag = "auth",
    operation_id = "preview_password_reset",
    params(PasswordResetPreviewQuery),
    responses(
        (status = 200, description = "What the reset link would do", body = inline(ApiResponse<local::PasswordResetPreview>)),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Tells the reset page, before its form, whether the link works and whether the reset also
/// removes the account's passkeys, linked sign-ins and launcher sessions.
pub async fn preview_password_reset(
    state: web::Data<AppState>,
    query: web::Query<PasswordResetPreviewQuery>,
) -> Result<HttpResponse> {
    validate_request(&*query)?;
    let preview = local::preview_password_reset(state.get_ref(), &query.token).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(preview)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/password/reset/confirm",
    tag = "auth",
    operation_id = "confirm_password_reset",
    request_body = PasswordResetConfirmReq,
    responses(
        (status = 200, description = "Password reset; with a session, its cookies are issued for reviewing access", body = inline(ApiResponse<local::PasswordResetResponse>)),
        (status = 400, description = "The link is not valid any more, or the password breaks the rules"),
        (status = 403, description = "The request names another site as its source"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Sets the new password with the mailed reset link and signs the account in, restricted to
/// reviewing its access.
pub async fn confirm_password_reset(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<PasswordResetConfirmReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    // It signs in without a session: checked before the link is used, as at sign-in.
    let checked = ensure_trusted_source(
        state.get_ref(),
        &req,
        RequestSourceMode::OptionalWhenPresent,
    )?;
    match local::confirm_password_reset(
        state.get_ref(),
        checked,
        &body.token,
        &body.new_password,
        &req,
    )
    .await?
    {
        local::PasswordResetOutcome::SignedIn(session) => {
            let body = local::PasswordResetResponse {
                session: Some(session.response()),
            };
            authenticated_response_with_body(state.get_ref(), &req, &session, body)
        }
        local::PasswordResetOutcome::SignInLater => Ok(HttpResponse::Ok().json(ApiResponse::ok(
            local::PasswordResetResponse { session: None },
        ))),
        local::PasswordResetOutcome::LinkNotValid => Err(link_not_valid()),
    }
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/invitations/{token}",
    tag = "auth",
    operation_id = "verify_user_invitation",
    params(("token" = String, Path, description = "Invitation token")),
    responses(
        (status = 200, description = "The invitation's address and end", body = inline(ApiResponse<crate::services::user::invitation::PublicUserInvitationInfo>)),
        (status = 400, description = "`auth.link_not_valid`: the link does not work any more"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Returns the invited address and the invitation's end for the acceptance page, before its
/// form. The token is the one the mailed link's fragment carries.
pub async fn verify_user_invitation(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let info = user::invitation::find_public_invitation(state.get_ref(), &path).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(info)))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/invitations/{token}/accept",
    tag = "auth",
    operation_id = "accept_user_invitation",
    params(("token" = String, Path, description = "Invitation token")),
    request_body = AcceptUserInvitationReq,
    responses(
        (status = 201, description = "Invitation accepted: the account exists, its address proven; sign in next", body = inline(ApiResponse<local::AuthUserInfo>)),
        (status = 400, description = "`auth.link_not_valid`, a taken username or address, or a validation error"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Accepts an invitation with its mailed link's token: creates the invited account with the
/// supplied username and password (Forge audits it) and returns the new user's info. It issues
/// no session: the invitee signs in next.
pub async fn accept_user_invitation(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<String>,
    body: web::Json<AcceptUserInvitationReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    captcha::verify_if_required(
        state.get_ref(),
        captcha::CaptchaRequirement::InvitationAccept,
        body.captcha_challenge_id.as_deref(),
        body.captcha_answer.as_deref(),
    )
    .await?;
    let user_id = user::invitation::accept_invitation(
        state.get_ref(),
        &path,
        &body.username,
        &body.password,
        &audit::AuditRequestInfo::from_request(&req),
    )
    .await?;
    let user = crate::services::user::account::AccountUser::find(
        state.writer_db(),
        state.accounts().accounts(),
        aster_forge_auth::AccountId::new(user_id),
    )
    .await?
    .ok_or_else(|| {
        // Accepting the invitation created the account; losing its row right after is an
        // invariant failure, not a missing resource a public caller may probe for.
        tracing::error!(user_id, "accepted invitation left no account row");
        crate::errors::AsterError::internal_error(format!(
            "accepted invitation left no account row for user #{user_id}"
        ))
    })?;
    let user_info = local::auth_user_info(state.get_ref(), &user).await?;
    Ok(HttpResponse::Created().json(ApiResponse::ok(user_info)))
}
