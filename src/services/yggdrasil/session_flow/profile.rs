use crate::api::error_code::AsterErrorCode;
use crate::config::yggdrasil::ProfileNamePolicy;
use crate::db::repository::{minecraft_profile_repo, yggdrasil_session_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, RuntimeConfigRuntimeState, TextureStorageRuntimeState,
};
use crate::services::commit_effects::CommitEffects;
use crate::services::user::ResourceWriter;
use crate::services::{texture, user};
use aster_forge_db::clock::WaitBound;
use aster_forge_db::transaction::{InTransaction, with_transaction_effects};
use aster_yggdrasil_model::entities::minecraft_profile;
use aster_yggdrasil_model::types::permission::capability;
use aster_yggdrasil_protocol::YggdrasilProfile;
use serde::Serialize;

/// Outcome of deleting a Minecraft profile: the profile snapshot plus the
/// cleanup performed alongside it.
#[derive(Debug, Clone)]
pub struct DeleteMinecraftProfileResult {
    /// The profile row as it looked right before deletion.
    pub profile: minecraft_profile::Model,
    /// Number of texture bindings removed with the profile.
    pub deleted_texture_count: usize,
    /// Number of tokens revoked because they selected this profile.
    pub revoked_token_count: u64,
}

/// Outcome of a profile rename, keeping the old name and the token state
/// change triggered by it.
#[derive(Debug, Clone)]
pub struct RenameMinecraftProfileResult {
    /// The profile row after the rename.
    pub profile: minecraft_profile::Model,
    /// Name the profile had before the rename.
    pub old_name: String,
    /// Number of bound tokens temporarily invalidated so launchers must
    /// refresh to pick up the new name.
    pub temporarily_invalidated_token_count: u64,
}

/// Administrative/user-facing info about a Minecraft profile.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct MinecraftProfileInfo {
    /// Profile row id.
    pub id: i64,
    /// Owning user's row id.
    pub user_id: i64,
    /// Profile UUID (unhyphenated 32-char hex) used as the Yggdrasil player id.
    pub uuid: String,
    /// Current player name.
    pub name: String,
    /// When the profile was created (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// When the profile was last updated (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

fn profile_name_taken_error() -> AsterError {
    AsterError::validation_error_code(
        crate::api::error_code::AsterErrorCode::MinecraftProfileNameTaken,
        "profile name already exists",
    )
}

/// Resolves which constraint a failed profile write violated, following the
/// same approach as account creation: the classified database error kind
/// tells a unique violation apart, and a fresh lookup decides whether the
/// name is the colliding value. The lookup runs after the transaction ended
/// (PostgreSQL rejects statements in an aborted transaction). Anything else —
/// UUID collisions included — propagates unchanged.
async fn map_profile_name_conflict<S>(
    state: &S,
    error: AsterError,
    name: &str,
    profile_id: Option<i64>,
) -> AsterError
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    if error.database_error_kind() != Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint) {
        return error;
    }
    let allow_non_ascii = profile_name_policy(state).allows_non_ascii();
    match minecraft_profile_repo::find_by_name(state.writer_db(), name, allow_non_ascii).await {
        Ok(Some(existing)) if Some(existing.id) != profile_id => profile_name_taken_error(),
        _ => error,
    }
}

fn profile_name_policy<S: RuntimeConfigRuntimeState>(state: &S) -> ProfileNamePolicy {
    state.runtime_config().yggdrasil().profile_name_policy
}

fn validate_profile_name<S: RuntimeConfigRuntimeState>(state: &S, name: &str) -> Result<()> {
    let policy = profile_name_policy(state);
    if policy.is_valid(name) {
        return Ok(());
    }
    Err(AsterError::validation_error_code(
        AsterErrorCode::MinecraftProfileNameInvalid,
        policy.invalid_message(),
    ))
}

/// Refuses a policy switch that would make existing profiles unjoinable.
pub(crate) async fn ensure_profile_name_policy_compatible<S: DatabaseRuntimeState>(
    state: &S,
    policy: ProfileNamePolicy,
) -> Result<()> {
    if policy.allows_non_ascii() {
        return Ok(());
    }
    let rejected =
        minecraft_profile_repo::count_names_outside_policy(state.reader_db(), false).await?;
    if rejected == 0 {
        return Ok(());
    }
    Err(AsterError::validation_error_code(
        AsterErrorCode::ConfigValidationFailed,
        format!(
            "cannot switch profile name policy to minecraft while {rejected} existing profile name(s) contain non-ASCII characters; rename them first"
        ),
    ))
}

/// Projects a profile row into the minimal Yggdrasil profile shape
/// (`id`/`name`, no properties) used in profile listings.
pub fn profile_summary(profile: &minecraft_profile::Model) -> YggdrasilProfile {
    YggdrasilProfile {
        id: profile.uuid.clone(),
        name: profile.name.clone(),
        properties: None,
    }
}

/// Projects a profile row into [`MinecraftProfileInfo`]; pure mapping.
pub fn profile_info(profile: &minecraft_profile::Model) -> MinecraftProfileInfo {
    MinecraftProfileInfo {
        id: profile.id,
        user_id: profile.user_id,
        uuid: profile.uuid.clone(),
        name: profile.name.clone(),
        created_at: profile.created_at,
        updated_at: profile.updated_at,
    }
}

/// Creates a Minecraft profile for the user: name is validated (3-16 ASCII
/// letters/digits/underscores) and must be unique among live profiles; the
/// UUID is a fresh random unhyphenated UUID.
pub async fn create_profile<S>(
    state: &S,
    user_id: i64,
    name: &str,
) -> Result<minecraft_profile::Model>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState + crate::runtime::MetricsRuntimeState,
{
    tracing::debug!(user_id, name_len = name.len(), "creating minecraft profile");
    user::ban::ensure_user_not_banned(state, user_id, capability::profile::MANAGE).await?;
    validate_profile_name(state, name)?;
    let allow_non_ascii = profile_name_policy(state).allows_non_ascii();
    // Name-uniqueness check and insert share one writer transaction: the
    // unique index is the hard backstop for a concurrent collision, and it
    // surfaces as the friendly "name taken" error instead of a raw DB
    // error.
    let profile = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<minecraft_profile::Model> {
            // Lock the owner's profile row: it serializes profile creations of one account so
            // the group quota below cannot be passed by two concurrent requests, and it orders this
            // transaction with a concurrent group reassignment or default-group fallback.
            let group_id = crate::db::repository::account_profile_repo::lock_by_id(txn, user_id)
                .await?
                .and_then(|owner| owner.user_group_id);
            user::group::ensure_profile_slot_in(txn, user_id, group_id).await?;
            // No lock: the owner row above is the transaction's only lock; the reading comes
            // after the transaction began and only dates the new row. No decision reads it:
            // the name check is the unique index's. An insert that waits for a concurrent
            // same-name insert either fails on the index or, if that one rolls back, lands with
            // the stamp taken before the wait; nothing compares that stamp.
            let now = state
                .clock()
                .now_unlocked(WaitBound::RowLocksOf("a Minecraft profile transaction"))?;
            if minecraft_profile_repo::find_by_name(txn, name, allow_non_ascii)
                .await?
                .is_some()
            {
                tracing::debug!(
                    user_id,
                    name_len = name.len(),
                    reason = "name_taken",
                    "minecraft profile creation rejected"
                );
                return Err(profile_name_taken_error());
            }
            minecraft_profile_repo::create(
                txn,
                user_id,
                &aster_forge_utils::id::new_short_token(),
                name,
                now,
            )
            .await
        },
    )
    .await;
    let profile = match profile {
        Ok(profile) => profile,
        Err(error) => return Err(map_profile_name_conflict(state, error, name, None).await),
    };
    tracing::debug!(
        user_id,
        profile_id = profile.id,
        profile_uuid = %profile.uuid,
        "created minecraft profile"
    );
    Ok(profile)
}

/// Deletes one of the user's profiles by UUID: removes its texture bindings
/// and assets, revokes tokens bound to it, then deletes the row, all in one
/// transaction. `None` when the UUID does not belong to this user.
pub async fn delete_profile_for_user<S>(
    state: &S,
    user_id: i64,
    uuid: &str,
) -> Result<Option<DeleteMinecraftProfileResult>>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    tracing::debug!(
        user_id,
        profile_uuid = uuid,
        "deleting minecraft profile for user"
    );
    user::ban::ensure_user_not_banned(state, user_id, capability::profile::MANAGE).await?;
    delete_profile(state, ResourceWriter::Owner, user_id, uuid).await
}

/// Administrative profile deletion: same lifecycle as
/// [`delete_profile_for_user`] without the owner's capability-ban check, so an
/// administrator can remove profiles of restricted accounts. `staff` must be allowed to manage
/// the owner (`ResourceWriter`), judged in the deletion's transaction.
pub async fn delete_profile_as_admin<S>(
    state: &S,
    staff: aster_forge_auth::AccountId,
    user_id: i64,
    uuid: &str,
) -> Result<Option<DeleteMinecraftProfileResult>>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    tracing::debug!(
        user_id,
        profile_uuid = uuid,
        "admin deleting minecraft profile"
    );
    delete_profile(state, ResourceWriter::Staff(staff), user_id, uuid).await
}

async fn delete_profile<S>(
    state: &S,
    writer: ResourceWriter,
    user_id: i64,
    uuid: &str,
) -> Result<Option<DeleteMinecraftProfileResult>>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let result = with_transaction_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async |txn, effects| -> Result<_> {
            writer.ensure_in(txn, &[user_id]).await?;
            let Some(profile) =
                minecraft_profile_repo::find_by_uuid_for_user(txn, uuid, user_id).await?
            else {
                return Ok(None);
            };
            delete_profile_on(txn, effects, &profile, state.clock())
                .await
                .map(Some)
        },
    )
    .await?;
    match result.as_ref() {
        Some(result) => tracing::debug!(
            user_id,
            profile_id = result.profile.id,
            profile_uuid = %result.profile.uuid,
            deleted_texture_count = result.deleted_texture_count,
            revoked_token_count = result.revoked_token_count,
            "deleted minecraft profile"
        ),
        None => tracing::debug!(
            user_id,
            profile_uuid = uuid,
            "minecraft profile delete skipped because profile was not found"
        ),
    }
    Ok(result)
}

/// Deletes a profile inside the caller's transaction: texture bindings and
/// unreferenced assets, every token that selected it, and the row itself. The
/// cache invalidations are recorded in `effects`, so a committed-but-unreported
/// deletion never leaves cached tokens or properties behind.
pub(crate) async fn delete_profile_on(
    txn: &impl InTransaction,
    effects: &mut CommitEffects,
    profile: &minecraft_profile::Model,
    clock: &aster_forge_db::clock::TxnClock,
) -> Result<DeleteMinecraftProfileResult> {
    let deleted_textures =
        texture::delete_all_textures_for_profile_on(txn, effects, profile.id, clock).await?;
    let revoked_token_count = yggdrasil_session_repo::delete_for_profile(txn, profile.id).await?;
    effects.invalidate_profile_textures(profile.id);
    effects.invalidate_profile_name(&profile.name);
    let deleted_profile = minecraft_profile_repo::delete_by_id(txn, profile.id)
        .await?
        .unwrap_or_else(|| profile.clone());
    Ok(DeleteMinecraftProfileResult {
        profile: deleted_profile,
        deleted_texture_count: deleted_textures.len(),
        revoked_token_count,
    })
}

/// User-facing rename: checks ban status and name validity, verifies the
/// profile belongs to the user, then delegates to [`rename_profile`]. `None`
/// when the UUID does not belong to this user.
pub async fn rename_profile_for_user<S>(
    state: &S,
    user_id: i64,
    uuid: &str,
    new_name: &str,
) -> Result<Option<RenameMinecraftProfileResult>>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + crate::runtime::MetricsRuntimeState,
{
    tracing::debug!(
        user_id,
        profile_uuid = uuid,
        new_name_len = new_name.len(),
        "renaming minecraft profile for user"
    );
    user::ban::ensure_user_not_banned(state, user_id, capability::profile::MANAGE).await?;
    validate_profile_name(state, new_name)?;
    let Some(profile) =
        minecraft_profile_repo::find_by_uuid_for_user(state.reader_db(), uuid, user_id).await?
    else {
        tracing::debug!(
            user_id,
            profile_uuid = uuid,
            "minecraft profile rename skipped because profile was not found"
        );
        return Ok(None);
    };
    rename_profile(state, ResourceWriter::Owner, profile, new_name)
        .await
        .map(Some)
}

/// Renames a profile inside a transaction: UUID, texture bindings, and audit
/// trail stay intact, tokens bound to the profile are temporarily invalidated
/// so launchers must call refresh to observe the new name. Same-name requests
/// are a counted no-op. Staff (`writer`) must be allowed to manage the owner, judged in the
/// rename's transaction.
pub async fn rename_profile<S>(
    state: &S,
    writer: ResourceWriter,
    profile: minecraft_profile::Model,
    new_name: &str,
) -> Result<RenameMinecraftProfileResult>
where
    S: CacheRuntimeState
        + DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState,
{
    validate_profile_name(state, new_name)?;
    let allow_non_ascii = profile_name_policy(state).allows_non_ascii();
    if profile.name == new_name {
        tracing::debug!(
            profile_id = profile.id,
            profile_uuid = %profile.uuid,
            "minecraft profile rename no-op because name is unchanged"
        );
        return Ok(RenameMinecraftProfileResult {
            old_name: profile.name.clone(),
            profile,
            temporarily_invalidated_token_count: 0,
        });
    }

    // Cheap writer-side pre-check before any cache churn: a name already
    // taken by another profile fails here without evicting token cache
    // entries. The in-transaction re-check below still guards races.
    let name_taken =
        minecraft_profile_repo::find_by_name(state.writer_db(), new_name, allow_non_ascii)
            .await?
            .is_some_and(|existing| existing.id != profile.id);
    if name_taken {
        return Err(profile_name_taken_error());
    }
    let result = with_transaction_effects(
        state.writer_db(),
        CommitEffects::new(state),
        async |txn, effects| -> Result<_> {
            writer.ensure_in(txn, &[profile.user_id]).await?;
            effects.invalidate_profile_name(&profile.name);
            effects.invalidate_profile_name(new_name);
            // The name actually being replaced is read on the locked row: a
            // concurrent rename may have committed since the caller's snapshot.
            let locked = minecraft_profile_repo::lock_by_id(txn, profile.id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        AsterErrorCode::MinecraftProfileNotFound,
                        format!("minecraft profile '{}'", profile.uuid),
                    )
                })?;
            let now = state.clock().now(&locked)?;
            let locked = locked.into_row();
            if locked.name == new_name {
                return Ok(RenameMinecraftProfileResult {
                    old_name: locked.name.clone(),
                    profile: locked,
                    temporarily_invalidated_token_count: 0,
                });
            }
            effects.invalidate_profile_name(&locked.name);
            // Name-uniqueness is re-checked inside the rename transaction; the
            // unique index backstops a concurrent collision and keeps the
            // friendly name-taken error instead of a raw DB error.
            let existing =
                minecraft_profile_repo::find_by_name(txn, new_name, allow_non_ascii).await?;
            if existing.is_some_and(|existing| existing.id != profile.id) {
                tracing::debug!(
                    profile_id = profile.id,
                    profile_uuid = %profile.uuid,
                    new_name_len = new_name.len(),
                    reason = "name_taken",
                    "minecraft profile rename rejected"
                );
                return Err(profile_name_taken_error());
            }
            let updated = minecraft_profile_repo::update_name_by_id(txn, profile.id, new_name, now)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        AsterErrorCode::MinecraftProfileNotFound,
                        format!("minecraft profile '{}'", profile.uuid),
                    )
                })?;
            let temporarily_invalidated_token_count =
                yggdrasil_session_repo::temporarily_invalidate_for_profile(txn, profile.id, now)
                    .await?;
            Ok(RenameMinecraftProfileResult {
                profile: updated,
                old_name: locked.name,
                temporarily_invalidated_token_count,
            })
        },
    )
    .await;
    match result {
        Ok(result) => Ok(result),
        Err(error) => {
            Err(map_profile_name_conflict(state, error, new_name, Some(profile.id)).await)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ResourceWriter, rename_profile};
    use crate::db::repository::minecraft_profile_repo;
    use aster_yggdrasil_model::types::user::UserRole;

    #[tokio::test]
    async fn rename_reports_the_name_it_actually_replaced() {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        let state = crate::runtime::test_support::setup_state().await;
        let user = crate::runtime::test_support::create_account(
            &state,
            "renamer",
            "renamer@example.test",
            UserRole::User,
        )
        .await;
        let snapshot = minecraft_profile_repo::create(
            state.writer_db(),
            user.id(),
            "33333333333333333333333333333333",
            "NameA",
            now,
        )
        .await
        .unwrap();
        // A concurrent rename commits after the caller read `snapshot`.
        rename_profile(&state, ResourceWriter::Owner, snapshot.clone(), "NameB")
            .await
            .unwrap();

        let renamed = rename_profile(&state, ResourceWriter::Owner, snapshot.clone(), "NameC")
            .await
            .unwrap();
        assert_eq!(renamed.old_name, "NameB");
        assert_eq!(renamed.profile.name, "NameC");

        // Renaming to the current name is a no-op even from a stale snapshot.
        let unchanged = rename_profile(&state, ResourceWriter::Owner, snapshot, "NameC")
            .await
            .unwrap();
        assert_eq!(unchanged.old_name, "NameC");
        assert_eq!(unchanged.temporarily_invalidated_token_count, 0);
    }
}
