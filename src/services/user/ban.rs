//! User capability ban service.
//!
//! Lock order of every ban write: the accounts (target and acting administrator, ascending id,
//! Forge's `lock_for_admin`), then the target's profile row, then the ban row.

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::{account_profile_repo, user_ban_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::{AccountRuntimeState, DatabaseRuntimeState, PermissionRegistryRuntimeState};
use crate::services::user::admin::sign_in_again;
use crate::services::user::admin_actor::{self, AdminAct};
use aster_forge_api::{CursorPage, DateTimeIdCursor, NullablePatch, PageLimit};
use aster_forge_auth::accounts::AdminHeld;
use aster_forge_auth::sessions::{Actor, AdminLock, Recency};
use aster_forge_auth::stage::{NoAccount, Open};
use aster_forge_auth::{AccountId, AuthConnection, AuthTxn};
use aster_forge_db::clock::WaitBound;
use aster_forge_db::transaction::with_transaction;
use aster_yggdrasil_model::entities::{user_ban, user_ban_event};
use aster_yggdrasil_model::types::permission::{PermissionId, PermissionKind, PermissionRegistry};
use aster_yggdrasil_model::types::{
    user::UserBanEventType, user::UserBanScopes, user::UserBanScopesError, user::UserBanStatus,
};

const REASON_MAX_CHARS: usize = 128;
const NOTE_MAX_CHARS: usize = 1000;

#[derive(Debug, Clone)]
/// Payload for creating a user capability ban.
pub struct CreateUserBanInput {
    /// User that will be banned.
    pub target_user_id: i64,
    /// Capability scopes the ban applies to; must be non-empty and must not
    /// overlap any other effective ban on the same user.
    pub scopes: Vec<PermissionId>,
    /// Internal justification recorded in the audit trail (1-128 chars).
    pub reason: String,
    /// Optional reason shown to the affected user.
    pub public_reason: Option<String>,
    /// Optional note visible only to administrators.
    pub admin_note: Option<String>,
    /// Ban start time; defaults to the current time when omitted.
    pub starts_at: Option<DateTime<Utc>>,
    /// Ban expiry time; `None` means the ban never expires.
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default)]
/// Payload for patching an existing ban; omitted fields keep their value.
pub struct UpdateUserBanInput {
    /// Replacement scope set applied wholesale when provided.
    pub scopes: Option<Vec<PermissionId>>,
    /// Replacement internal reason.
    pub reason: Option<String>,
    /// Nullable patch for the user-facing reason.
    pub public_reason: NullablePatch<String>,
    /// Nullable patch for the administrator note.
    pub admin_note: NullablePatch<String>,
    /// Replacement start time.
    pub starts_at: Option<DateTime<Utc>>,
    /// Nullable patch for the expiry time; clearing it makes the ban permanent.
    pub expires_at: NullablePatch<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
/// Filter and pagination parameters for the cursor-paged ban listing.
pub struct ListUserBansInput {
    /// Page size.
    pub limit: PageLimit,
    /// `(created_at, id)` continuation cursor from the previous page.
    pub cursor: Option<(DateTime<Utc>, i64)>,
    /// Restrict the page to bans against this user.
    pub user_id: Option<i64>,
    /// Restrict the page to bans containing this scope (applied in memory).
    pub scope: Option<PermissionId>,
    /// Restrict the page to bans with this stored status.
    pub status: Option<UserBanStatus>,
    /// When true, only bans effective at the current time are returned.
    pub effective_only: bool,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// Serializable view of a ban record for API responses.
pub struct UserBanInfo {
    /// Ban record identifier.
    pub id: i64,
    /// Banned user identifier.
    pub user_id: i64,
    /// Capability scopes the ban covers.
    pub scopes: Vec<PermissionId>,
    /// Status stored on the record (`active` or `revoked`).
    pub status: UserBanStatus,
    /// Stored status folded with the time window, so an unrevoked ban past
    /// its expiry reads as `expired`.
    pub effective_status: UserBanStatus,
    /// Whether the ban currently blocks the user's scopes.
    pub effective: bool,
    /// Internal justification recorded when the ban was created or updated.
    pub reason: String,
    /// Reason surfaced to the affected user, if any.
    pub public_reason: Option<String>,
    /// Administrator-only note, if any.
    pub admin_note: Option<String>,
    /// Administrator who created the ban, when known.
    pub created_by_user_id: Option<i64>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Time the ban takes effect.
    pub starts_at: DateTime<Utc>,
    #[cfg_attr(
        all(debug_assertions, feature = "openapi"),
        schema(value_type = Option<String>)
    )]
    /// Expiry time; `None` marks a permanent ban.
    pub expires_at: Option<DateTime<Utc>>,
    #[cfg_attr(
        all(debug_assertions, feature = "openapi"),
        schema(value_type = Option<String>)
    )]
    /// Time the ban was lifted early, when revoked.
    pub revoked_at: Option<DateTime<Utc>>,
    /// Administrator who revoked the ban, when revoked by a user account.
    pub revoked_by_user_id: Option<i64>,
    /// Note recorded when the ban was revoked.
    pub revoke_note: Option<String>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Record creation time.
    pub created_at: DateTime<Utc>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Record last-update time.
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
/// Serializable audit entry describing one lifecycle transition of a ban.
pub struct UserBanEventInfo {
    /// Event record identifier.
    pub id: i64,
    /// Ban the event belongs to.
    pub ban_id: i64,
    /// Administrator who performed the transition, when known.
    pub actor_user_id: Option<i64>,
    /// Transition kind (`created`, `updated` or `revoked`).
    pub event_type: UserBanEventType,
    /// Status before the transition; `None` on creation.
    pub previous_status: Option<UserBanStatus>,
    /// Status after the transition.
    pub next_status: Option<UserBanStatus>,
    /// Scope set before the transition; `None` on creation.
    pub previous_scopes: Option<Vec<PermissionId>>,
    /// Scope set after the transition.
    pub next_scopes: Option<Vec<PermissionId>>,
    #[cfg_attr(
        all(debug_assertions, feature = "openapi"),
        schema(value_type = Option<String>)
    )]
    /// Expiry time before the transition.
    pub previous_expires_at: Option<DateTime<Utc>>,
    #[cfg_attr(
        all(debug_assertions, feature = "openapi"),
        schema(value_type = Option<String>)
    )]
    /// Expiry time after the transition.
    pub next_expires_at: Option<DateTime<Utc>>,
    /// Free-form note recorded with the transition.
    pub note: Option<String>,
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    /// Time the transition was recorded.
    pub created_at: DateTime<Utc>,
}

/// Guard rejecting the request with a 403 when the user carries an effective
/// ban covering the given capability scope.
pub async fn ensure_user_not_banned<S>(state: &S, user_id: i64, scope: PermissionId) -> Result<()>
where
    S: DatabaseRuntimeState + crate::runtime::MetricsRuntimeState,
{
    if let Some(ban) = active_user_ban_for_scope(state, user_id, &scope).await? {
        tracing::debug!(
            user_id,
            ban_id = ban.id,
            scope = scope.as_str(),
            "user capability rejected by active ban"
        );
        state.metrics().record_ban_rejection(scope.as_str());
        return Err(AsterError::auth_forbidden_code(
            AsterErrorCode::UserBanForbidden,
            format!("user is banned from {}", scope.as_str()),
        ));
    }
    Ok(())
}

/// Returns whether the user currently has an effective ban on the scope,
/// without raising an error.
pub async fn is_user_banned<S>(state: &S, user_id: i64, scope: PermissionId) -> Result<bool>
where
    S: DatabaseRuntimeState,
{
    Ok(active_user_ban_for_scope(state, user_id, &scope)
        .await?
        .is_some())
}

/// Returns the ban record currently effective on the scope, if any; a record
/// is effective while it is active, unrevoked, started and not expired.
/// Reads the writer handle: this is an authorization decision on the latest
/// committed state.
pub async fn active_user_ban_for_scope<S>(
    state: &S,
    user_id: i64,
    scope: &PermissionId,
) -> Result<Option<user_ban::Model>>
where
    S: DatabaseRuntimeState,
{
    // No lock: a plain read that waits for no row lock.
    let now = state.clock().now_unlocked(WaitBound::NoLock)?;
    user_ban_repo::find_effective_for_scope(state.writer_db(), user_id, scope, now).await
}

/// Lists every ban currently effective for the user, each carrying its
/// folded effective status.
pub async fn active_user_bans<S>(state: &S, user_id: i64) -> Result<Vec<UserBanInfo>>
where
    S: DatabaseRuntimeState,
{
    // No lock: a plain read that waits for no row lock.
    let now = state.clock().now_unlocked(WaitBound::NoLock)?;
    let bans = user_ban_repo::list_effective_for_user(state.reader_db(), user_id, now).await?;
    Ok(bans.iter().map(|ban| ban_info_at(ban, now)).collect())
}

/// Returns a cursor-paged listing of bans with optional user, status and
/// scope filtering; scope filtering happens in memory, so the reported total
/// reflects the filtered page only.
pub async fn list_user_bans<S>(
    state: &S,
    input: ListUserBansInput,
) -> Result<CursorPage<UserBanInfo, DateTimeIdCursor>>
where
    S: DatabaseRuntimeState,
{
    let scope_filter = input.scope.as_ref();
    // No lock: a plain read that waits for no row lock.
    let now = state.clock().now_unlocked(WaitBound::NoLock)?;
    let page = user_ban_repo::list_cursor(
        state.reader_db(),
        input.limit,
        user_ban_repo::UserBanListFilter {
            user_id: input.user_id,
            status: input.status,
            effective_only: input.effective_only,
        },
        input.cursor,
        now,
    )
    .await?;
    let items = page
        .items
        .iter()
        .map(|ban| ban_info_at(ban, now))
        .filter(|ban| scope_filter.is_none_or(|scope| ban.scopes.contains(scope)))
        .collect::<Vec<_>>();
    let total = if scope_filter.is_some() {
        aster_forge_utils::numbers::usize_to_u64(items.len(), "filtered user ban total")?
    } else {
        page.total
    };
    Ok(CursorPage::new(items, total, page.limit, page.next_cursor))
}

/// Loads a single ban by id, mapped to its API view.
pub async fn get_user_ban<S>(state: &S, ban_id: i64) -> Result<UserBanInfo>
where
    S: DatabaseRuntimeState,
{
    let ban = user_ban(state.reader_db(), ban_id).await?;
    Ok(ban_info_at(
        &ban,
        // No lock: the reading only dates the response.
        state.clock().now_unlocked(WaitBound::NoLock)?,
    ))
}

/// Creates a ban for the target user after validating the target exists, the
/// time range is ordered, the texts fit their limits and no other effective
/// ban overlaps the requested scopes; records a `Created` event inside the
/// same transaction.
pub async fn create_user_ban<S>(
    state: &S,
    actor: Actor<'_>,
    input: CreateUserBanInput,
) -> Result<UserBanInfo>
where
    S: AccountRuntimeState + DatabaseRuntimeState + PermissionRegistryRuntimeState,
{
    if let Some(starts_at) = input.starts_at {
        validate_time_range(starts_at, input.expires_at)?;
    }
    let reason = normalize_required_text(
        input.reason,
        REASON_MAX_CHARS,
        AsterErrorCode::UserBanReasonInvalid,
        "ban reason",
    )?;
    let public_reason = normalize_optional_text(
        input.public_reason,
        NOTE_MAX_CHARS,
        AsterErrorCode::UserBanReasonInvalid,
        "public ban reason",
    )?;
    let admin_note = normalize_optional_text(
        input.admin_note,
        NOTE_MAX_CHARS,
        AsterErrorCode::UserBanReasonInvalid,
        "ban admin note",
    )?;

    let actor_user_id = acting_user_id(&actor);
    let ban = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<user_ban::Model> {
            // Only a live account can be banned (47's product rule): an unknown id, a deleted
            // account and a purged one are all not found.
            let held = match state
                .accounts()
                .accounts()
                .lock_for_admin(
                    auth,
                    &actor,
                    AccountId::new(input.target_user_id),
                    Recency::Any,
                )
                .await?
            {
                AdminLock::Held(held) => held,
                AdminLock::SignInAgain => return Err(sign_in_again()),
                AdminLock::NotFound => {
                    return Err(AsterError::record_not_found_code(
                        AsterErrorCode::UserNotFound,
                        format!("user #{}", input.target_user_id),
                    ));
                }
            };
            let txn = &held.auth().transaction();
            // The target's locked profile row serializes two bans covering the same scope, so they
            // cannot both pass the duplicate-scope check. A live account always has the row: a
            // missing one is an inconsistent database.
            let target = locked_profile(txn, input.target_user_id).await?;
            // Bans don't go through Forge's administration: the same rule is asked here.
            admin_actor::ensure_in(
                txn,
                &actor,
                AdminAct::Manage {
                    target: target.role,
                },
            )
            .await?;
            let now = state.clock().now(&target)?;
            // A ban without a start starts at the reading under the target's lock.
            let starts_at = input.starts_at.unwrap_or(now);
            validate_time_range(starts_at, input.expires_at)?;
            let scopes = normalize_scopes(state.permission_registry(), input.scopes)?;
            reject_duplicate_effective_scopes(
                txn,
                input.target_user_id,
                scopes.as_slice(),
                None,
                now,
            )
            .await?;
            let ban = user_ban_repo::create(
                txn,
                user_ban_repo::CreateUserBan {
                    user_id: input.target_user_id,
                    scopes: UserBanScopes::new(scopes.clone()).map_err(scope_error)?,
                    reason,
                    public_reason,
                    admin_note,
                    created_by_user_id: actor_user_id,
                    starts_at,
                    expires_at: input.expires_at,
                },
                now,
            )
            .await?;
            user_ban_repo::create_event(
                txn,
                user_ban_repo::CreateUserBanEvent {
                    ban_id: ban.id,
                    actor_user_id,
                    event_type: UserBanEventType::Created,
                    previous_status: None,
                    next_status: Some(ban.status),
                    previous_scopes: None,
                    next_scopes: Some(ban.scopes.clone()),
                    previous_expires_at: None,
                    next_expires_at: ban.expires_at,
                    note: Some(ban.reason.clone()),
                },
                now,
            )
            .await
            .map(|_| ban)
        },
    )
    .await?;

    let info = ban_info_at(
        &ban,
        // No lock: the reading only dates the response.
        state.clock().now_unlocked(WaitBound::NoLock)?,
    );
    tracing::debug!(
        ban_id = info.id,
        user_id = info.user_id,
        actor_user_id,
        "user ban created"
    );
    Ok(info)
}

/// Patches an existing ban while it is still effective, replacing scopes
/// wholesale and applying nullable patches to the optional texts and expiry;
/// records an `Updated` event with the previous and next state.
pub async fn update_user_ban<S>(
    state: &S,
    actor: Actor<'_>,
    ban_id: i64,
    input: UpdateUserBanInput,
) -> Result<UserBanInfo>
where
    S: AccountRuntimeState + DatabaseRuntimeState + PermissionRegistryRuntimeState,
{
    // The ban names the account to lock; its owner never changes.
    let target_user_id = user_ban(state.writer_db(), ban_id).await?.user_id;
    let actor_user_id = acting_user_id(&actor);
    let updated = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<user_ban::Model> {
            let held = lock_ban_owner(state, auth, &actor, target_user_id, ban_id).await?;
            let txn = &held.auth().transaction();
            let owner = locked_profile(txn, target_user_id).await?;
            admin_actor::ensure_in(txn, &actor, AdminAct::Manage { target: owner.role }).await?;
            let ban = user_ban_repo::find_by_id_locked(txn, ban_id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        AsterErrorCode::UserBanNotFound,
                        format!("user ban {ban_id}"),
                    )
                })?;
            let now = state.clock().now(&ban)?;
            let ban = ban.into_row();
            if !is_effective(&ban, now) {
                return Err(AsterError::validation_error_code(
                    AsterErrorCode::UserBanNotActive,
                    "only active user bans can be updated",
                ));
            }

            let previous_scopes = ban_scopes(&ban)?;
            let next_scopes = match input.scopes {
                Some(scopes) => normalize_scopes(state.permission_registry(), scopes)?,
                None => previous_scopes.clone(),
            };
            let next_starts_at = input.starts_at.unwrap_or(ban.starts_at);
            let next_expires_at = match input.expires_at {
                NullablePatch::Null => None,
                NullablePatch::Value(value) => Some(value),
                NullablePatch::Absent => ban.expires_at,
            };
            validate_time_range(next_starts_at, next_expires_at)?;
            if next_scopes != previous_scopes {
                reject_duplicate_effective_scopes(
                    txn,
                    ban.user_id,
                    next_scopes.as_slice(),
                    Some(ban.id),
                    now,
                )
                .await?;
            }

            let reason = input
                .reason
                .map(|value| {
                    normalize_required_text(
                        value,
                        REASON_MAX_CHARS,
                        AsterErrorCode::UserBanReasonInvalid,
                        "ban reason",
                    )
                })
                .transpose()?;
            let public_reason = normalize_nullable_text_patch(
                input.public_reason,
                NOTE_MAX_CHARS,
                AsterErrorCode::UserBanReasonInvalid,
                "public ban reason",
            )?;
            let admin_note = normalize_nullable_text_patch(
                input.admin_note,
                NOTE_MAX_CHARS,
                AsterErrorCode::UserBanReasonInvalid,
                "ban admin note",
            )?;

            let previous_status = ban.status;
            let previous_expires_at = ban.expires_at;
            let next_scopes_value = UserBanScopes::new(next_scopes.clone()).map_err(scope_error)?;
            let updated = user_ban_repo::update(
                txn,
                ban,
                user_ban_repo::UpdateUserBan {
                    scopes: (next_scopes != previous_scopes).then_some(next_scopes_value),
                    reason,
                    public_reason,
                    admin_note,
                    starts_at: input.starts_at,
                    expires_at: (next_expires_at != previous_expires_at).then_some(next_expires_at),
                },
                now,
            )
            .await?
            .ok_or_else(|| {
                AsterError::validation_error_code(
                    AsterErrorCode::UserBanNotActive,
                    "user ban was concurrently revoked or is no longer active",
                )
            })?;
            user_ban_repo::create_event(
                txn,
                user_ban_repo::CreateUserBanEvent {
                    ban_id: updated.id,
                    actor_user_id,
                    event_type: UserBanEventType::Updated,
                    previous_status: Some(previous_status),
                    next_status: Some(updated.status),
                    previous_scopes: Some(
                        UserBanScopes::new(previous_scopes).map_err(scope_error)?,
                    ),
                    next_scopes: Some(updated.scopes.clone()),
                    previous_expires_at,
                    next_expires_at: updated.expires_at,
                    note: updated.admin_note.clone(),
                },
                now,
            )
            .await?;
            // Interval re-validation on the **post-write** row: the effective
            // window can race with a concurrent patch of the other timestamp
            // field, and the stale-snapshot validation above cannot see that.
            // A violation fails the transaction, rolling the patch back.
            if updated
                .expires_at
                .is_some_and(|expires| expires <= updated.starts_at)
            {
                return Err(AsterError::validation_error_code(
                    AsterErrorCode::UserBanDurationInvalid,
                    "ban expiry must be after its start",
                ));
            }
            Ok(updated)
        },
    )
    .await?;
    let info = ban_info_at(
        &updated,
        // No lock: the reading only dates the response.
        state.clock().now_unlocked(WaitBound::NoLock)?,
    );
    tracing::debug!(
        ban_id = info.id,
        user_id = info.user_id,
        actor_user_id,
        "user ban updated"
    );
    Ok(info)
}

/// Lifts a still-effective ban early, stamping the revocation time, actor
/// and optional note; records a `Revoked` event in the same transaction.
pub async fn revoke_user_ban<S>(
    state: &S,
    actor: Actor<'_>,
    ban_id: i64,
    revoke_note: Option<String>,
) -> Result<UserBanInfo>
where
    S: AccountRuntimeState + DatabaseRuntimeState,
{
    let revoke_note = normalize_optional_text(
        revoke_note,
        NOTE_MAX_CHARS,
        AsterErrorCode::UserBanReasonInvalid,
        "ban revoke note",
    )?;
    // The ban names the account to lock; its owner never changes.
    let target_user_id = user_ban(state.writer_db(), ban_id).await?.user_id;
    let actor_user_id = acting_user_id(&actor);
    let updated = with_transaction(
        &AuthConnection::new(state.writer_db()),
        async |auth| -> Result<user_ban::Model> {
            // Update and revoke serialize on the same rows in the same order, so a patch racing a
            // revoke either completes before it or sees the revoked row.
            let held = lock_ban_owner(state, auth, &actor, target_user_id, ban_id).await?;
            let txn = &held.auth().transaction();
            let owner = locked_profile(txn, target_user_id).await?;
            admin_actor::ensure_in(txn, &actor, AdminAct::Manage { target: owner.role }).await?;
            let ban = user_ban_repo::find_by_id_locked(txn, ban_id)
                .await?
                .ok_or_else(|| {
                    AsterError::record_not_found_code(
                        AsterErrorCode::UserBanNotFound,
                        format!("user ban {ban_id}"),
                    )
                })?;
            let now = state.clock().now(&ban)?;
            let ban = ban.into_row();
            if !is_effective(&ban, now) {
                return Err(AsterError::validation_error_code(
                    AsterErrorCode::UserBanNotActive,
                    "only active user bans can be revoked",
                ));
            }
            let previous_status = ban.status;
            let previous_scopes = ban_scopes(&ban)?;
            let previous_expires_at = ban.expires_at;
            let updated = user_ban_repo::revoke(txn, ban, actor_user_id, revoke_note.clone(), now)
                .await?
                .ok_or_else(|| {
                    AsterError::validation_error_code(
                        AsterErrorCode::UserBanNotActive,
                        "user ban was concurrently revoked or is no longer active",
                    )
                })?;
            user_ban_repo::create_event(
                txn,
                user_ban_repo::CreateUserBanEvent {
                    ban_id: updated.id,
                    actor_user_id,
                    event_type: UserBanEventType::Revoked,
                    previous_status: Some(previous_status),
                    next_status: Some(updated.status),
                    previous_scopes: Some(
                        UserBanScopes::new(previous_scopes).map_err(scope_error)?,
                    ),
                    next_scopes: Some(updated.scopes.clone()),
                    previous_expires_at,
                    next_expires_at: updated.expires_at,
                    note: revoke_note,
                },
                now,
            )
            .await?;
            Ok(updated)
        },
    )
    .await?;
    let info = ban_info_at(
        &updated,
        // No lock: the reading only dates the response.
        state.clock().now_unlocked(WaitBound::NoLock)?,
    );
    tracing::debug!(
        ban_id = info.id,
        user_id = info.user_id,
        actor_user_id,
        "user ban revoked"
    );
    Ok(info)
}

/// Lists the audit trail of lifecycle events recorded for a ban, ordered by
/// the repository; errors when the ban itself does not exist.
pub async fn list_user_ban_events<S>(state: &S, ban_id: i64) -> Result<Vec<UserBanEventInfo>>
where
    S: DatabaseRuntimeState,
{
    user_ban(state.reader_db(), ban_id).await?;
    let events = user_ban_repo::list_events(state.reader_db(), ban_id).await?;
    tracing::debug!(ban_id, returned = events.len(), "user ban events listed");
    Ok(events.iter().map(event_info).collect())
}

/// Loads one ban row on the given connection. Callers pass `writer_db()` /
/// a transaction when the read feeds a write decision, `reader_db()` for
/// display-only listings.
/// The account id of the administrator `actor` acts as; `None` for the command line.
fn acting_user_id(actor: &Actor<'_>) -> Option<i64> {
    match actor {
        Actor::Session(proof) => Some(proof.account().get()),
        Actor::Offline => None,
    }
}

/// Locks the account owning ban `ban_id` and the acting administrator (Forge's administrative
/// lock). An owner that is no longer live has no ban to act on: its purge deletes its bans with
/// its profile row (`ON DELETE CASCADE`), and a deleted account counts as gone.
async fn lock_ban_owner<'t, S: AccountRuntimeState>(
    state: &S,
    auth: AuthTxn<'t, Open, NoAccount>,
    actor: &Actor<'_>,
    owner: i64,
    ban_id: i64,
) -> Result<AdminHeld<'t>> {
    match state
        .accounts()
        .accounts()
        .lock_for_admin(auth, actor, AccountId::new(owner), Recency::Any)
        .await?
    {
        AdminLock::Held(held) => Ok(held),
        AdminLock::SignInAgain => Err(sign_in_again()),
        AdminLock::NotFound => Err(AsterError::record_not_found_code(
            AsterErrorCode::UserBanNotFound,
            format!("user ban {ban_id}"),
        )),
    }
}

/// Locks the profile row of `user_id`, whose account Forge holds live: a live account always has
/// the row, so a missing one is an inconsistent database.
async fn locked_profile<C: aster_forge_db::transaction::InTransaction>(
    txn: &C,
    user_id: i64,
) -> Result<aster_forge_db::lock::Locked<'_, aster_yggdrasil_model::entities::account_profile::Model>>
{
    account_profile_repo::lock_by_id(txn, user_id)
        .await?
        .ok_or_else(|| {
            tracing::error!(user_id, "live account has no account_profiles row");
            AsterError::internal_error(format!(
                "live account #{user_id} has no account_profiles row"
            ))
        })
}

async fn user_ban<C: sea_orm::ConnectionTrait>(db: &C, ban_id: i64) -> Result<user_ban::Model> {
    if ban_id <= 0 {
        return Err(AsterError::record_not_found_code(
            AsterErrorCode::UserBanNotFound,
            "invalid user ban id",
        ));
    }
    user_ban_repo::find_by_id(db, ban_id).await?.ok_or_else(|| {
        AsterError::record_not_found_code(
            AsterErrorCode::UserBanNotFound,
            format!("user ban '{ban_id}'"),
        )
    })
}

/// Rejects when any scope is already covered by a different effective ban.
/// Takes a connection so callers run it on the writer inside the insert /
/// update transaction — the check is a write-decision input, and a read
/// outside that transaction would let two concurrent bans on the same scope
/// both pass.
async fn reject_duplicate_effective_scopes<C: sea_orm::ConnectionTrait>(
    db: &C,
    user_id: i64,
    scopes: &[PermissionId],
    excluding_ban_id: Option<i64>,
    now: DateTime<Utc>,
) -> Result<()> {
    for scope in scopes {
        if user_ban_repo::find_effective_for_scope(db, user_id, scope, now)
            .await?
            .is_some_and(|ban| Some(ban.id) != excluding_ban_id)
        {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::UserBanAlreadyActive,
                "an active user ban already exists for one of these scopes",
            ));
        }
    }
    Ok(())
}

fn ban_info_at(ban: &user_ban::Model, now: DateTime<Utc>) -> UserBanInfo {
    let effective = is_effective(ban, now);
    let effective_status = if ban.status == UserBanStatus::Active && !effective {
        UserBanStatus::Expired
    } else {
        ban.status
    };
    UserBanInfo {
        id: ban.id,
        user_id: ban.user_id,
        scopes: ban_scopes(ban).unwrap_or_else(|_| Vec::new()),
        status: ban.status,
        effective_status,
        effective,
        reason: ban.reason.clone(),
        public_reason: ban.public_reason.clone(),
        admin_note: ban.admin_note.clone(),
        created_by_user_id: ban.created_by_user_id,
        starts_at: ban.starts_at,
        expires_at: ban.expires_at,
        revoked_at: ban.revoked_at,
        revoked_by_user_id: ban.revoked_by_user_id,
        revoke_note: ban.revoke_note.clone(),
        created_at: ban.created_at,
        updated_at: ban.updated_at,
    }
}

fn event_info(event: &user_ban_event::Model) -> UserBanEventInfo {
    UserBanEventInfo {
        id: event.id,
        ban_id: event.ban_id,
        actor_user_id: event.actor_user_id,
        event_type: event.event_type,
        previous_status: event.previous_status,
        next_status: event.next_status,
        previous_scopes: event
            .previous_scopes
            .as_ref()
            .and_then(|scopes| scopes.as_vec().ok()),
        next_scopes: event
            .next_scopes
            .as_ref()
            .and_then(|scopes| scopes.as_vec().ok()),
        previous_expires_at: event.previous_expires_at,
        next_expires_at: event.next_expires_at,
        note: event.note.clone(),
        created_at: event.created_at,
    }
}

fn normalize_scopes(
    registry: &PermissionRegistry,
    scopes: Vec<PermissionId>,
) -> Result<Vec<PermissionId>> {
    validate_capability_permissions(registry, &scopes)?;
    UserBanScopes::new(scopes)
        .and_then(|scopes| scopes.as_vec())
        .map_err(scope_error)
}

/// Rejects the ban unless every identifier is registered and names a player
/// capability; admin-panel areas cannot be banned.
fn validate_capability_permissions(
    registry: &PermissionRegistry,
    scopes: &[PermissionId],
) -> Result<()> {
    for scope in scopes {
        let Some(descriptor) = registry.get(scope) else {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::PermissionNotRegistered,
                format!("capability '{scope}' is not registered"),
            ));
        };
        if descriptor.kind != PermissionKind::Capability {
            return Err(AsterError::validation_error_code(
                AsterErrorCode::PermissionNotRegistered,
                format!("capability '{scope}' is not a player capability"),
            ));
        }
    }
    Ok(())
}

fn ban_scopes(ban: &user_ban::Model) -> Result<Vec<PermissionId>> {
    ban.scopes.as_vec().map_err(scope_error)
}

fn scope_error(error: UserBanScopesError) -> AsterError {
    match error {
        UserBanScopesError::Empty => AsterError::validation_error_code(
            AsterErrorCode::UserBanReasonInvalid,
            "ban scopes must not be empty",
        ),
        UserBanScopesError::Invalid => AsterError::validation_error_code(
            AsterErrorCode::UserBanReasonInvalid,
            "ban scopes are invalid",
        ),
    }
}

fn is_effective(ban: &user_ban::Model, now: DateTime<Utc>) -> bool {
    ban.status.is_active()
        && ban.revoked_at.is_none()
        && ban.starts_at <= now
        && ban.expires_at.is_none_or(|expires_at| expires_at > now)
}

fn validate_time_range(starts_at: DateTime<Utc>, expires_at: Option<DateTime<Utc>>) -> Result<()> {
    if let Some(expires_at) = expires_at
        && expires_at <= starts_at
    {
        return Err(AsterError::validation_error_code(
            AsterErrorCode::UserBanDurationInvalid,
            "ban expires_at must be later than starts_at",
        ));
    }
    Ok(())
}

fn normalize_required_text(
    value: String,
    max_chars: usize,
    code: AsterErrorCode,
    label: &str,
) -> Result<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max_chars {
        return Err(AsterError::validation_error_code(
            code,
            format!("{label} must be 1-{max_chars} characters"),
        ));
    }
    Ok(value.to_string())
}

fn normalize_optional_text(
    value: Option<String>,
    max_chars: usize,
    code: AsterErrorCode,
    label: &str,
) -> Result<Option<String>> {
    match value {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() {
                return Ok(None);
            }
            if value.chars().count() > max_chars {
                return Err(AsterError::validation_error_code(
                    code,
                    format!("{label} must not exceed {max_chars} characters"),
                ));
            }
            Ok(Some(value.to_string()))
        }
        None => Ok(None),
    }
}

fn normalize_nullable_text_patch(
    value: NullablePatch<String>,
    max_chars: usize,
    code: AsterErrorCode,
    label: &str,
) -> Result<Option<Option<String>>> {
    match value {
        NullablePatch::Null => Ok(Some(None)),
        NullablePatch::Value(value) => {
            normalize_optional_text(Some(value), max_chars, code, label).map(Some)
        }
        NullablePatch::Absent => Ok(None),
    }
}

#[cfg(test)]
mod tests;
