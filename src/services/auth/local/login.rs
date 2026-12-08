//! Local authentication and session service.

use super::session::{AuthTokenBundle, issue_tokens, rotate_tokens};
use super::shared::is_email_verified;
use super::tokens::{decode_claims, ensure_token_type};
use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{auth_session_repo, user_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::ops::audit;
use actix_web::HttpRequest;
use aster_yggdrasil_model::types::auth::TokenType;

/// Password login with a username or email identifier. Unknown identifiers
/// burn a dummy Argon2 verification so timing does not reveal account
/// existence; on success issues a fresh session and writes a login audit.
///
/// Unknown identifiers and wrong passwords are recorded in the per-identifier
/// failure backoff ([`login_backoff`](crate::services::auth::login_backoff));
/// a successful password check clears it. The route checks the backoff
/// before calling this.
pub async fn login<S>(
    state: &S,
    identifier: &str,
    password: &str,
    req: &HttpRequest,
) -> Result<AuthTokenBundle>
where
    S: SharedRuntimeState,
{
    tracing::debug!(
        identifier_len = identifier.len(),
        identifier_has_at = identifier.contains('@'),
        "starting local login"
    );
    // Login target resolution feeds the credential check and session
    // issuance; per the writer-for-security-decisions rule it reads the
    // writer so a just-committed disable/ban applies immediately.
    let Some(user) = user_repo::find_by_identifier(state.writer_db(), identifier).await? else {
        tracing::debug!(
            identifier_len = identifier.len(),
            identifier_has_at = identifier.contains('@'),
            "local login rejected because identifier was not found"
        );
        super::tokens::burn_dummy_password(state).await;
        // Unknown identifiers count like wrong passwords: the backoff must
        // not reveal which identifiers exist.
        crate::services::auth::login_backoff::record_failure(state, identifier).await;
        return Err(AsterError::auth_invalid_credentials("invalid credentials"));
    };
    let runtimes = state.runtime_config().auth_runtimes()?;
    let password_matches = runtimes
        .password_hash_runtime()
        .verify_password(password, &user.password_hash)
        .await
        .map(|verification| verification.is_valid)
        .unwrap_or(false);
    if !password_matches {
        tracing::debug!(
            user_id = user.id,
            "local login rejected because password did not match"
        );
        crate::services::auth::login_backoff::record_failure(state, identifier).await;
        return Err(AsterError::auth_invalid_credentials("invalid credentials"));
    }
    crate::services::auth::login_backoff::clear(state, identifier).await;
    // Account state is revealed only to callers holding the password, so a
    // disabled or unactivated account is indistinguishable from a wrong
    // password (and from an unknown identifier) to everyone else.
    if !user.status.is_active() {
        tracing::debug!(
            user_id = user.id,
            status = ?user.status,
            "local login rejected because user is not active"
        );
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::AuthUserDisabled,
            "user is disabled",
        ));
    }
    if !is_email_verified(&user) {
        tracing::debug!(
            user_id = user.id,
            "local login rejected because email activation is pending"
        );
        return Err(AsterError::auth_pending_activation(
            "account email activation is pending",
        ));
    }
    let response = issue_tokens(state, state.writer_db(), user.clone(), req).await?;
    let audit_ctx = audit::AuditContext::from_request(req, user.id);
    audit::log(
        state,
        &audit_ctx,
        audit::AuditAction::UserLogin,
        audit::AuditEntityType::AuthSession,
        None,
        Some(&user.username),
        audit::details(audit::LoginAuditDetails { identifier }),
    )
    .await;
    tracing::debug!(user_id = user.id, "local login completed");
    Ok(response)
}

/// Rotates a refresh token into a new token pair. Detects reuse of an
/// already-rotated token, enforces session liveness, expiry, user status,
/// session version, and the password-change restriction, then rotates the
/// session's refresh jti and writes a refresh audit entry.
pub async fn refresh<S>(
    state: &S,
    refresh_token: &str,
    req: &HttpRequest,
) -> Result<AuthTokenBundle>
where
    S: SharedRuntimeState,
{
    tracing::debug!("starting local refresh token rotation");
    let claims = decode_claims(
        state,
        refresh_token,
        aster_forge_auth::AuthTokenType::Refresh,
    )?;
    ensure_token_type(&claims, TokenType::Refresh)?;
    let refresh_jti = claims
        .jti
        .as_deref()
        .ok_or_else(|| AsterError::auth_token_invalid("refresh token missing jti"))?;
    let Some(session) = auth_session_repo::find_by_refresh_jti(state.writer_db(), refresh_jti)
        .await?
        .filter(|session| session.revoked_at.is_none())
    else {
        let reused =
            auth_session_repo::find_by_previous_refresh_jti(state.writer_db(), refresh_jti).await?;
        if reused.is_some() {
            tracing::debug!(
                subject = %claims.subject,
                "local refresh rejected because refresh token was already rotated"
            );
            return Err(AsterError::auth_token_invalid("refresh token is stale"));
        }
        tracing::debug!(
            subject = %claims.subject,
            "local refresh rejected because refresh session was not found"
        );
        return Err(AsterError::auth_token_invalid("invalid refresh token"));
    };
    // The rotation below is a compare-and-swap on the old refresh id.
    let now = crate::runtime::clock::consumption_time(
        state.clock(),
        "a concurrent refresh rotation of this session",
    )?;
    if session.refresh_expires_at <= now {
        tracing::debug!(
            subject = %claims.subject,
            session_id = %session.id,
            "local refresh rejected because refresh session expired"
        );
        return Err(AsterError::auth_token_expired("refresh token expired"));
    }
    // Authorization decision (status + session_version): read the writer so
    // a just-committed disable or version bump takes effect immediately.
    let user = user_repo::find_by_public_uuid(state.writer_db(), &claims.public_uuid())
        .await?
        .ok_or_else(|| AsterError::auth_token_invalid("invalid refresh token"))?;
    if session.user_id != user.id {
        tracing::debug!(
            subject = %claims.subject,
            session_user_id = session.user_id,
            session_id = %session.id,
            "local refresh rejected because token user did not match session user"
        );
        return Err(AsterError::auth_token_invalid("invalid refresh token"));
    }
    if !user.status.is_active() {
        tracing::debug!(
            user_id = user.id,
            status = ?user.status,
            "local refresh rejected because user is not active"
        );
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::AuthUserDisabled,
            "user is disabled",
        ));
    }
    if claims.session_version != user.session_version {
        tracing::debug!(
            user_id = user.id,
            token_session_version = claims.session_version,
            current_session_version = user.session_version,
            "local refresh rejected because session version is stale"
        );
        return Err(AsterError::auth_token_invalid("session is stale"));
    }

    if user.must_change_password || claims.password_change {
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::AuthPasswordChangeRequired,
            "password change required",
        ));
    }

    let response = rotate_tokens(state, user.clone(), &session, req).await?;
    let audit_ctx = audit::AuditContext::from_request(req, user.id);
    audit::log(
        state,
        &audit_ctx,
        audit::AuditAction::UserRefreshToken,
        audit::AuditEntityType::AuthSession,
        None,
        Some(&user.username),
        None,
    )
    .await;
    tracing::debug!(user_id = user.id, session_id = %session.id, "local refresh token rotation completed");
    Ok(response)
}

/// Revokes the session identified by the presented refresh token and writes
/// a logout audit entry. Invalid or expired tokens are tolerated and simply
/// report `false` instead of failing the request.
pub async fn logout<S>(state: &S, refresh_token: &str, req: &HttpRequest) -> Result<bool>
where
    S: SharedRuntimeState,
{
    tracing::debug!("starting local logout");
    let claims = match decode_claims(
        state,
        refresh_token,
        aster_forge_auth::AuthTokenType::Refresh,
    ) {
        Ok(claims) => claims,
        Err(AsterError::AuthTokenExpired(_) | AsterError::AuthTokenInvalid(_)) => {
            tracing::debug!("local logout ignored because refresh token is invalid or expired");
            return Ok(false);
        }
        Err(error) => return Err(error),
    };
    if ensure_token_type(&claims, TokenType::Refresh).is_err() {
        tracing::debug!(
            subject = %claims.subject,
            "local logout ignored because token type is not refresh"
        );
        return Ok(false);
    }
    let Some(refresh_jti) = claims.jti.as_deref() else {
        tracing::debug!(
            subject = %claims.subject,
            "local logout ignored because refresh token has no jti"
        );
        return Ok(false);
    };

    let session = auth_session_repo::find_by_refresh_jti(state.writer_db(), refresh_jti).await?;
    let revoked = auth_session_repo::revoke_by_refresh_jti(
        state.writer_db(),
        crate::runtime::clock::unlocked_write_time(state.clock())?,
        refresh_jti,
    )
    .await?;
    tracing::debug!(
        subject = %claims.subject,
        revoked,
        "local logout refresh session revocation finished"
    );
    if revoked {
        // The revoked row exists, so it names the session's user.
        let audit_user_id = session.map_or(0, |session| session.user_id);
        let audit_ctx = audit::AuditContext::from_request(req, audit_user_id);
        audit::log(
            state,
            &audit_ctx,
            audit::AuditAction::UserLogout,
            audit::AuditEntityType::AuthSession,
            None,
            None,
            None,
        )
        .await;
    }
    Ok(revoked)
}

pub(super) fn refresh_jti_from_token<S>(state: &S, refresh_token: &str) -> Result<String>
where
    S: SharedRuntimeState,
{
    let claims = decode_claims(
        state,
        refresh_token,
        aster_forge_auth::AuthTokenType::Refresh,
    )?;
    ensure_token_type(&claims, TokenType::Refresh)?;
    claims
        .jti
        .ok_or_else(|| AsterError::auth_token_invalid("refresh token missing jti"))
}

pub(super) fn optional_refresh_jti_from_token<S>(
    state: &S,
    refresh_token: Option<&str>,
) -> Option<String>
where
    S: SharedRuntimeState,
{
    refresh_token.and_then(|token| refresh_jti_from_token(state, token).ok())
}
