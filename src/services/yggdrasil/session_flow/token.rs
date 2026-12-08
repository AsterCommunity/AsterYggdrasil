use actix_web::HttpRequest;
use chrono::{DateTime, Duration, Utc};

use crate::config::yggdrasil::RuntimeYggdrasilPolicy;
use crate::db::repository::{minecraft_profile_repo, yggdrasil_token_repo};
use crate::errors::Result;
use crate::runtime::{CacheRuntimeState, DatabaseRuntimeState, TextureStorageRuntimeState};
use crate::services::commit_effects::CommitEffects;
use crate::services::user;
use aster_forge_crypto::sha256_hex;
use aster_forge_db::transaction::with_effects;
use aster_yggdrasil_model::entities::{minecraft_profile, yggdrasil_token};
use aster_yggdrasil_model::types::permission::capability;

use super::error::{YggdrasilError, YggdrasilErrorKind};

pub(super) struct IssuedToken {
    pub(super) token_id: i64,
    pub(super) access_token: String,
}

#[expect(
    clippy::too_many_arguments,
    reason = "token issuance carries the issue time, the owner, the client binding and the session metadata"
)]
async fn issue_token_in_connection<C: sea_orm::ConnectionTrait>(
    db: &C,
    now: DateTime<Utc>,
    user_id: i64,
    client_token: &str,
    selected_profile_id: Option<i64>,
    policy: &RuntimeYggdrasilPolicy,
    user_agent: Option<String>,
    ip_address: Option<String>,
) -> Result<(IssuedToken, Vec<String>)> {
    let token_ttl_days =
        aster_forge_utils::numbers::u64_to_i64(policy.token_ttl_days, "yggdrasil token ttl days")?;
    let access_token = aster_forge_utils::id::new_short_token();
    tracing::debug!(
        user_id,
        selected_profile_id,
        token_ttl_days,
        max_active_tokens = policy.max_active_tokens,
        has_user_agent = user_agent.is_some(),
        has_ip_address = ip_address.is_some(),
        "creating yggdrasil token"
    );
    let token = yggdrasil_token_repo::create(
        db,
        yggdrasil_token_repo::CreateYggdrasilToken {
            user_id,
            access_token_hash: &sha256_hex(access_token.as_bytes()),
            client_token,
            selected_profile_id,
            issued_at: now,
            expires_at: now + Duration::days(token_ttl_days),
            user_agent,
            ip_address,
        },
    )
    .await?;
    let pruned_hashes =
        yggdrasil_token_repo::prune_oldest_for_user(db, now, user_id, policy.max_active_tokens)
            .await?;
    tracing::debug!(
        user_id,
        token_id = token.id,
        selected_profile_id,
        "created yggdrasil token"
    );

    Ok((
        IssuedToken {
            token_id: token.id,
            access_token,
        },
        pruned_hashes,
    ))
}

pub(super) async fn issue_token<S>(
    state: &S,
    user_id: i64,
    client_token: &str,
    selected_profile_id: Option<i64>,
    policy: &RuntimeYggdrasilPolicy,
    req: &HttpRequest,
) -> std::result::Result<IssuedToken, YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let user_agent = crate::services::auth::local::user_agent(req);
    let ip_address = crate::services::auth::local::peer_ip(req);
    tracing::debug!(
        user_id,
        selected_profile_id,
        has_user_agent = user_agent.is_some(),
        has_ip_address = ip_address.is_some(),
        "issuing yggdrasil token"
    );
    // Pruned tokens are evicted after a confirmed or unknown commit outcome.
    with_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async |txn, effects| -> Result<_> {
            // A new token dated at the start of its transaction: the statements it may wait
            // for are the pruning of this user's own older tokens, so its expiry is at most
            // that wait early.
            let (issued, pruned_hashes) = issue_token_in_connection(
                txn,
                crate::runtime::clock::unlocked_write_time(state.clock())?,
                user_id,
                client_token,
                selected_profile_id,
                policy,
                user_agent.clone(),
                ip_address.clone(),
            )
            .await?;
            effects.invalidate_tokens(pruned_hashes);
            Ok(issued)
        },
    )
    .await
    .map_err(YggdrasilError::from)
}

pub(super) async fn refresh_token<S>(
    state: &S,
    old_access_token: &str,
    user_id: i64,
    client_token: &str,
    selected_profile_id: Option<i64>,
    policy: &RuntimeYggdrasilPolicy,
    req: &HttpRequest,
) -> std::result::Result<IssuedToken, YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let user_agent = crate::services::auth::local::user_agent(req);
    let ip_address = crate::services::auth::local::peer_ip(req);
    let old_access_token_hash = sha256_hex(old_access_token.as_bytes());
    tracing::debug!(
        user_id,
        selected_profile_id,
        has_user_agent = user_agent.is_some(),
        has_ip_address = ip_address.is_some(),
        "refreshing yggdrasil token"
    );
    // authlib-injector/Yggdrasil refresh requires failure to leave the
    // original token valid, so revocation and replacement issuance must commit
    // or roll back together. The old and pruned tokens are evicted after a
    // confirmed or unknown commit outcome, so a committed-but-unreported
    // refresh never leaves the revoked token accepted from the cache.
    let refreshed = with_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async |txn, effects| -> Result<_> {
            // One reading for the revocation and the new token: the revocation is a
            // compare-and-swap on the old token, and the new token is dated as on issue.
            let now = crate::runtime::clock::unlocked_write_time(state.clock())?;
            if !yggdrasil_token_repo::revoke_by_access_hash(
                txn,
                now,
                &old_access_token_hash,
            )
            .await?
            {
                // Nothing was written; the empty transaction commits harmlessly.
                return Ok(None);
            }
            effects.invalidate_tokens([old_access_token_hash.clone()]);
            let (issued, pruned_hashes) = issue_token_in_connection(
                txn,
                now,
                user_id,
                client_token,
                selected_profile_id,
                policy,
                user_agent,
                ip_address,
            )
            .await?;
            effects.invalidate_tokens(pruned_hashes);
            Ok(Some(issued))
        },
    )
    .await
    .map_err(YggdrasilError::from)?;
    let Some(issued) = refreshed else {
        tracing::debug!(user_id, "yggdrasil refresh could not revoke old token");
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    };
    tracing::debug!(
        user_id,
        token_id = issued.token_id,
        selected_profile_id,
        "yggdrasil token refresh transaction committed"
    );
    Ok(issued)
}

/// Resolves an access token for a protocol endpoint without a client-token
/// match requirement; fails with the Yggdrasil invalid-token error when the
/// token is revoked, expired, or unknown.
pub async fn active_token_for_protocol<S>(
    state: &S,
    access_token: &str,
) -> std::result::Result<yggdrasil_token::Model, YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    active_token(state, access_token, None).await
}

/// Background-task helper: deletes expired and revoked token rows past their
/// validity window and flushes the token cache so stale entries do not
/// outlive the cleanup. Returns the number of rows removed.
pub async fn cleanup_expired_or_revoked_tokens<S>(state: &S) -> Result<u64>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    let removed =
        yggdrasil_token_repo::delete_expired_or_revoked(
            state.writer_db(),
            crate::runtime::clock::cleanup_time(state.clock(), "a Yggdrasil token refresh")?,
        )
            .await?;
    super::cache::invalidate_all_tokens(state).await;
    tracing::debug!(removed, "cleaned up expired or revoked yggdrasil tokens");
    Ok(removed)
}

pub(super) async fn active_token<S>(
    state: &S,
    access_token: &str,
    client_token: Option<&str>,
) -> std::result::Result<yggdrasil_token::Model, YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    token_for_operation(state, access_token, client_token, false).await
}

pub(super) async fn refreshable_token<S>(
    state: &S,
    access_token: &str,
    client_token: Option<&str>,
) -> std::result::Result<yggdrasil_token::Model, YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    token_for_operation(state, access_token, client_token, true).await
}

async fn token_for_operation<S>(
    state: &S,
    access_token: &str,
    client_token: Option<&str>,
    allow_temporarily_invalid: bool,
) -> std::result::Result<yggdrasil_token::Model, YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    let access_token_hash = sha256_hex(access_token.as_bytes());
    let token = match super::cache::get_token(state, &access_token_hash).await {
        Some(token) => {
            tracing::debug!(token_id = token.id, "yggdrasil token cache hit");
            token
        }
        None => {
            let Some(token) =
                yggdrasil_token_repo::find_by_access_hash(state.reader_db(), &access_token_hash)
                    .await
                    .map_err(YggdrasilError::from)?
            else {
                tracing::debug!("yggdrasil token lookup missed");
                return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
            };
            token
        }
    };
    // A read-path check that writes nothing: it compares the cached or read row's expiry.
    let now = crate::runtime::clock::read_time(state.clock()).map_err(YggdrasilError::from)?;
    if token.revoked_at.is_some() || token.expires_at <= now {
        tracing::debug!(
            token_id = token.id,
            user_id = token.user_id,
            revoked = token.revoked_at.is_some(),
            expired = token.expires_at <= now,
            "yggdrasil token rejected because it is inactive"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    }
    super::cache::set_token(state, &access_token_hash, &token).await;
    if token.temporarily_invalidated_at.is_some() && !allow_temporarily_invalid {
        tracing::debug!(
            token_id = token.id,
            user_id = token.user_id,
            "yggdrasil token rejected because it is temporarily invalid"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    }
    if let Some(client_token) = client_token
        && token.client_token != client_token
    {
        tracing::debug!(
            token_id = token.id,
            user_id = token.user_id,
            "yggdrasil token rejected because client token did not match"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    }
    if user::ban::is_user_banned(state, token.user_id, capability::yggdrasil::ACCESS)
        .await
        .map_err(YggdrasilError::from)?
    {
        tracing::debug!(
            token_id = token.id,
            user_id = token.user_id,
            "yggdrasil token rejected because user is banned from yggdrasil access"
        );
        return Err(YggdrasilError::new(YggdrasilErrorKind::InvalidToken));
    }
    tracing::debug!(
        token_id = token.id,
        user_id = token.user_id,
        selected_profile_id = token.selected_profile_id,
        "yggdrasil token resolved"
    );
    Ok(token)
}

pub(super) async fn selected_profile_for_token<S: DatabaseRuntimeState>(
    state: &S,
    token: Option<&yggdrasil_token::Model>,
) -> std::result::Result<Option<minecraft_profile::Model>, YggdrasilError> {
    let Some(profile_id) = token.and_then(|token| token.selected_profile_id) else {
        tracing::debug!("yggdrasil token has no selected profile");
        return Ok(None);
    };
    let profile = minecraft_profile_repo::find_by_id(state.reader_db(), profile_id)
        .await
        .map_err(YggdrasilError::from)?;
    tracing::debug!(
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        "loaded yggdrasil selected profile for token"
    );
    Ok(Some(profile))
}

pub(super) async fn revoke_by_access_token<S>(
    state: &S,
    access_token: &str,
) -> std::result::Result<(), YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    let access_token_hash = sha256_hex(access_token.as_bytes());
    let revoked = yggdrasil_token_repo::revoke_by_access_hash(
        state.writer_db(),
        crate::runtime::clock::unlocked_write_time(state.clock()).map_err(YggdrasilError::from)?,
        &access_token_hash,
    )
    .await
    .map_err(YggdrasilError::from)?;
    invalidate_token_cache_by_hash(state, &access_token_hash).await;
    tracing::debug!(revoked, "revoked yggdrasil token by access hash");
    Ok(())
}

pub(super) async fn revoke_all_for_user<S>(
    state: &S,
    user_id: i64,
) -> std::result::Result<(), YggdrasilError>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    let (revoked, hashes) = yggdrasil_token_repo::revoke_all_for_user_returning_hashes(
        state.writer_db(),
        crate::runtime::clock::unlocked_write_time(state.clock()).map_err(YggdrasilError::from)?,
        user_id,
    )
    .await
    .map_err(YggdrasilError::from)?;
    invalidate_token_cache_hashes(state, &hashes).await;
    tracing::debug!(user_id, revoked, "revoked all yggdrasil tokens for user");
    Ok(())
}

pub(crate) async fn invalidate_token_cache_by_hash<S>(state: &S, access_token_hash: &str)
where
    S: CacheRuntimeState,
{
    super::cache::invalidate_token(state, access_token_hash).await;
}

pub(crate) async fn invalidate_token_cache_hashes<S>(state: &S, access_token_hashes: &[String])
where
    S: CacheRuntimeState,
{
    super::cache::invalidate_tokens(state, access_token_hashes).await;
}

/// Same as the user-scoped invalidation, scoped to one profile. This is an
/// early eviction before a write; callers that revoke or invalidate tokens
/// collect the hashes again inside their transaction, which also covers
/// tokens issued after this read.
pub(crate) async fn invalidate_token_cache_for_selected_profile<S>(
    state: &S,
    selected_profile_id: i64,
) -> Result<Vec<String>>
where
    S: CacheRuntimeState + DatabaseRuntimeState,
{
    let hashes = yggdrasil_token_repo::list_active_hashes_for_selected_profile(
        state.writer_db(),
        selected_profile_id,
    )
    .await?;
    invalidate_token_cache_hashes(state, &hashes).await;
    Ok(hashes)
}
