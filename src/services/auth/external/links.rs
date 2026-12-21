//! The external identities linked to an account (Forge's identity store): the account's list and
//! an unlink under the account's lock. Expired sign-ins are Forge's upkeep (`ExternalStores::upkeep`).

use aster_forge_api::{CursorPage, DateTimeIdCursor, PageLimit};
use aster_forge_auth::AccountId;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::external::store::{ExternalIdentity, IdentityCursor, IdentityId, Unlink};
use aster_forge_auth::sessions::{Recency, SessionLock, SessionProof};
use aster_forge_db::transaction::with_transaction;
use aster_yggdrasil_model::entities::external_auth_provider;

use crate::db::repository::external_auth_provider_repo;
use crate::errors::Result;
use crate::runtime::SharedRuntimeState;

use super::ExternalAuthLinkInfo;

/// The identities linked to `account`, oldest link first, `limit` per page (the handler's; Forge
/// cuts it to its own maximum), after `cursor` (the previous page's `next_cursor`). `total` counts the account's
/// identities (at most one per provider), read with the page. An identity whose provider row is
/// gone is left out of the page.
///
/// # Errors
///
/// The store's or repository's database error.
pub async fn list_links_paginated(
    state: &impl SharedRuntimeState,
    account: i64,
    limit: PageLimit,
    cursor: Option<(chrono::DateTime<chrono::Utc>, i64)>,
) -> Result<CursorPage<ExternalAuthLinkInfo, DateTimeIdCursor>> {
    let cursor = cursor.map(|(created_at, id)| IdentityCursor {
        created_at,
        id: IdentityId::new(id),
    });
    let page = state
        .accounts()
        .external_identities()
        .list_for_account(AccountId::new(account), limit, cursor.as_ref())
        .await?;
    let provider_ids = page
        .items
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
    let next_cursor = page.next_cursor.map(|next| DateTimeIdCursor {
        value: next.created_at,
        id: next.id.get(),
    });
    let items = page
        .items
        .into_iter()
        .filter_map(|identity| {
            let provider = provider_lookup.get(&identity.provider.get())?;
            Some(link_to_info(identity, provider))
        })
        .collect::<Vec<_>>();
    Ok(CursorPage::new(items, page.total, page.limit, next_cursor))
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
/// [`Unlink::NotLinked`] when the session ended or the identity is not that account's.
///
/// # Errors
///
/// The store's database error.
pub async fn delete_link<S: SharedRuntimeState>(
    state: &S,
    by: &SessionProof,
    id: i64,
) -> Result<Unlink> {
    let kernel = state.accounts();
    with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<Unlink> {
            let SessionLock::Held(held) = kernel
                .accounts()
                .lock_session(auth, by, Recency::Any)
                .await?
            else {
                return Ok(Unlink::NotLinked);
            };
            Ok(kernel
                .external_identities()
                .unlink_in(held.into_held(), IdentityId::new(id))
                .await?)
        },
    )
    .await
}

/// The account's identity `id` with its provider, paged through every page: the unlink's audit
/// snapshot must not depend on the target sitting in the first page (an account's identities
/// outnumber the store's 100-per-page cut once it links more providers). `None` when no page
/// names it — not linked, or its provider row is gone, which the listing already leaves out.
///
/// # Errors
///
/// The store's or repository's database error.
pub async fn find_link_by_id(
    state: &impl SharedRuntimeState,
    account: i64,
    id: i64,
) -> Result<Option<ExternalAuthLinkInfo>> {
    let mut cursor = None;
    loop {
        let page =
            list_links_paginated(state, account, PageLimit::new(u64::MAX, u64::MAX), cursor)
                .await?;
        if let Some(link) = page.items.into_iter().find(|link| link.id == id) {
            return Ok(Some(link));
        }
        cursor = match page.next_cursor {
            Some(next) => Some((next.value, next.id)),
            None => return Ok(None),
        };
    }
}
