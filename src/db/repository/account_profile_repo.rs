//! Repository of `account_profiles`, Yggdrasil's one per-account table: the role, display name
//! and avatar of an account whose identity, address and password Forge's account table holds.
//!
//! Every row is keyed by the account's id (`aster_forge_auth::AccountId`). Rows are written in
//! the transaction that creates the account (registration, setup, an administrator's creation,
//! an external provider's `account_created_in`), after Forge's lock, never before it.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_db::lock::{LockedOne, LockingSelect};
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::entities::account_profile::{self, Entity as AccountProfile};
use aster_yggdrasil_model::types::user::{AvatarSource, UserRole};
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set,
};
use std::collections::HashMap;

/// Loads one account's profile row; `None` when the account has none (it is not Yggdrasil's).
pub async fn find_by_id<C: ConnectionTrait>(
    db: &C,
    id: i64,
) -> Result<Option<account_profile::Model>> {
    AccountProfile::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Batch-loads profile rows into a map keyed by account id. An empty slice runs no query.
pub async fn find_by_ids<C: ConnectionTrait>(
    db: &C,
    ids: &[i64],
) -> Result<HashMap<i64, account_profile::Model>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = AccountProfile::find()
        .filter(account_profile::Column::Id.is_in(ids.iter().copied()))
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(rows.into_iter().map(|row| (row.id, row)).collect())
}

/// Locks one account's profile row, after Forge's lock of the account.
pub async fn lock_by_id<T: InTransaction>(
    txn: &T,
    id: i64,
) -> Result<Option<account_profile::Model>> {
    Ok(
        match AccountProfile::find_by_id(id)
            .one_for_update(txn)
            .await
            .map_aster_err(AsterError::database_operation)?
        {
            LockedOne::Found(row) => Some(row.into_row()),
            LockedOne::Absent => None,
        },
    )
}

/// Locks every administrator's profile row, in ascending id order, and returns their ids: the
/// guard of the last-administrator rule. Two administrative changes that could each remove an
/// administrator serialize here, so neither decides on a count the other is about to change.
/// Taken after Forge's administrator lock (the accounts), in one order for every caller.
pub async fn lock_administrators<T: InTransaction>(txn: &T) -> Result<Vec<i64>> {
    Ok(AccountProfile::find()
        .filter(account_profile::Column::Role.eq(UserRole::Admin))
        .order_by_asc(account_profile::Column::Id)
        .all_for_update(txn)
        .await
        .map_aster_err(AsterError::database_operation)?
        .into_iter()
        .map(|row| row.into_row().id)
        .collect())
}

/// The profile row of a newly created account.
pub struct NewAccountProfile<'a> {
    /// The account's id, as Forge's creation returned it.
    pub id: i64,
    /// Its role.
    pub role: UserRole,
    /// Its display name, if one is known (an external provider's).
    pub display_name: Option<&'a str>,
    /// The creation time, read after Forge's lock.
    pub now: DateTime<Utc>,
}

/// Inserts the profile row of an account Forge has just created, in the creating transaction.
pub async fn create<T: InTransaction>(
    txn: &T,
    profile: NewAccountProfile<'_>,
) -> Result<account_profile::Model> {
    account_profile::ActiveModel {
        id: Set(profile.id),
        role: Set(profile.role),
        display_name: Set(profile.display_name.map(str::to_owned)),
        avatar_source: Set(AvatarSource::None),
        avatar_key: Set(None),
        avatar_version: Set(0),
        created_at: Set(profile.now),
        updated_at: Set(profile.now),
    }
    .insert(txn)
    .await
    .map_aster_err(AsterError::database_operation)
}

/// Persists changes on an existing profile row.
pub async fn update<C: ConnectionTrait>(
    db: &C,
    model: account_profile::ActiveModel,
) -> Result<account_profile::Model> {
    model
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Deletes an account's profile row: the last step of an account's removal (an account that
/// never activated, or the purge after a deletion). Returns whether a row was deleted.
pub async fn delete_by_id<C: ConnectionTrait>(db: &C, id: i64) -> Result<bool> {
    let result = AccountProfile::delete_by_id(id)
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected == 1)
}
