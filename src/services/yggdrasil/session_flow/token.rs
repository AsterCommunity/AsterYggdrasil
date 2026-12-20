//! Launcher sessions: Forge bearer sessions (`Sessions::issue_bearer_in`, `bearer`,
//! `rotate_bearer_in`, `revoke_bearer_in`, `revoke_bearers_in`) with Yggdrasil's protocol state
//! (`clientToken`, selected profile, temporary invalidation) in `yggdrasil_session_extras`.
//!
//! Whether a session is live is Forge's answer, read on every request: a revoked or expired
//! session, a moved session version (a password change, a reset, "sign out everywhere") or an
//! account that may no longer sign in ends it. A session without extras (its profile was deleted)
//! is refused too. Nothing is cached.

use aster_forge_auth::accounts::{Account, AccountLock};
use aster_forge_auth::sessions::{BearerIssue, Revocation};
use aster_forge_auth::sign_in::{FirstFactor, SecondFactorInput, SignInLock};
use aster_forge_auth::tokens::TokenLifetime;
use aster_forge_auth::{AccountId, AuthConnection, SessionId};
use aster_forge_db::transaction::with_transaction;
use aster_yggdrasil_migration::secrets::{SealedSecretSubject, SecretKeys};
use aster_yggdrasil_model::entities::{minecraft_profile, yggdrasil_session_extra};
use aster_yggdrasil_model::types::permission::capability;

use super::error::{YggdrasilError, YggdrasilErrorKind};
use crate::config::yggdrasil::{RuntimeYggdrasilPolicy, launcher_token_lifetime};
use crate::db::repository::minecraft_profile_repo;
use crate::db::repository::yggdrasil_session_repo::{self, NewYggdrasilSession};
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;
use crate::services::auth::local::RequestClient;
use crate::services::user;

/// The client token of the launcher session `session_id`, sealed for its extras row.
///
/// # Errors
///
/// An internal error when sealing fails.
pub(super) fn seal_client_token(
    keys: &SecretKeys,
    session_id: &str,
    client_token: &str,
) -> Result<String> {
    keys.seal(
        &SealedSecretSubject::ClientToken {
            session_id: session_id.to_owned(),
        },
        client_token,
    )
    .map_err(|error| {
        AsterError::internal_error(format!(
            "sealing the client token of launcher session {session_id} failed: {error}"
        ))
    })
}

/// The plaintext a stored client-token envelope holds.
///
/// # Errors
///
/// A configuration error when the stored envelope does not open with `keys` (a master key the
/// database was not sealed with), naming the fix.
fn open_client_token(keys: &SecretKeys, session_id: &str, envelope: &str) -> Result<String> {
    keys.open(
        &SealedSecretSubject::ClientToken {
            session_id: session_id.to_owned(),
        },
        envelope,
    )
    .map_err(|error| AsterError::config_error(error.to_string()))
}

/// A live launcher session: the account as read with it, its `sid` and its protocol state.
pub struct LauncherSession {
    account: Account,
    session: SessionId,
    extras: yggdrasil_session_extra::Model,
}

impl LauncherSession {
    /// The account's id.
    #[must_use]
    pub const fn user_id(&self) -> i64 {
        self.account.id().get()
    }

    /// The account, as read with the session.
    #[must_use]
    pub const fn account(&self) -> &Account {
        &self.account
    }

    /// The session's `sid`.
    #[must_use]
    pub const fn session(&self) -> &SessionId {
        &self.session
    }

    /// The profile the session selected, if any.
    #[must_use]
    pub const fn selected_profile_id(&self) -> Option<i64> {
        self.extras.selected_profile_id
    }

    /// The launcher's `clientToken`, opened from its sealed storage with `keys`.
    ///
    /// # Errors
    ///
    /// A configuration error when the stored envelope does not open with `keys`.
    pub fn client_token(&self, keys: &SecretKeys) -> Result<String> {
        open_client_token(keys, self.session.as_str(), &self.extras.client_token)
    }
}

/// What a request does with its access token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TokenUse {
    /// `validate`, `join`, an upload: a temporarily invalid session (its profile was renamed) is
    /// refused.
    Act,
    /// `refresh`: a temporarily invalid session is renewed.
    Refresh,
}

/// The bearer session lifetime the policy sets now.
fn lifetime(policy: &RuntimeYggdrasilPolicy) -> Result<TokenLifetime> {
    launcher_token_lifetime(policy.token_ttl_days)
        .map_err(|error| AsterError::internal_error(format!("launcher session lifetime: {error}")))
}

/// What [`issue`] did.
#[derive(Debug)]
pub(super) enum LauncherIssue {
    /// A new launcher session: its access token.
    Issued(String),
    /// The account's access review is due: only the reset's session may go on.
    AccessReviewInProgress,
    /// The account must change its password first, which a launcher cannot do.
    PasswordChangeRequired,
    /// The account may not sign in now (gone, disabled, awaiting activation, or its sessions
    /// ended after the password passed).
    Refused,
}

/// Issues a launcher session for `factor` (an admitted password), with its protocol state, in
/// one transaction under the account's lock.
///
/// # Errors
///
/// The store's or the repository's database error.
pub(super) async fn issue<S: SharedRuntimeState>(
    state: &S,
    factor: &FirstFactor,
    client_token: &str,
    selected_profile_id: Option<i64>,
    policy: &RuntimeYggdrasilPolicy,
    client: &RequestClient,
) -> Result<LauncherIssue> {
    let kernel = state.accounts();
    let lifetime = lifetime(policy)?;
    let keep = policy.max_active_tokens;
    let address = client.ip_text();
    with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<LauncherIssue> {
            let pending = match kernel.accounts().lock_first_factor(auth, factor).await? {
                SignInLock::Pending(pending) => pending,
                SignInLock::AccessReviewInProgress => {
                    return Ok(LauncherIssue::AccessReviewInProgress);
                }
                SignInLock::Refused => return Ok(LauncherIssue::Refused),
            };
            let Some(signed_in) = kernel
                .no_second_factors()
                .sign_in(pending, SecondFactorInput::None)
                .await?
            else {
                return Ok(LauncherIssue::Refused);
            };
            match kernel
                .sessions()
                .issue_bearer_in(signed_in, lifetime, keep)
                .await?
            {
                BearerIssue::Issued(held, issued) => {
                    let sealed_client_token = seal_client_token(
                        &state.config().secrets.keys(),
                        issued.session().as_str(),
                        client_token,
                    )?;
                    yggdrasil_session_repo::create(
                        &held.auth().transaction(),
                        NewYggdrasilSession {
                            session_id: issued.session().as_str(),
                            sealed_client_token: &sealed_client_token,
                            selected_profile_id,
                            user_agent: client.user_agent(),
                            ip_address: Some(&address),
                        },
                    )
                    .await?;
                    Ok(LauncherIssue::Issued(issued.into_token().into_string()))
                }
                BearerIssue::Restricted(..) => Ok(LauncherIssue::PasswordChangeRequired),
            }
        },
    )
    .await
}

/// The live launcher session of `access_token`, for `usage`; with `client_token`, it must be the
/// session's. Every refusal is the protocol's invalid token: an unknown or ended session, one
/// without protocol state, a temporarily invalid one (unless refreshed), another client's token,
/// or an account banned from Yggdrasil access.
///
/// # Errors
///
/// [`YggdrasilErrorKind::InvalidToken`] for a refusal; the internal error of a failed read.
pub(super) async fn live<S: SharedRuntimeState>(
    state: &S,
    access_token: &str,
    client_token: Option<&str>,
    usage: TokenUse,
) -> std::result::Result<LauncherSession, YggdrasilError> {
    let invalid = || YggdrasilError::new(YggdrasilErrorKind::InvalidToken);
    let Some(request) = state
        .accounts()
        .sessions()
        .bearer(access_token)
        .await
        .map_err(|error| YggdrasilError::from(AsterError::from(error)))?
    else {
        tracing::debug!("yggdrasil token refused: no live session");
        return Err(invalid());
    };
    let Some(extras) =
        yggdrasil_session_repo::find_by_session_id(state.writer_db(), request.session().as_str())
            .await
            .map_err(YggdrasilError::from)?
    else {
        tracing::debug!("yggdrasil token refused: the session has no protocol state");
        return Err(invalid());
    };
    if usage == TokenUse::Act && extras.temporarily_invalidated_at.is_some() {
        tracing::debug!("yggdrasil token refused: temporarily invalid");
        return Err(invalid());
    }
    if let Some(client_token) = client_token {
        let stored = open_client_token(
            &state.config().secrets.keys(),
            request.session().as_str(),
            &extras.client_token,
        )
        .map_err(YggdrasilError::from)?;
        if client_token != stored {
            tracing::debug!("yggdrasil token refused: another client's token");
            return Err(invalid());
        }
    }
    let session = LauncherSession {
        account: request.account().clone(),
        session: request.session().clone(),
        extras,
    };
    if user::ban::is_user_banned(state, session.user_id(), capability::yggdrasil::ACCESS)
        .await
        .map_err(YggdrasilError::from)?
    {
        tracing::debug!(
            user_id = session.user_id(),
            "yggdrasil token refused: banned from Yggdrasil access"
        );
        return Err(invalid());
    }
    Ok(session)
}

/// Rotates `session`'s token (`refresh`): the session keeps its `sid`, gets a new token living the
/// policy's lifetime from now, selects `selected_profile_id` and is no longer temporarily
/// invalid. The old token stops. `None` when a concurrent refresh or invalidation got there first
/// or the session ended meanwhile.
///
/// # Errors
///
/// The store's or the repository's database error.
pub(super) async fn rotate<S: SharedRuntimeState>(
    state: &S,
    session: &LauncherSession,
    access_token: &str,
    selected_profile_id: Option<i64>,
    policy: &RuntimeYggdrasilPolicy,
) -> Result<Option<String>> {
    let kernel = state.accounts();
    let lifetime = lifetime(policy)?;
    let account = session.account.id();
    let sid = session.session.as_str();
    with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Option<String>> {
            let AccountLock::Held(held) = kernel.accounts().lock(auth, account).await? else {
                return Ok(None);
            };
            let Some(issued) = kernel
                .sessions()
                .rotate_bearer_in(&held, access_token, lifetime)
                .await?
            else {
                return Ok(None);
            };
            let txn = held.auth().transaction();
            if yggdrasil_session_repo::lock_by_session_id(&txn, sid)
                .await?
                .is_none()
            {
                return Err(AsterError::internal_error(
                    "a rotated launcher session has no protocol state",
                ));
            }
            yggdrasil_session_repo::renew(&txn, sid, selected_profile_id).await?;
            Ok(Some(issued.into_token().into_string()))
        },
    )
    .await
}

/// Revokes the session of `access_token` (`invalidate`), if it is live: fenced on the token, so a
/// token a concurrent refresh already replaced revokes nothing. Returns the session it revoked.
///
/// # Errors
///
/// The store's database error.
pub(super) async fn revoke<S: SharedRuntimeState>(
    state: &S,
    access_token: &str,
) -> Result<Option<LauncherSession>> {
    let kernel = state.accounts();
    let Some(request) = kernel.sessions().bearer(access_token).await? else {
        return Ok(None);
    };
    let Some(extras) =
        yggdrasil_session_repo::find_by_session_id(state.writer_db(), request.session().as_str())
            .await?
    else {
        return Ok(None);
    };
    let account = request.account().id();
    let revocation = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Revocation> {
            let AccountLock::Held(held) = kernel.accounts().lock(auth, account).await? else {
                return Ok(Revocation::NotLive);
            };
            Ok(kernel
                .sessions()
                .revoke_bearer_in(&held, access_token)
                .await?)
        },
    )
    .await?;
    Ok(match revocation {
        Revocation::Revoked => Some(LauncherSession {
            account: request.account().clone(),
            session: request.session().clone(),
            extras,
        }),
        Revocation::NotLive => None,
    })
}

/// Revokes every live launcher session of `account` (`signout`); panel sessions stay. Returns
/// how many.
///
/// # Errors
///
/// The store's database error.
pub(super) async fn revoke_all<S: SharedRuntimeState>(
    state: &S,
    account: AccountId,
) -> Result<u64> {
    let kernel = state.accounts();
    with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<u64> {
            let AccountLock::Held(held) = kernel.accounts().lock(auth, account).await? else {
                return Ok(0);
            };
            Ok(kernel.sessions().revoke_bearers_in(&held).await?)
        },
    )
    .await
}

/// The profile `session` selected, if any.
///
/// # Errors
///
/// The repository's database error.
pub(super) async fn selected_profile<S: SharedRuntimeState>(
    state: &S,
    session: Option<&LauncherSession>,
) -> Result<Option<minecraft_profile::Model>> {
    let Some(profile_id) = session.and_then(LauncherSession::selected_profile_id) else {
        return Ok(None);
    };
    minecraft_profile_repo::find_by_id(state.reader_db(), profile_id)
        .await
        .map(Some)
}

/// The live launcher session of `access_token` for another service (an upload, Minecraft
/// services): a temporarily invalid session is refused.
///
/// # Errors
///
/// [`YggdrasilErrorKind::InvalidToken`] for a refusal; the internal error of a failed read.
pub async fn launcher_session_for_protocol<S: SharedRuntimeState>(
    state: &S,
    access_token: &str,
) -> std::result::Result<LauncherSession, YggdrasilError> {
    live(state, access_token, None, TokenUse::Act).await
}
