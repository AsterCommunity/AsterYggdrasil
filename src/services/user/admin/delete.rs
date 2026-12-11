//! Deleting an account, in Forge's two steps.
//!
//! 1. [`delete_user`]: the administrator's request, through `AccountFlows::delete_account_in`.
//!    Under the locks, the last-administrator rule decides (`may_delete_in`); then Forge ends the
//!    account's sessions (launcher sessions included), links and allowances, the product's hooks
//!    remove its passkeys and linked sign-ins and record the purge task, and the row is marked
//!    deleted. Its name is free from the commit on.
//! 2. [`purge_deleted_user`]: the purge task, later. Under `AccountStore::lock_deleted`, it
//!    removes the account's Minecraft profiles with their textures, its wardrobe and library
//!    assets, and last its profile row; stored objects go after the commit.

use aster_forge_auth::AccountId;
use aster_forge_auth::AuthConnection;
use aster_forge_auth::accounts::DeletedLock;
use aster_forge_auth::accounts::lifecycle::NameAfterDeletion;
use aster_forge_auth::flows::AccountDeletion;
use aster_forge_auth::sessions::{Actor, AdminLock, Recency};
use aster_forge_db::transaction::{with_transaction, with_transaction_effects};

use super::update::{last_administrator, sign_in_again};
use super::{DeleteAdminUserOutput, get_user};
use crate::db::repository::{account_profile_repo, minecraft_profile_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::{SharedRuntimeState, TaskRuntimeState};
use crate::services::commit_effects::CommitEffects;
use crate::services::ops::audit::AuditRequestInfo;
use crate::services::user::profile;
use crate::services::{texture, yggdrasil::session_flow};

/// Deletes an account as `actor` (step 1). The last active administrator is refused (audited).
pub async fn delete_user<S>(
    state: &S,
    actor: Actor<'_>,
    id: i64,
    info: &AuditRequestInfo,
) -> Result<DeleteAdminUserOutput>
where
    S: SharedRuntimeState + TaskRuntimeState,
{
    let user = get_user(state, id).await?;
    let kernel = state.accounts();
    let (accounts, flows) = (kernel.accounts(), kernel.flows());
    let refused = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<bool> {
            let held = match accounts
                .lock_for_admin(auth, &actor, AccountId::new(id), Recency::Any)
                .await?
            {
                AdminLock::Held(held) => held,
                AdminLock::SignInAgain => return Err(sign_in_again()),
                AdminLock::NotFound => {
                    return Err(AsterError::record_not_found(format!("user #{id}")));
                }
            };
            Ok(
                match flows
                    .delete_account_in(held, NameAfterDeletion::Release, info)
                    .await?
                {
                    AccountDeletion::Deleted(_) => false,
                    AccountDeletion::Refused => true,
                },
            )
        },
    )
    .await?;
    if refused {
        return Err(last_administrator());
    }
    state.wake_background_task_dispatcher();
    tracing::debug!(user_id = id, "admin user deleted; purge queued");
    Ok(DeleteAdminUserOutput { user })
}

/// What the purge of a deleted account removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PurgedUser {
    /// Minecraft profiles removed.
    pub profiles: usize,
    /// Profile-bound textures removed.
    pub profile_textures: usize,
    /// Wardrobe textures removed.
    pub wardrobe_textures: usize,
}

/// Removes a deleted account's content (step 2, the purge task): its Minecraft profiles and
/// their textures, its wardrobe assets, and last its profile row, in one transaction under the
/// deleted account's lock. Stored objects (texture blobs the orphan sweep misses, the uploaded
/// avatar) are released after a confirmed commit. `None` when the id is live or unknown.
pub async fn purge_deleted_user<S>(state: &S, id: i64) -> Result<Option<PurgedUser>>
where
    S: SharedRuntimeState,
{
    let accounts = state.accounts().accounts();
    let outcome = with_transaction_effects(
        &AuthConnection::new(state.writer_db()),
        CommitEffects::new(state),
        async |auth, effects| -> Result<_> {
            let DeletedLock::Held(held) = accounts.lock_deleted(auth, AccountId::new(id)).await?
            else {
                return Ok(None);
            };
            let txn = held.auth().transaction();
            let avatar_profile = account_profile_repo::lock_by_id(&txn, id).await?;
            let mut purged = PurgedUser::default();
            for minecraft in minecraft_profile_repo::list_by_user(&txn, id).await? {
                let deleted = session_flow::delete_profile_on(&txn, effects, &minecraft).await?;
                purged.profiles += 1;
                purged.profile_textures += deleted.deleted_texture_count;
            }
            purged.wardrobe_textures = texture::delete_all_assets_for_user_on(&txn, effects, id)
                .await?
                .wardrobe;
            account_profile_repo::delete_by_id(&txn, id).await?;
            Ok(Some((purged, avatar_profile)))
        },
    )
    .await?;
    let Some((purged, avatar_profile)) = outcome else {
        return Ok(None);
    };
    if let Some(avatar_profile) = avatar_profile.as_ref() {
        profile::delete_upload_objects(state, avatar_profile).await;
    }
    tracing::debug!(
        user_id = id,
        profiles = purged.profiles,
        profile_textures = purged.profile_textures,
        wardrobe_textures = purged.wardrobe_textures,
        "deleted user purged"
    );
    Ok(Some(purged))
}
