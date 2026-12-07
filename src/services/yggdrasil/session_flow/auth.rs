use actix_web::HttpRequest;

use crate::config::yggdrasil::RuntimeYggdrasilPolicy;
use crate::db::repository::{minecraft_profile_repo, user_repo};
use crate::runtime::{CacheRuntimeState, DatabaseRuntimeState, SharedRuntimeState};
use crate::services::auth::credentials::{self, CredentialCheck};
use crate::services::{ops::audit, user};
use aster_forge_auth::CredentialOutcome;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_protocol::{
    YggdrasilAuthenticateReq, YggdrasilAuthenticateResp, YggdrasilRefreshReq, YggdrasilRefreshResp,
    YggdrasilTokenReq,
};

use super::error::{YggdrasilError, YggdrasilErrorKind};
use super::login::{LoginTarget, find_login_target, user_info};
use super::profile_summary;
use super::token::{
    active_token, issue_token, refresh_token, refreshable_token, revoke_all_for_user,
    revoke_by_access_token, selected_profile_for_token,
};

/// Yggdrasil `POST /authserver/authenticate`: verifies credentials and issues
/// a fresh access token paired with the client token (generated server-side
/// when the request omits one). Returns the token pair, the user's available
/// profiles, and the selected profile when a single profile is bound.
pub async fn authenticate<S>(
    state: &S,
    body: YggdrasilAuthenticateReq,
    req: &HttpRequest,
) -> std::result::Result<CredentialCheck<YggdrasilAuthenticateResp>, YggdrasilError>
where
    S: SharedRuntimeState,
{
    tracing::debug!(
        identifier_len = body.username.len(),
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        request_user = body.request_user,
        has_agent = body.agent.is_some(),
        "starting yggdrasil authenticate"
    );
    if body.username.trim().is_empty() || body.password.is_empty() {
        tracing::debug!("yggdrasil authenticate rejected because credentials were empty");
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
    }
    if let Some(agent) = body.agent.as_ref()
        && (agent.name != "Minecraft" || agent.version != 1)
    {
        tracing::debug!(
            agent_name = %agent.name,
            agent_version = agent.version,
            "yggdrasil authenticate rejected unsupported agent"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::UnsupportedAgent));
    }

    let policy = RuntimeYggdrasilPolicy::from_runtime_config(state.runtime_config());
    let login_target =
        match verify_login(state, &body.username, &body.password, &policy, req).await? {
            CredentialCheck::Completed(login_target) => login_target,
            CredentialCheck::BackingOff {
                retry_after_seconds,
            } => {
                return Ok(CredentialCheck::BackingOff {
                    retry_after_seconds,
                });
            }
        };

    let profiles = minecraft_profile_repo::list_by_user(state.writer_db(), login_target.user.id)
        .await
        .map_err(YggdrasilError::from)?;
    let selected_profile_id = login_target
        .forced_profile
        .as_ref()
        .map(|profile| profile.id)
        .or_else(|| {
            if profiles.len() == 1 {
                profiles.first().map(|profile| profile.id)
            } else {
                None
            }
        });
    tracing::debug!(
        user_id = login_target.user.id,
        available_profile_count = profiles.len(),
        selected_profile_id,
        forced_profile = login_target.forced_profile.is_some(),
        "yggdrasil authenticate profile selection resolved"
    );

    let client_token = body
        .client_token
        .filter(|token| !token.trim().is_empty())
        .unwrap_or_else(aster_forge_utils::id::new_short_token);
    let issued = issue_token(
        state,
        login_target.user.id,
        &client_token,
        selected_profile_id,
        &policy,
        req,
    )
    .await?;
    tracing::debug!(
        user_id = login_target.user.id,
        token_id = issued.token_id,
        selected_profile_id,
        "yggdrasil authenticate issued token"
    );

    let selected_profile = selected_profile_id
        .and_then(|id| profiles.iter().find(|profile| profile.id == id))
        .cloned();
    let ctx = audit::AuditContext::from_request(req, login_target.user.id);
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::YggdrasilAuthenticate,
        audit::AuditEntityType::YggdrasilToken,
        Some(issued.token_id),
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

    Ok(CredentialCheck::Completed(YggdrasilAuthenticateResp {
        access_token: issued.access_token,
        client_token,
        available_profiles: profiles.iter().map(profile_summary).collect(),
        selected_profile: selected_profile.as_ref().map(profile_summary),
        user: body.request_user.then(|| user_info(&login_target.user)),
    }))
}

/// Yggdrasil `POST /authserver/refresh`: exchanges a still-valid access
/// token for a new one under the same client token. A profile may be bound
/// via `selectedProfile` only while the token has none yet; launchers use
/// this to pick up a renamed profile.
pub async fn refresh<S>(
    state: &S,
    body: YggdrasilRefreshReq,
    req: &HttpRequest,
) -> std::result::Result<YggdrasilRefreshResp, YggdrasilError>
where
    S: SharedRuntimeState,
{
    tracing::debug!(
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        has_selected_profile = body.selected_profile.is_some(),
        request_user = body.request_user,
        "starting yggdrasil token refresh"
    );
    let existing =
        refreshable_token(state, &body.access_token, body.client_token.as_deref()).await?;
    let user = user_repo::find_by_id(state.writer_db(), existing.user_id)
        .await
        .map_err(YggdrasilError::from)?;
    if !user.status.is_active() {
        tracing::debug!(
            user_id = user.id,
            token_id = existing.id,
            status = ?user.status,
            "yggdrasil refresh rejected inactive user"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    }

    let selected_profile_id = if let Some(selected) = body.selected_profile.as_ref() {
        if existing.selected_profile_id.is_some() {
            tracing::debug!(
                user_id = user.id,
                token_id = existing.id,
                existing_selected_profile_id = existing.selected_profile_id,
                "yggdrasil refresh rejected profile reselection"
            );
            return Err(YggdrasilError::new(
                YggdrasilErrorKind::AccessTokenAlreadyHasProfile,
            ));
        }
        let Some(profile) = minecraft_profile_repo::find_by_uuid(state.writer_db(), &selected.id)
            .await
            .map_err(YggdrasilError::from)?
        else {
            tracing::debug!(
                user_id = user.id,
                token_id = existing.id,
                requested_profile_uuid = %selected.id,
                "yggdrasil refresh rejected missing selected profile"
            );
            return Err(YggdrasilError::new(YggdrasilErrorKind::ForbiddenProfile));
        };
        if profile.user_id != user.id {
            tracing::debug!(
                user_id = user.id,
                token_id = existing.id,
                requested_profile_id = profile.id,
                requested_profile_owner_id = profile.user_id,
                "yggdrasil refresh rejected profile owned by another user"
            );
            return Err(YggdrasilError::new(YggdrasilErrorKind::ForbiddenProfile));
        }
        Some(profile.id)
    } else {
        existing.selected_profile_id
    };

    let policy = RuntimeYggdrasilPolicy::from_runtime_config(state.runtime_config());
    let issued = refresh_token(
        state,
        &body.access_token,
        user.id,
        &existing.client_token,
        selected_profile_id,
        &policy,
        req,
    )
    .await?;
    tracing::debug!(
        user_id = user.id,
        old_token_id = existing.id,
        new_token_id = issued.token_id,
        selected_profile_id,
        "yggdrasil token refresh issued replacement"
    );

    let selected_profile = match selected_profile_id {
        Some(id) => Some(
            minecraft_profile_repo::find_by_id(state.writer_db(), id)
                .await
                .map_err(YggdrasilError::from)?,
        ),
        None => None,
    };
    let ctx = audit::AuditContext::from_request(req, user.id);
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::YggdrasilRefreshToken,
        audit::AuditEntityType::YggdrasilToken,
        Some(issued.token_id),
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

    Ok(YggdrasilRefreshResp {
        access_token: issued.access_token,
        client_token: existing.client_token,
        selected_profile: selected_profile.as_ref().map(profile_summary),
        user: body.request_user.then(|| user_info(&user)),
    })
}

/// Yggdrasil `POST /authserver/validate`: checks that the access token (and,
/// when provided, the matching client token) is still active. Produces no
/// body on success.
pub async fn validate<S>(
    state: &S,
    body: YggdrasilTokenReq,
) -> std::result::Result<(), YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    tracing::debug!(
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        "validating yggdrasil token"
    );
    let token = active_token(state, &body.access_token, body.client_token.as_deref()).await?;
    tracing::debug!(
        token_id = token.id,
        user_id = token.user_id,
        "yggdrasil token validated"
    );
    Ok(())
}

/// Yggdrasil `POST /authserver/invalidate`: revokes the access token without
/// requiring it to be valid; when a client token is supplied it must match.
pub async fn invalidate<S>(
    state: &S,
    body: YggdrasilTokenReq,
) -> std::result::Result<(), YggdrasilError>
where
    S: SharedRuntimeState,
{
    tracing::debug!(
        has_client_token = body
            .client_token
            .as_ref()
            .is_some_and(|token| !token.trim().is_empty()),
        "invalidating yggdrasil token"
    );
    let token = active_token(state, &body.access_token, None).await.ok();
    let profile = selected_profile_for_token(state, token.as_ref()).await?;
    revoke_by_access_token(state, &body.access_token).await?;
    tracing::debug!(
        token_id = token.as_ref().map(|token| token.id),
        user_id = token.as_ref().map(|token| token.user_id),
        selected_profile_id = token.as_ref().and_then(|token| token.selected_profile_id),
        "yggdrasil token invalidation completed"
    );
    if let Some(token) = token {
        let ctx = audit::AuditContext {
            user_id: token.user_id,
            ip_address: None,
            user_agent: None,
        };
        audit::log_with_details(
            state,
            &ctx,
            audit::AuditAction::YggdrasilInvalidateToken,
            audit::AuditEntityType::YggdrasilToken,
            Some(token.id),
            profile.as_ref().map(|profile| profile.name.as_str()),
            || {
                audit::details(audit::YggdrasilTokenAuditDetails {
                    profile_uuid: profile.as_ref().map(|profile| profile.uuid.as_str()),
                    profile_name: profile.as_ref().map(|profile| profile.name.as_str()),
                })
            },
        )
        .await;
    }
    Ok(())
}

/// Yggdrasil `POST /authserver/signout`: verifies username and password
/// directly (no access token) through the credential verifier and revokes
/// all tokens issued to the user. Only an active account signs out; every
/// other rejection is the same `InvalidCredentials`.
pub async fn signout<S>(
    state: &S,
    username: &str,
    password: &str,
    req: &HttpRequest,
) -> std::result::Result<CredentialCheck<()>, YggdrasilError>
where
    S: SharedRuntimeState,
{
    tracing::debug!(
        identifier_len = username.len(),
        "starting yggdrasil signout"
    );
    let policy = RuntimeYggdrasilPolicy::from_runtime_config(state.runtime_config());
    let login_target = match check_password(state, username, password, &policy, req).await? {
        CredentialCheck::Completed(login_target) => login_target,
        CredentialCheck::BackingOff {
            retry_after_seconds,
        } => {
            return Ok(CredentialCheck::BackingOff {
                retry_after_seconds,
            });
        }
    };
    if !login_target.user.status.is_active() {
        tracing::debug!(
            user_id = login_target.user.id,
            status = ?login_target.user.status,
            "yggdrasil signout rejected inactive user"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
    }

    revoke_all_for_user(state, login_target.user.id).await?;
    tracing::debug!(
        user_id = login_target.user.id,
        "yggdrasil signout revoked user tokens"
    );
    let ctx = audit::AuditContext {
        user_id: login_target.user.id,
        ip_address: None,
        user_agent: None,
    };
    audit::log_with_details(
        state,
        &ctx,
        audit::AuditAction::YggdrasilSignout,
        audit::AuditEntityType::User,
        Some(login_target.user.id),
        Some(&login_target.user.username),
        || {
            audit::details(audit::LoginAuditDetails {
                identifier: username,
            })
        },
    )
    .await;
    Ok(CredentialCheck::Completed(()))
}

/// Checks the password of the account `identifier` names through the
/// credential verifier: the login failure backoff of the identifier and the
/// client source first, then one hash whether or not the account exists.
/// Every rejection is the same `InvalidCredentials`. Account state is left to
/// the caller, so it is never observable without the password.
async fn check_password<S>(
    state: &S,
    identifier: &str,
    password: &str,
    policy: &RuntimeYggdrasilPolicy,
    req: &HttpRequest,
) -> std::result::Result<CredentialCheck<LoginTarget>, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let allow_profile_name_login = policy.allow_profile_name_login;
    let outcome =
        credentials::verify(
            state,
            identifier,
            password,
            credentials::client_source(state, req),
            |parsed| {
                let parsed = parsed.clone();
                async move {
                    find_login_target(state, &parsed, identifier, allow_profile_name_login).await
                }
            },
        )
        .await
        .map_err(YggdrasilError::from)?;
    match outcome {
        CredentialOutcome::Accepted(verified) => {
            Ok(CredentialCheck::Completed(verified.into_account()))
        }
        CredentialOutcome::Rejected(rejection) => {
            tracing::debug!(
                reason = rejection.reason().as_str(),
                "yggdrasil credentials rejected"
            );
            Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials))
        }
        CredentialOutcome::Backoff {
            retry_after_seconds,
        } => {
            tracing::warn!(
                retry_after_seconds,
                "yggdrasil credentials refused by login failure backoff"
            );
            Ok(CredentialCheck::BackingOff {
                retry_after_seconds,
            })
        }
    }
}

/// [`check_password`], then the account policy of `authenticate`: active,
/// activated, and not banned from Yggdrasil access, each answered as
/// `InvalidCredentials`. A correct password has already cleared the
/// backoff, so an owner the policy rejects is never pushed into backoff.
async fn verify_login<S>(
    state: &S,
    identifier: &str,
    password: &str,
    policy: &RuntimeYggdrasilPolicy,
    req: &HttpRequest,
) -> std::result::Result<CredentialCheck<LoginTarget>, YggdrasilError>
where
    S: SharedRuntimeState,
{
    let login_target = match check_password(state, identifier, password, policy, req).await? {
        CredentialCheck::Completed(login_target) => login_target,
        backing_off @ CredentialCheck::BackingOff { .. } => return Ok(backing_off),
    };
    if !login_target.user.status.is_active() {
        tracing::debug!(
            user_id = login_target.user.id,
            status = ?login_target.user.status,
            "yggdrasil authenticate rejected inactive user"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
    }
    if login_target.user.email_verified_at.is_none() {
        tracing::debug!(
            user_id = login_target.user.id,
            "yggdrasil authenticate rejected pending email activation"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
    }
    if user::ban::is_user_banned(state, login_target.user.id, capability::yggdrasil::ACCESS)
        .await
        .map_err(YggdrasilError::from)?
    {
        tracing::debug!(
            user_id = login_target.user.id,
            "yggdrasil authenticate rejected because user is banned from yggdrasil access"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidCredentials));
    }
    Ok(CredentialCheck::Completed(login_target))
}
