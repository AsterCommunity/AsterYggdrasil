//! Unauthenticated account routes: bootstrap check, captcha, first-admin
//! setup, registration and activation, contact verification, password reset,
//! and invitation acceptance.

use super::{authenticated_response, authenticated_response_with_body};
use crate::api::dto::{
    AcceptUserInvitationReq, ActionMessageResp, CheckResp, ContactVerificationConfirmQuery,
    PasswordResetConfirmReq, PasswordResetRequestReq, RegisterReq, ResendRegisterActivationReq,
    SetupReq, validate_request,
};
use crate::api::error_code::AsterErrorCode;
use crate::api::response::ApiResponse;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::{auth::captcha, auth::local, ops::audit, user};
use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse, web};
use aster_yggdrasil_model::types::auth::VerificationPurpose;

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
    let policy = captcha::policy(state.get_ref());
    Ok(
        HttpResponse::Ok().json(ApiResponse::ok(crate::api::dto::PublicCaptchaPolicyResp {
            enabled: policy.enabled,
            login_required: policy.login_required(),
            register_required: policy.register_required(),
            invitation_accept_required: policy.invitation_accept_required(),
            register_activation_resend_required: policy.register_activation_resend_required(),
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
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Creates the first admin account on an uninitialized instance and issues
/// session cookies; rejected once any user account already exists.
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
    let data = local::setup_first_admin(
        state.get_ref(),
        &body.username,
        &body.email,
        &body.password,
        body.public_site_url.as_deref(),
        &req,
    )
    .await?;
    tracing::debug!(user_id = data.user.id, "auth setup request completed");
    authenticated_response(state.get_ref(), data)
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
        (status = 403, description = "Registration is disabled"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Registers a new account, issuing session cookies immediately when activation
/// is not required and otherwise leaving the account pending email activation.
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
    captcha::verify_if_required(
        state.get_ref(),
        captcha::CaptchaRequirement::Register,
        body.captcha_challenge_id.as_deref(),
        body.captcha_answer.as_deref(),
    )
    .await?;
    let data = local::register(
        state.get_ref(),
        &body.username,
        &body.email,
        &body.password,
        &req,
    )
    .await?;
    match data {
        local::RegisterOutcome::Authenticated(session) => {
            tracing::debug!(user_id = session.user.id, "auth register request completed");
            let body = local::RegisterResponse {
                expires_in: session.expires_in,
                requires_activation: false,
            };
            authenticated_response_with_body(state.get_ref(), session, body)
        }
        local::RegisterOutcome::PendingActivation(user) => {
            tracing::debug!(
                user_id = user.id,
                "auth register request completed pending activation"
            );
            Ok(HttpResponse::Ok().json(ApiResponse::ok(
                local::RegisterOutcome::PendingActivation(user).response(),
            )))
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
    local::resend_register_activation(state.get_ref(), &body.identifier).await?;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ActionMessageResp {
        message: "If the account can be reactivated, an activation email will be sent".to_string(),
    })))
}

#[derive(Clone, Copy)]
enum ContactVerificationRedirectStatus {
    EmailChanged,
    EmailInUse,
    Expired,
    Invalid,
    Missing,
    RegisterActivated,
}

impl ContactVerificationRedirectStatus {
    fn as_query_value(self) -> &'static str {
        match self {
            Self::EmailChanged => "email-changed",
            Self::EmailInUse => "email-in-use",
            Self::Expired => "expired",
            Self::Invalid => "invalid",
            Self::Missing => "missing",
            Self::RegisterActivated => "register-activated",
        }
    }
}

async fn request_has_active_access_session(state: &AppState, req: &HttpRequest) -> bool {
    local::current_user(state, req).await.is_ok()
}

fn contact_verification_redirect_url(
    path: &str,
    status: ContactVerificationRedirectStatus,
    email: Option<&str>,
) -> String {
    // `path` is an app route; the browser lands in the app under `/app`.
    let path = crate::config::frontend::app_path(path);
    let mut location = format!("{path}?contact_verification={}", status.as_query_value());
    if let Some(email) = email {
        location.push_str("&email=");
        location.push_str(&urlencoding::encode(email));
    }
    location
}

fn contact_verification_redirect_response(
    path: &str,
    status: ContactVerificationRedirectStatus,
    email: Option<&str>,
) -> HttpResponse {
    HttpResponse::Found()
        .append_header((
            header::LOCATION,
            contact_verification_redirect_url(path, status, email),
        ))
        .finish()
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/contact-verification/confirm",
    tag = "auth",
    operation_id = "confirm_contact_verification",
    params(ContactVerificationConfirmQuery),
    responses(
        (status = 302, description = "Verification consumed and browser redirected"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Consumes a contact verification token (registration activation, email
/// change, or password reset) and redirects the browser to a frontend page that
/// reflects the verification outcome.
pub async fn confirm_contact_verification(
    state: web::Data<AppState>,
    req: HttpRequest,
    query: web::Query<ContactVerificationConfirmQuery>,
) -> Result<HttpResponse> {
    let has_active_session = request_has_active_access_session(state.get_ref(), &req).await;
    let fallback_path = if has_active_session {
        "/settings/security"
    } else {
        "/login"
    };
    let Some(token) = query
        .token
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty())
    else {
        return Ok(contact_verification_redirect_response(
            fallback_path,
            ContactVerificationRedirectStatus::Missing,
            None,
        ));
    };

    let result = match local::confirm_contact_verification(state.get_ref(), token).await {
        Ok(result) => result,
        Err(error) if error.api_error_code() == AsterErrorCode::ContactVerificationInvalid => {
            return Ok(contact_verification_redirect_response(
                fallback_path,
                ContactVerificationRedirectStatus::Invalid,
                None,
            ));
        }
        // Another account confirmed the address first: the change failed and
        // nothing changed; the owner chooses another address.
        Err(error) if error.api_error_code() == AsterErrorCode::AuthEmailExists => {
            return Ok(contact_verification_redirect_response(
                fallback_path,
                ContactVerificationRedirectStatus::EmailInUse,
                None,
            ));
        }
        Err(error) if error.api_error_code() == AsterErrorCode::ContactVerificationExpired => {
            return Ok(contact_verification_redirect_response(
                fallback_path,
                ContactVerificationRedirectStatus::Expired,
                None,
            ));
        }
        Err(error) => return Err(error),
    };

    let audit_ctx = audit::AuditContext::from_request(&req, result.user_id);
    let action = match result.purpose {
        VerificationPurpose::RegisterActivation => audit::AuditAction::UserConfirmRegistration,
        VerificationPurpose::ContactChange => audit::AuditAction::UserConfirmEmailChange,
        VerificationPurpose::PasswordReset => audit::AuditAction::UserConfirmPasswordReset,
    };
    audit::log(
        state.get_ref(),
        &audit_ctx,
        action,
        audit::AuditEntityType::User,
        Some(result.user_id),
        None,
        None,
    )
    .await;

    let (path, status, email) = match result.purpose {
        VerificationPurpose::RegisterActivation if has_active_session => (
            "/settings/security",
            ContactVerificationRedirectStatus::RegisterActivated,
            None,
        ),
        VerificationPurpose::RegisterActivation => (
            "/login",
            ContactVerificationRedirectStatus::RegisterActivated,
            None,
        ),
        VerificationPurpose::ContactChange if has_active_session => (
            "/settings/security",
            ContactVerificationRedirectStatus::EmailChanged,
            Some(result.target.as_str()),
        ),
        VerificationPurpose::ContactChange => (
            "/login",
            ContactVerificationRedirectStatus::EmailChanged,
            Some(result.target.as_str()),
        ),
        VerificationPurpose::PasswordReset => (
            fallback_path,
            ContactVerificationRedirectStatus::Invalid,
            None,
        ),
    };

    Ok(contact_verification_redirect_response(path, status, email))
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
/// Accepts a password reset request and emails a reset link when the address
/// belongs to an eligible account; the response does not reveal whether it does.
pub async fn request_password_reset(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<PasswordResetRequestReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let result = local::request_password_reset(state.get_ref(), &body.email).await?;
    if let Some(user) = result.user {
        let audit_ctx = audit::AuditContext::from_request(&req, user.id);
        audit::log(
            state.get_ref(),
            &audit_ctx,
            audit::AuditAction::UserRequestPasswordReset,
            audit::AuditEntityType::User,
            Some(user.id),
            Some(&user.username),
            None,
        )
        .await;
    }
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ActionMessageResp {
        message: "If the account is eligible, a password reset email will be sent".to_string(),
    })))
}

#[aster_forge_api_docs_macros::path(
    post,
    path = "/api/v1/auth/password/reset/confirm",
    tag = "auth",
    operation_id = "confirm_password_reset",
    request_body = PasswordResetConfirmReq,
    responses(
        (status = 200, description = "Password reset successful", body = inline(ApiResponse<ActionMessageResp>)),
        (status = 400, description = "Invalid token or password"),
        (status = 410, description = "Reset token expired"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Completes a password reset with the emailed token, setting the new password
/// and writing a password-reset audit record.
pub async fn confirm_password_reset(
    state: web::Data<AppState>,
    req: HttpRequest,
    body: web::Json<PasswordResetConfirmReq>,
) -> Result<HttpResponse> {
    validate_request(&*body)?;
    let user =
        local::confirm_password_reset(state.get_ref(), &body.token, &body.new_password).await?;
    let audit_ctx = audit::AuditContext::from_request(&req, user.id);
    audit::log(
        state.get_ref(),
        &audit_ctx,
        audit::AuditAction::UserConfirmPasswordReset,
        audit::AuditEntityType::User,
        Some(user.id),
        Some(&user.username),
        None,
    )
    .await;
    Ok(HttpResponse::Ok().json(ApiResponse::ok(ActionMessageResp {
        message: "Password reset successful".to_string(),
    })))
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/auth/invitations/{token}",
    tag = "auth",
    operation_id = "verify_user_invitation",
    params(("token" = String, Path, description = "Invitation token")),
    responses(
        (status = 200, description = "Invitation is valid", body = inline(ApiResponse<crate::services::user::invitation::PublicUserInvitationInfo>)),
        (status = 400, description = "Invalid invitation"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Validates an invitation token and returns its public info for the
/// invitation acceptance page.
pub async fn verify_user_invitation(
    state: web::Data<AppState>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let info = user::invitation::verify_public_invitation(state.get_ref(), &path).await?;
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
        (status = 201, description = "Invitation accepted", body = inline(ApiResponse<local::AuthUserInfo>)),
        (status = 400, description = "Invalid invitation or validation error"),
        (status = 429, description = "Per-IP auth rate limit"),
    ),
)]
/// Consumes an invitation token to create the invited account with the
/// supplied username and password, returning the new user's info.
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
    let user =
        user::invitation::accept_invitation(state.get_ref(), &path, &body.username, &body.password)
            .await?;
    let audit_ctx = audit::AuditContext::from_request(&req, user.id);
    audit::log(
        state.get_ref(),
        &audit_ctx,
        audit::AuditAction::UserRegister,
        audit::AuditEntityType::User,
        Some(user.id),
        Some(&user.username),
        None,
    )
    .await;
    let user_info = local::auth_user_info(state.get_ref(), state.reader_db(), user).await?;
    Ok(HttpResponse::Created().json(ApiResponse::ok(user_info)))
}
