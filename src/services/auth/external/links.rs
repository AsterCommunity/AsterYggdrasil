//! The external identities linked to an account (Forge's identity store): the account's list, an
//! unlink under the account's lock, and the periodic removal of expired sign-ins.

use std::num::NonZeroU32;

use aster_forge_api::{CursorPage, DateTimeIdCursor};
use aster_forge_auth::AccountId;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::external::store::{ExternalIdentity, IdentityCursor, IdentityId};
use aster_forge_auth::sessions::{Recency, SessionLock, SessionProof};
use aster_forge_auth::stage::Identity;
use aster_forge_db::transaction::with_transaction;
use aster_yggdrasil_model::entities::external_auth_provider;

use crate::db::repository::external_auth_provider_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::SharedRuntimeState;

use super::ExternalAuthLinkInfo;

/// How many expired sign-ins one cleanup run removes at most.
const CLEANUP_LIMIT: NonZeroU32 = NonZeroU32::MIN.saturating_add(999);

/// The identities linked to `account`, oldest link first, `limit` per page (clamped to 1..=100),
/// after `cursor` (the previous page's `next_cursor`). An identity whose provider row is gone is
/// skipped. `total` counts the account's identities (at most one per provider).
///
/// # Errors
///
/// The store's or repository's database error.
pub async fn list_links_paginated(
    state: &impl SharedRuntimeState,
    account: i64,
    limit: u64,
    cursor: Option<(chrono::DateTime<chrono::Utc>, i64)>,
) -> Result<CursorPage<ExternalAuthLinkInfo, DateTimeIdCursor>> {
    let limit = limit.clamp(1, 100);
    // TODO(forge-708): take the total from `list_for_account` once Forge answers it.
    let identities = all_identities(state, AccountId::new(account)).await?;
    let total = aster_forge_utils::numbers::usize_to_u64(identities.len(), "linked identities")?;
    let after = identities
        .iter()
        .take_while(|identity| {
            cursor.is_some_and(|(created_at, id)| {
                (identity.created_at, identity.id.get()) <= (created_at, id)
            })
        })
        .count();
    let page_len = aster_forge_utils::numbers::u64_to_usize(limit, "link page size")?;
    let page = identities
        .iter()
        .skip(after)
        .take(page_len)
        .cloned()
        .collect::<Vec<_>>();
    let next_cursor = (identities.len() > after.saturating_add(page.len()))
        .then(|| page.last())
        .flatten()
        .map(|identity| DateTimeIdCursor {
            value: identity.created_at,
            id: identity.id.get(),
        });
    let provider_ids = page
        .iter()
        .map(|identity| identity.provider.get())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let providers =
        external_auth_provider_repo::find_by_ids(state.writer_db(), &provider_ids).await?;
    let provider_lookup = providers
        .into_iter()
        .map(|provider| (provider.id, provider))
        .collect::<std::collections::HashMap<_, _>>();
    let items = page
        .into_iter()
        .filter_map(|identity| {
            let provider = provider_lookup.get(&identity.provider.get())?;
            Some(link_to_info(identity, provider))
        })
        .collect::<Vec<_>>();
    Ok(CursorPage::new(items, total, limit, next_cursor))
}

/// Every identity of `account`, oldest link first (one page in practice: an account has at most
/// one identity per provider).
async fn all_identities(
    state: &impl SharedRuntimeState,
    account: AccountId,
) -> Result<Vec<ExternalIdentity>> {
    let store = state.accounts().external_identities();
    let mut identities = Vec::new();
    let mut after: Option<IdentityCursor> = None;
    loop {
        let page = store
            .list_for_account(account, after, NonZeroU32::MAX)
            .await?;
        identities.extend(page.items);
        match page.next {
            Some(next) => after = Some(next),
            None => return Ok(identities),
        }
    }
}

fn link_to_info(
    identity: ExternalIdentity,
    provider: &external_auth_provider::Model,
) -> ExternalAuthLinkInfo {
    ExternalAuthLinkInfo {
        id: identity.id.get(),
        provider_id: identity.provider.get(),
        provider_key: provider.key.clone(),
        provider_kind: provider.provider_kind,
        provider_display_name: provider.display_name.clone(),
        provider_icon_url: provider.icon_url.clone(),
        issuer: identity.namespace.as_str().to_owned(),
        subject: identity.subject.as_str().to_owned(),
        email_snapshot: identity.email_snapshot,
        display_name_snapshot: identity.display_name_snapshot,
        created_at: identity.created_at,
        updated_at: identity.updated_at,
        last_login_at: identity.last_login_at,
    }
}

/// Unlinks the identity `id` from the account of the session `by`, under the account's lock.
/// Returns `false` when the session ended or the identity is not that account's.
///
/// # Errors
///
/// The store's database error.
pub async fn delete_link<S: SharedRuntimeState>(
    state: &S,
    by: &SessionProof,
    id: i64,
) -> Result<bool> {
    let kernel = state.accounts();
    with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<bool> {
            let SessionLock::Held(held) = kernel
                .accounts()
                .lock_session(auth, by, Recency::Any)
                .await?
            else {
                return Ok(false);
            };
            let held = held.into_held().advance::<Identity>();
            Ok(kernel
                .external_identities()
                .unlink_in(held.auth(), IdentityId::new(id))
                .await?)
        },
    )
    .await
}

/// Removes expired external sign-ins (login and pending flows), up to a bounded number per run.
/// Returns how many it removed; intended for the cleanup task.
///
/// # Errors
///
/// The store's error; flows removed before it stay removed.
pub async fn cleanup_expired_flows(state: &impl SharedRuntimeState) -> Result<u64> {
    state
        .accounts()
        .external_stores()
        .delete_expired_flows(CLEANUP_LIMIT)
        .await
        .map_err(AsterError::from)
}
