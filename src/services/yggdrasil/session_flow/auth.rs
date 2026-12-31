use actix_web::HttpRequest;
use aster_forge_auth::accounts::LoginAccount;
use aster_forge_auth::credentials::{Admitted, CredentialAttempt, CredentialOutcome};
use aster_forge_auth::sign_in::FirstFactor;
use aster_forge_validation::identity::login::LoginIdentifier;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_protocol::{
    YggdrasilAuthenticateReq, YggdrasilAuthenticateResp, YggdrasilRefreshReq, YggdrasilRefreshResp,
    YggdrasilTokenReq,
};

use super::error::{YggdrasilError, YggdrasilErrorKind, protocol_error_outcome};
use super::login::{LoginTarget, resolve_login_target, user_info};
use super::profile_summary;
use super::token::{self, TokenUse};
use crate::config::yggdrasil::RuntimeYggdrasilPolicy;
use crate::db::repository::minecraft_profile_repo;
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local::{
    PasswordAdmission, RequestClient, admit_password, credential_error,
};
use crate::services::{ops::audit, user};
use aster_yggdrasil_model::entities::minecraft_profile;

/// The answer to a launcher's credentials (`authenticate`, `signout`).
#[derive(Debug)]
pub enum LauncherSignIn<T> {
    /// The credentials were accepted.
    Done(T),
    /// The identifier and client address are backing off (429): nothing was looked up or
    /// hashed. Unknown identifiers back off the same way.
    Backoff {
        /// Whole seconds until the next attempt is admitted.
        retry_after_seconds: u64,
    },
}

/// An admitted launcher login: the account and the profile a profile-name sign-in selected.
struct AdmittedLogin {
    admitted: Admitted<LoginAccount, LoginIdentifier>,
    forced_profile: Option<minecraft_profile::Model>,
}

/// The launcher's answer to a first factor refused while the account's access review is due:
/// the protocol's `ForbiddenOperationException` with the panel's text, since a launcher cannot
/// finish the review.
fn access_review_pending() -> YggdrasilError {
    YggdrasilError::with_detail(
        YggdrasilErrorKind::AccessReviewPending,
        "Finish the account review from the session you reset your password in, or reset it again.",
    )
}

/// Yggdrasil `POST /authserver/authenticate`: verifies the credentials through Forge's verifier
/// and issues a launcher session paired with the client token (generated when the request has
/// none). Returns the token pair, the account's profiles, and the selected profile when one is
/// bound.
///
/// # Errors
///
/// Every refusal is the one invalid-credentials answer: an unknown name, a wrong password, an
/// account that may not sign in, or one banned from Yggdrasil access. A sign-in while the
/// account's access review is due, or with a password the account must change first, says so
/// instead.
async fn authenticate_inner<S>(
    state: &S,
    body: YggdrasilAuthenticateReq,
    req: &HttpRequest,
) -> std::result::Result<LauncherSignIn<YggdrasilAuthenticateResp>, YggdrasilError>
where
    S: SharedRuntimeState,
{
    if body.username.trim().is_empty() || body.password.is_empty() {
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
    }
    if let Some(agent) = body.agent.as_ref()
        && (agent.name != "Minecraft" || agent.version != 1)
    {
        tracing::debug!(
            agent_name_len = agent.name.len(),
            agent_version = agent.version,
            reason = "unsupported_agent",
            "yggdrasil authenticate rejected"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::UnsupportedAgent));
    }

    let policy = state.runtime_config().yggdrasil();
    let client = RequestClient::of(req).map_err(YggdrasilError::from)?;
    let login = match verify_login(state, &body.username, &body.password, &policy, &client).await? {
        LauncherSignIn::Done(login) => login,
        LauncherSignIn::Backoff {
            retry_after_seconds,
        } => {
            tracing::debug!(
                retry_after_seconds,
                reason = "backoff",
                "yggdrasil authenticate rejected"
            );
            return Ok(LauncherSignIn::Backoff {
                retry_after_seconds,
            });
        }
    };
    let account = login.admitted.account().account().clone();
    let user_id = account.id().get();
    let profiles = minecraft_profile_repo::list_by_user(state.writer_db(), user_id)
        .await
        .map_err(YggdrasilError::from)?;
    let selected_profile = login
        .forced_profile
        .clone()
        .or_else(|| match profiles.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        });
    let client_token = body
        .client_token
        .filter(|token| !token.trim().is_empty())
        .unwrap_or_else(aster_forge_utils::id::new_short_token);
    let access_token = match token::issue(
        state,
        &FirstFactor::password(&login.admitted),
        &client_token,
        selected_profile.as_ref().map(|profile| profile.id),
        &policy,
        &client,
    )
    .await
    .map_err(YggdrasilError::from)?
    {
        token::LauncherIssue::Issued(access_token) => access_token,
        token::LauncherIssue::AccessReviewInProgress => return Err(access_review_pending()),
        token::LauncherIssue::PasswordChangeRequired => {
            return Err(YggdrasilError::with_detail(
                YggdrasilErrorKind::PasswordChangeRequired,
                "Change your password on the website before signing in to the launcher.",
            ));
        }
        token::LauncherIssue::Refused => {
            tracing::debug!(
                user_id,
                "yggdrasil authenticate refused: the account may not sign in now"
            );
            return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
        }
    };

    let ctx = audit::AuditContext::from_request(req, user_id);
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::YggdrasilAuthenticate,
        audit::AuditEntityType::YggdrasilToken,
        None,
        selected_profile
            .as_ref()
            .map(|profile| profile.name.as_str()),
        || {
            audit::details(audit::YggdrasilAuthenticateAuditDetails {
                identifier: &body.username,
                selected_profile_uuid: selected_profile
                    .as_ref()
                    .map(|profile| profile.uuid.as_str()),
                selected_profile_name: selected_profile
                    .as_ref()
                    .map(|profile| profile.name.as_str()),
                available_profile_count: profiles.len(),
            })
        },
    )
    .await;

    tracing::debug!(
        user_id,
        selected_profile_id = selected_profile.as_ref().map(|profile| profile.id),
        available_profile_count = profiles.len(),
        "yggdrasil authenticate completed"
    );
    Ok(LauncherSignIn::Done(YggdrasilAuthenticateResp {
        access_token,
        client_token,
        available_profiles: profiles.iter().map(profile_summary).collect(),
        selected_profile: selected_profile.as_ref().map(profile_summary),
        user: body.request_user.then(|| user_info(&account)),
    }))
}

/// Yggdrasil `POST /authserver/refresh`: rotates a live (or temporarily invalid) session's token
/// under the same client token. A profile may be selected via `selectedProfile` only while the
/// session has none yet; launchers use this to pick up a renamed profile.
///
/// # Errors
///
/// [`YggdrasilErrorKind::InvalidToken`] for a session that is not live or was refreshed
/// concurrently; the profile errors for a refused selection.
async fn refresh_inner<S>(
    state: &S,
    body: YggdrasilRefreshReq,
    req: &HttpRequest,
) -> std::result::Result<YggdrasilRefreshResp, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let session = token::live(
        state,
        &body.access_token,
        body.client_token.as_deref(),
        TokenUse::Refresh,
    )
    .await?;
    // The echoed client token opens before the rotation: a stored envelope that does not
    // open refuses the refresh while the old access token is still live, instead of ending
    // it and answering nothing the launcher can use.
    let client_token = session.client_token(&state.config().secrets.keys())?;
    let user_id = session.user_id();
    let profile_name_policy = state.runtime_config().yggdrasil().profile_name_policy;
    let selected_profile_id = if let Some(selected) = body.selected_profile.as_ref() {
        if !profile_name_policy.is_valid(&selected.name) {
            return Err(YggdrasilError::with_detail(
                YggdrasilErrorKind::BadRequest,
                profile_name_policy.invalid_message(),
            ));
        }
        if session.selected_profile_id().is_some() {
            return Err(YggdrasilError::new(
                YggdrasilErrorKind::AccessTokenAlreadyHasProfile,
            ));
        }
        let Some(profile) = minecraft_profile_repo::find_by_uuid(state.writer_db(), &selected.id)
            .await
            .map_err(YggdrasilError::from)?
        else {
            return Err(YggdrasilError::new(YggdrasilErrorKind::ForbiddenProfile));
        };
        if profile.user_id != user_id {
            return Err(YggdrasilError::new(YggdrasilErrorKind::ForbiddenProfile));
        }
        Some(profile.id)
    } else {
        session.selected_profile_id()
    };

    let policy = state.runtime_config().yggdrasil();
    let Some(access_token) = token::rotate(
        state,
        &session,
        &body.access_token,
        selected_profile_id,
        &policy,
    )
    .await
    .map_err(YggdrasilError::from)?
    else {
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    };

    let selected_profile = match selected_profile_id {
        Some(id) => Some(
            minecraft_profile_repo::find_by_id(state.writer_db(), id)
                .await
                .map_err(YggdrasilError::from)?,
        ),
        None => None,
    };
    let ctx = audit::AuditContext::from_request(req, user_id);
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::YggdrasilRefreshToken,
        audit::AuditEntityType::YggdrasilToken,
        None,
        selected_profile
            .as_ref()
            .map(|profile| profile.name.as_str()),
        || {
            audit::details(audit::YggdrasilTokenAuditDetails {
                profile_uuid: selected_profile
                    .as_ref()
                    .map(|profile| profile.uuid.as_str()),
                profile_name: selected_profile
                    .as_ref()
                    .map(|profile| profile.name.as_str()),
            })
        },
    )
    .await;

    tracing::debug!(user_id, selected_profile_id, "yggdrasil refresh completed");
    Ok(YggdrasilRefreshResp {
        access_token,
        client_token,
        selected_profile: selected_profile.as_ref().map(profile_summary),
        user: body.request_user.then(|| user_info(session.account())),
    })
}

/// Yggdrasil `POST /authserver/validate`: checks that the access token (and, when provided, the
/// matching client token) names a live session. Produces no body on success.
///
/// # Errors
///
/// [`YggdrasilErrorKind::InvalidToken`] otherwise.
async fn validate_inner<S>(
    state: &S,
    body: YggdrasilTokenReq,
) -> std::result::Result<(), YggdrasilError>
where
    S: SharedRuntimeState,
{
    let session = token::live(
        state,
        &body.access_token,
        body.client_token.as_deref(),
        TokenUse::Act,
    )
    .await?;
    tracing::debug!(user_id = session.user_id(), "yggdrasil validate completed");
    Ok(())
}

/// Yggdrasil `POST /authserver/invalidate`: revokes the access token's session if it is live;
/// any other token is a no-op, as the protocol asks. The audit entry carries the caller's
/// address and user agent: a token revocation is a security event (review 2026-12-20 m6).
///
/// # Errors
///
/// The internal error of a failed write.
async fn invalidate_inner<S>(
    state: &S,
    body: YggdrasilTokenReq,
    req: &HttpRequest,
) -> std::result::Result<(), YggdrasilError>
where
    S: SharedRuntimeState,
{
    let Some(session) = token::revoke(state, &body.access_token)
        .await
        .map_err(YggdrasilError::from)?
    else {
        tracing::debug!(
            outcome = "already_invalid",
            "yggdrasil invalidate completed"
        );
        return Ok(());
    };
    tracing::debug!(
        user_id = session.user_id(),
        outcome = "revoked",
        "yggdrasil invalidate completed"
    );
    let profile = token::selected_profile(state, Some(&session))
        .await
        .map_err(YggdrasilError::from)?;
    let ctx = audit::AuditContext::from_request(req, session.user_id());
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::YggdrasilInvalidateToken,
        audit::AuditEntityType::YggdrasilToken,
        None,
        profile.as_ref().map(|profile| profile.name.as_str()),
        || {
            audit::details(audit::YggdrasilTokenAuditDetails {
                profile_uuid: profile.as_ref().map(|profile| profile.uuid.as_str()),
                profile_name: profile.as_ref().map(|profile| profile.name.as_str()),
            })
        },
    )
    .await;
    Ok(())
}

/// Yggdrasil `POST /authserver/signout`: verifies the credentials (no access token) and revokes
/// every launcher session of the account; panel sessions stay.
///
/// # Errors
///
/// The same invalid-credentials answer as [`authenticate`].
async fn signout_inner<S>(
    state: &S,
    username: &str,
    password: &str,
    req: &HttpRequest,
) -> std::result::Result<LauncherSignIn<()>, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let policy = state.runtime_config().yggdrasil();
    let client = RequestClient::of(req).map_err(YggdrasilError::from)?;
    let login = match verify_login(state, username, password, &policy, &client).await? {
        LauncherSignIn::Done(login) => login,
        LauncherSignIn::Backoff {
            retry_after_seconds,
        } => {
            tracing::debug!(
                retry_after_seconds,
                reason = "backoff",
                "yggdrasil signout rejected"
            );
            return Ok(LauncherSignIn::Backoff {
                retry_after_seconds,
            });
        }
    };
    let account = login.admitted.account().account();
    let revoked = token::revoke_all(state, account.id())
        .await
        .map_err(YggdrasilError::from)?;
    tracing::debug!(
        user_id = account.id().get(),
        revoked,
        "yggdrasil signout revoked launcher sessions"
    );
    let ctx = audit::AuditContext::from_request(req, account.id().get());
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::YggdrasilSignout,
        audit::AuditEntityType::User,
        Some(account.id().get()),
        Some(account.username()),
        || {
            audit::details(audit::LoginAuditDetails {
                identifier: username,
            })
        },
    )
    .await;
    Ok(LauncherSignIn::Done(()))
}

/// Verifies a launcher's credentials through Forge's verifier, with its backoff (keyed by the
/// identifier the password is verified for, and the client address) and its per-identifier
/// attempt bucket, admits the login through Forge's admission (which refuses before any hash and
/// replaces an outdated hash), then refuses an account banned from Yggdrasil access. Every
/// refusal is the one invalid-credentials answer, but a due access review's; the account's lock
/// decides again when its session is issued.
async fn verify_login<S>(
    state: &S,
    submitted: &str,
    password: &str,
    policy: &RuntimeYggdrasilPolicy,
    client: &RequestClient,
) -> std::result::Result<LauncherSignIn<AdmittedLogin>, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let LoginTarget {
        identifier,
        forced_profile,
    } = resolve_login_target(state, submitted, policy)
        .await
        .map_err(YggdrasilError::from)?;
    let kernel = state.accounts();
    let outcome = kernel
        .credentials()
        .verify(
            CredentialAttempt {
                identifier: &identifier,
                password,
                source: client.address(),
            },
            |identifier: &LoginIdentifier| {
                let identifier = identifier.clone();
                let (accounts, db) = (kernel.accounts().clone(), state.writer_db().clone());
                async move { accounts.find_login_in(&db, &identifier).await }
            },
        )
        .await
        .map_err(|error| YggdrasilError::from(credential_error(error)))?;
    let accepted = match outcome {
        CredentialOutcome::Accepted(accepted) => accepted,
        CredentialOutcome::Rejected(rejection) => {
            tracing::debug!(
                reason = rejection.reason().as_str(),
                "yggdrasil credentials refused"
            );
            return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
        }
        CredentialOutcome::Backoff {
            retry_after_seconds,
        } => {
            return Ok(LauncherSignIn::Backoff {
                retry_after_seconds,
            });
        }
    };
    let admitted = match admit_password(state, accepted)
        .await
        .map_err(YggdrasilError::from)?
    {
        PasswordAdmission::Admitted(admitted) => admitted,
        PasswordAdmission::AccessReviewInProgress => return Err(access_review_pending()),
        PasswordAdmission::Refused => {
            return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
        }
    };
    let user_id = admitted.account().account().id().get();
    if user::ban::is_user_banned(state, user_id, capability::yggdrasil::ACCESS)
        .await
        .map_err(YggdrasilError::from)?
    {
        tracing::debug!(
            user_id,
            "yggdrasil credentials refused: banned from Yggdrasil access"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
    }
    Ok(LauncherSignIn::Done(AdmittedLogin {
        admitted,
        forced_profile,
    }))
}

/// Records the `authenticate` protocol outcome and returns the service result.
pub async fn authenticate<S>(
    state: &S,
    body: YggdrasilAuthenticateReq,
    req: &HttpRequest,
) -> std::result::Result<LauncherSignIn<YggdrasilAuthenticateResp>, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let result = authenticate_inner(state, body, req).await;
    let outcome = match &result {
        Ok(LauncherSignIn::Done(_)) => "success",
        Ok(LauncherSignIn::Backoff { .. }) => "backoff",
        Err(error) => protocol_error_outcome(error.kind()),
    };
    state
        .metrics()
        .record_protocol_event("authenticate", outcome);
    result
}

/// Records the `refresh` protocol outcome and returns the service result.
pub async fn refresh<S>(
    state: &S,
    body: YggdrasilRefreshReq,
    req: &HttpRequest,
) -> std::result::Result<YggdrasilRefreshResp, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let result = refresh_inner(state, body, req).await;
    let outcome = match &result {
        Ok(_) => "success",
        Err(error) => protocol_error_outcome(error.kind()),
    };
    state.metrics().record_protocol_event("refresh", outcome);
    result
}

/// Records the `validate` protocol outcome and returns the service result.
pub async fn validate<S>(
    state: &S,
    body: YggdrasilTokenReq,
) -> std::result::Result<(), YggdrasilError>
where
    S: SharedRuntimeState,
{
    let result = validate_inner(state, body).await;
    let outcome = match &result {
        Ok(()) => "success",
        Err(error) => protocol_error_outcome(error.kind()),
    };
    state.metrics().record_protocol_event("validate", outcome);
    result
}

/// Records the `invalidate` protocol outcome and returns the service result.
pub async fn invalidate<S>(
    state: &S,
    body: YggdrasilTokenReq,
    req: &HttpRequest,
) -> std::result::Result<(), YggdrasilError>
where
    S: SharedRuntimeState,
{
    let result = invalidate_inner(state, body, req).await;
    let outcome = match &result {
        Ok(()) => "success",
        Err(error) => protocol_error_outcome(error.kind()),
    };
    state.metrics().record_protocol_event("invalidate", outcome);
    result
}

/// Records the `signout` protocol outcome and returns the service result.
pub async fn signout<S>(
    state: &S,
    username: &str,
    password: &str,
    req: &HttpRequest,
) -> std::result::Result<LauncherSignIn<()>, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let result = signout_inner(state, username, password, req).await;
    let outcome = match &result {
        Ok(LauncherSignIn::Done(())) => "success",
        Ok(LauncherSignIn::Backoff { .. }) => "backoff",
        Err(error) => protocol_error_outcome(error.kind()),
    };
    state.metrics().record_protocol_event("signout", outcome);
    result
}
