//! Repository helpers for passkey credentials.

use crate::errors::{AsterError, Result};

use aster_forge_api::{CursorPage, DateTimeIdCursor, PageLimit, SortOrder};
use aster_forge_db::sort::{after_value, order_by_column_with_id};
use aster_forge_db::{DatabaseErrorKind, database_error_kind};
use aster_yggdrasil_model::entities::passkey::{self, Entity as Passkey};
use aster_yggdrasil_model::types::passkey::StoredPasskeyCredential;
use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, ConnectionTrait, DatabaseConnection, DbErr,
    EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, sea_query::Expr,
};

/// A passkey to register, as [`create`] stores it: `created_at` and `updated_at` are `now`,
/// `last_used_at` starts unset.
pub struct NewPasskey {
    /// The account the passkey authenticates.
    pub user_id: i64,
    /// The WebAuthn credential id, storage-encoded; unique across the table.
    pub credential_id: String,
    /// The credential's user handle, as the authenticator names its user.
    pub user_handle: String,
    /// The serialized WebAuthn credential (public key, counter, backup state).
    pub credential: StoredPasskeyCredential,
    /// The passkey's user-chosen label.
    pub name: String,
    /// The transports the authenticator reported at registration, JSON-encoded as the row
    /// stores them.
    pub transports: Option<String>,
    /// Whether the authenticator allowed the credential to be backed up.
    pub backup_eligible: bool,
    /// Whether the credential was backed up at registration.
    pub backed_up: bool,
    /// The signature counter at registration.
    pub sign_count: i64,
    /// When the registration committed (also `updated_at`).
    pub now: chrono::DateTime<chrono::Utc>,
}

/// Registers `new` as a passkey. A concurrent registration of the same credential id is a
/// validation error, as the caller's own duplicate check is.
pub async fn create<C: ConnectionTrait>(db: &C, new: NewPasskey) -> Result<passkey::Model> {
    let model = passkey::ActiveModel {
        user_id: Set(new.user_id),
        credential_id: Set(new.credential_id),
        user_handle: Set(new.user_handle),
        credential: Set(new.credential),
        name: Set(new.name),
        transports: Set(new.transports),
        backup_eligible: Set(new.backup_eligible),
        backed_up: Set(new.backed_up),
        sign_count: Set(new.sign_count),
        created_at: Set(new.now),
        updated_at: Set(new.now),
        last_used_at: Set(None),
        ..Default::default()
    };
    model.insert(db).await.map_err(map_unique_passkey_err)
}

/// Maps the credential id's unique constraint to the validation error the registration
/// answers a duplicate with; everything else passes through.
fn map_unique_passkey_err(err: DbErr) -> AsterError {
    if database_error_kind(&err) == Some(DatabaseErrorKind::UniqueConstraint) {
        return AsterError::validation_error("passkey credential already exists");
    }
    AsterError::from(err)
}

/// Lists all passkeys registered by a user, most recently used first, then newest created.
pub async fn list_for_user(db: &DatabaseConnection, user_id: i64) -> Result<Vec<passkey::Model>> {
    Passkey::find()
        .filter(passkey::Column::UserId.eq(user_id))
        .order_by_desc(passkey::Column::LastUsedAt)
        .order_by_desc(passkey::Column::CreatedAt)
        .all(db)
        .await
        .map_err(AsterError::from)
}

/// Whether the user holds at least one passkey: the reverify prompt's hint, read without a lock
/// (the passkey assertion itself is the authority).
pub async fn exists_for_user(db: &DatabaseConnection, user_id: i64) -> Result<bool> {
    Passkey::find()
        .filter(passkey::Column::UserId.eq(user_id))
        .one(db)
        .await
        .map(|row| row.is_some())
        .map_err(AsterError::from)
}

/// Paginates a user's passkeys using a keyset cursor over `(created_at, id)`, newest first.
///
/// `limit` is the page size; `after` is the cursor of the last item of the previous page.
/// The returned [`CursorPage`] carries the user's total passkey count and the next page's cursor,
/// which is absent on the last page.
pub async fn list_for_user_cursor(
    db: &DatabaseConnection,
    user_id: i64,
    limit: PageLimit,
    after: Option<(chrono::DateTime<Utc>, i64)>,
) -> Result<CursorPage<passkey::Model, DateTimeIdCursor>> {
    let mut query = Passkey::find().filter(passkey::Column::UserId.eq(user_id));
    let total = query.clone().count(db).await.map_err(AsterError::from)?;
    if let Some((created_at, id)) = after {
        query = query.filter(after_value(
            passkey::Column::CreatedAt,
            passkey::Column::Id,
            created_at,
            id,
            SortOrder::Desc,
        ));
    }
    let items = order_by_column_with_id(
        query,
        passkey::Column::CreatedAt,
        SortOrder::Desc,
        passkey::Column::Id,
    )
    .limit(limit.overfetch())
    .all(db)
    .await
    .map_err(AsterError::from)?;
    Ok(CursorPage::from_overfetch(items, total, limit, |last| {
        DateTimeIdCursor {
            value: last.created_at,
            id: last.id,
        }
    }))
}

/// Loads a passkey by id; `None` once it was removed.
pub async fn find_by_id<C: ConnectionTrait>(db: &C, id: i64) -> Result<Option<passkey::Model>> {
    Passkey::find_by_id(id)
        .one(db)
        .await
        .map_err(AsterError::from)
}

/// Loads a passkey by id, scoped to its owner.
///
/// Returns `None` when the passkey does not exist or belongs to a different user.
pub async fn find_by_id_for_user<C: ConnectionTrait>(
    db: &C,
    id: i64,
    user_id: i64,
) -> Result<Option<passkey::Model>> {
    Passkey::find()
        .filter(passkey::Column::Id.eq(id))
        .filter(passkey::Column::UserId.eq(user_id))
        .one(db)
        .await
        .map_err(AsterError::from)
}

/// Loads a passkey by its WebAuthn credential id during authentication.
///
/// Returns `None` when no credential with that id is registered.
pub async fn find_by_credential_id<C: ConnectionTrait>(
    db: &C,
    credential_id: &str,
) -> Result<Option<passkey::Model>> {
    Passkey::find()
        .filter(passkey::Column::CredentialId.eq(credential_id))
        .one(db)
        .await
        .map_err(AsterError::from)
}

/// Loads a passkey matching both the WebAuthn user handle and credential id.
///
/// Returns `None` on any mismatch; used to detect credentials registered to a different
/// account than the one being asserted.
pub async fn find_by_user_handle_and_credential_id(
    db: &DatabaseConnection,
    user_handle: &str,
    credential_id: &str,
) -> Result<Option<passkey::Model>> {
    Passkey::find()
        .filter(passkey::Column::UserHandle.eq(user_handle))
        .filter(passkey::Column::CredentialId.eq(credential_id))
        .one(db)
        .await
        .map_err(AsterError::from)
}

/// Reports whether any passkey is registered under the WebAuthn user handle.
pub async fn user_handle_exists(db: &DatabaseConnection, user_handle: &str) -> Result<bool> {
    let found = Passkey::find()
        .select_only()
        .column(passkey::Column::Id)
        .filter(passkey::Column::UserHandle.eq(user_handle))
        .into_tuple::<i64>()
        .one(db)
        .await
        .map_err(AsterError::from)?;
    Ok(found.is_some())
}

/// Renames a passkey owned by `user_id`, stamping `updated_at`.
///
/// Returns `false` when the passkey does not exist or belongs to a different user.
pub async fn update_name_for_user(
    db: &DatabaseConnection,
    id: i64,
    user_id: i64,
    name: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row by its unique key; nothing to order against another multi-row writer (AsterForge #543)"
    )]
    let result = Passkey::update_many()
        .col_expr(passkey::Column::Name, Expr::value(name.to_string()))
        .col_expr(passkey::Column::UpdatedAt, Expr::value(now))
        .filter(passkey::Column::Id.eq(id))
        .filter(passkey::Column::UserId.eq(user_id))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Persists the authenticator state observed after a successful WebAuthn assertion.
///
/// Stores the returned credential bytes, backup flags, and monotonic sign count, and stamps
/// `last_used_at`. Rejects a negative sign count as a validation error. Returns `false` when
/// the passkey row no longer exists.
pub async fn update_credential_after_auth(
    db: &DatabaseConnection,
    id: i64,
    credential: StoredPasskeyCredential,
    backup_eligible: bool,
    backed_up: bool,
    sign_count: i64,
    last_used_at: chrono::DateTime<Utc>,
) -> Result<bool> {
    if sign_count < 0 {
        return Err(AsterError::validation_error(
            "passkey sign count cannot be negative",
        ));
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "a single row by its unique key; nothing to order against another multi-row writer (AsterForge #543)"
    )]
    let result = Passkey::update_many()
        .col_expr(passkey::Column::Credential, Expr::value(credential))
        .col_expr(
            passkey::Column::BackupEligible,
            Expr::value(backup_eligible),
        )
        .col_expr(passkey::Column::BackedUp, Expr::value(backed_up))
        .col_expr(passkey::Column::SignCount, Expr::value(sign_count))
        .col_expr(passkey::Column::LastUsedAt, Expr::value(Some(last_used_at)))
        .col_expr(passkey::Column::UpdatedAt, Expr::value(last_used_at))
        .filter(passkey::Column::Id.eq(id))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Stamps `last_used_at` on a passkey without touching credential state.
///
/// Returns `false` when the passkey row no longer exists.
pub async fn touch_last_used(
    db: &DatabaseConnection,
    id: i64,
    last_used_at: chrono::DateTime<Utc>,
) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row by its unique key; nothing to order against another multi-row writer (AsterForge #543)"
    )]
    let result = Passkey::update_many()
        .col_expr(passkey::Column::LastUsedAt, Expr::value(Some(last_used_at)))
        .col_expr(passkey::Column::UpdatedAt, Expr::value(last_used_at))
        .filter(passkey::Column::Id.eq(id))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Deletes a passkey owned by `user_id`.
///
/// Returns `false` when the passkey does not exist or belongs to a different user.
pub async fn delete_for_user(db: &DatabaseConnection, id: i64, user_id: i64) -> Result<bool> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row by its unique key; nothing to order against another multi-row writer (AsterForge #543)"
    )]
    let result = Passkey::delete_many()
        .filter(passkey::Column::Id.eq(id))
        .filter(passkey::Column::UserId.eq(user_id))
        .exec(db)
        .await
        .map_err(AsterError::from)?;
    Ok(result.rows_affected == 1)
}

/// Deletes every passkey of `user_id`, in the account's transaction (after Forge's lock of the
/// account): a reset of an unproven account removes what signs in without a password. Returns
/// how many were deleted.
pub async fn delete_all_for_user_in<T: aster_forge_db::transaction::InTransaction>(
    txn: &T,
    user_id: i64,
) -> Result<u64> {
    // One statement per key in key order (AsterForge #543): the Forge account's lock is held,
    // so the rows cannot move between the key read and the deletes.
    let deleted = aster_forge_db::lock::KeyOrdered::rows(
        Passkey::find().filter(passkey::Column::UserId.eq(user_id)),
    )
    .delete(txn)
    .await
    .map_err(AsterError::from)?;
    Ok(deleted)
}
