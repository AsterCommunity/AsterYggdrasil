use crate::db::repository::{
    external_auth_email_verification_flow_repo, external_auth_identity_repo,
    external_auth_login_flow_repo, external_auth_provider_repo,
};
use crate::errors::Result;
use crate::runtime::SharedRuntimeState;
use aster_forge_api::{CursorPage, DateTimeIdCursor};
use aster_yggdrasil_model::entities::{external_auth_identity, external_auth_provider};

use super::ExternalAuthLinkInfo;

/// Lists every external identity linked to the given user, oldest first.
/// Links whose provider row was deleted are skipped.
pub async fn list_links(
    state: &impl SharedRuntimeState,
    user_id: i64,
) -> Result<Vec<ExternalAuthLinkInfo>> {
    let identities = external_auth_identity_repo::list_for_user(state.writer_db(), user_id).await?;
    let providers = external_auth_provider_repo::find_all(state.writer_db()).await?;
    let provider_lookup = providers
        .into_iter()
        .map(|provider| (provider.id, provider))
        .collect::<std::collections::HashMap<_, _>>();
    Ok(identities
        .into_iter()
        .filter_map(|identity| {
            let provider = provider_lookup.get(&identity.provider_id)?;
            Some(link_to_info(identity, provider))
        })
        .collect())
}

/// Cursor-paginated variant of [`list_links`], ordered by `(created_at, id)`.
/// `limit` is clamped to 1..=100; `cursor` is the previous page's
/// `next_cursor` value.
pub async fn list_links_paginated(
    state: &impl SharedRuntimeState,
    user_id: i64,
    limit: u64,
    cursor: Option<(chrono::DateTime<chrono::Utc>, i64)>,
) -> Result<CursorPage<ExternalAuthLinkInfo, DateTimeIdCursor>> {
    let limit = limit.clamp(1, 100);
    let page = external_auth_identity_repo::list_for_user_cursor(
        state.writer_db(),
        user_id,
        limit,
        cursor,
    )
    .await?;
    let next_cursor = if page.has_more {
        page.items.last().map(|identity| DateTimeIdCursor {
            value: identity.created_at,
            id: identity.id,
        })
    } else {
        None
    };
    let provider_ids = page
        .items
        .iter()
        .map(|identity| identity.provider_id)
        .collect::<std::collections::BTreeSet<_>>();
    let provider_ids = provider_ids.into_iter().collect::<Vec<_>>();
    let providers =
        external_auth_provider_repo::find_by_ids(state.writer_db(), &provider_ids).await?;
    let provider_lookup = providers
        .into_iter()
        .map(|provider| (provider.id, provider))
        .collect::<std::collections::HashMap<_, _>>();
    let items = page
        .items
        .into_iter()
        .filter_map(|identity| {
            let provider = provider_lookup.get(&identity.provider_id)?;
            Some(link_to_info(identity, provider))
        })
        .collect::<Vec<_>>();
    Ok(CursorPage::new(items, page.total, limit, next_cursor))
}

fn link_to_info(
    identity: external_auth_identity::Model,
    provider: &external_auth_provider::Model,
) -> ExternalAuthLinkInfo {
    ExternalAuthLinkInfo {
        id: identity.id,
        provider_id: identity.provider_id,
        provider_key: provider.key.clone(),
        provider_kind: provider.provider_kind,
        provider_display_name: provider.display_name.clone(),
        provider_icon_url: provider.icon_url.clone(),
        issuer: identity.identity_namespace,
        subject: identity.subject,
        email_snapshot: identity.email_snapshot,
        display_name_snapshot: identity.display_name_snapshot,
        created_at: identity.created_at,
        updated_at: identity.updated_at,
        last_login_at: identity.last_login_at,
    }
}

/// Deletes the identity link with `id` only when it belongs to `user_id`.
/// Returns `false` when no matching row exists.
pub async fn delete_link(state: &impl SharedRuntimeState, user_id: i64, id: i64) -> Result<bool> {
    external_auth_identity_repo::delete_for_user(state.writer_db(), id, user_id).await
}

/// Removes expired external auth login flows and email verification flows.
/// Returns the total number of rows deleted; intended for the cleanup task.
pub async fn cleanup_expired_flows(state: &impl SharedRuntimeState) -> Result<u64> {
    let now =
        crate::runtime::clock::cleanup_time(state.clock(), "an external sign-in flow consumption")?;
    let login_flows =
        external_auth_login_flow_repo::cleanup_expired(state.writer_db(), now).await?;
    let email_flows =
        external_auth_email_verification_flow_repo::cleanup_expired(state.writer_db(), now).await?;
    Ok(login_flows + email_flows)
}
