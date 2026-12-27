//! User group repository: quota groups and their membership counts.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_db::lock::{Locked, LockingSelect};
use aster_forge_db::transaction::InTransaction;
use aster_forge_validation::name_key::{FoldedName, NameKey};
use aster_yggdrasil_model::entities::account_profile::{self, Entity as AccountProfile};
use aster_yggdrasil_model::entities::user_group::{self, Entity as UserGroup};
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, Set,
};

/// Case- and form-insensitive key of a group name.
pub fn name_key(name: &str) -> NameKey {
    FoldedName::new(name).key()
}

/// Input for creating a user group.
pub struct NewUserGroup<'a> {
    /// Display name.
    pub name: &'a str,
    /// Maximum Minecraft profiles per member; `0` means unlimited.
    pub max_profiles: i64,
    /// Maximum textures per member; `0` means unlimited.
    pub max_textures: i64,
    /// Creation time.
    pub now: DateTime<Utc>,
}

/// Loads a group by id; `None` when it does not exist.
pub async fn find_by_id<C: ConnectionTrait>(db: &C, id: i64) -> Result<Option<user_group::Model>> {
    UserGroup::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads the default group; `None` when the database was tampered with.
pub async fn find_default<C: ConnectionTrait>(db: &C) -> Result<Option<user_group::Model>> {
    UserGroup::find()
        .filter(user_group::Column::IsDefault.eq(true))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Lists every group, the default first, then by id ascending.
pub async fn list_all<C: ConnectionTrait>(db: &C) -> Result<Vec<user_group::Model>> {
    UserGroup::find()
        .order_by_desc(user_group::Column::IsDefault)
        .order_by_asc(user_group::Column::Id)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Locks a group row for the rest of the caller's transaction.
pub async fn lock_by_id<T: InTransaction>(
    txn: &T,
    id: i64,
) -> Result<Option<Locked<'_, user_group::Model>>> {
    Ok(UserGroup::find_by_id(id)
        .one_for_update(txn)
        .await
        .map_err(AsterError::from)?
        .into_option())
}

/// Inserts a group. A duplicate `name_key` surfaces as its classified database error so the
/// service maps it to the friendly "name taken" error.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    input: NewUserGroup<'_>,
) -> Result<user_group::Model> {
    user_group::ActiveModel {
        name: Set(input.name.to_string()),
        name_key: Set(name_key(input.name)),
        max_profiles: Set(input.max_profiles),
        max_textures: Set(input.max_textures),
        is_default: Set(false),
        created_at: Set(input.now),
        updated_at: Set(input.now),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_err(AsterError::from)
}

/// Inserts the default group row. A concurrent seed's unique `name_key` conflict surfaces as its
/// classified database error so the caller can re-check whether the default now exists.
pub async fn create_default<C: ConnectionTrait>(
    db: &C,
    name: &str,
    now: DateTime<Utc>,
) -> Result<user_group::Model> {
    user_group::ActiveModel {
        name: Set(name.to_string()),
        name_key: Set(name_key(name)),
        max_profiles: Set(0),
        max_textures: Set(0),
        is_default: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_err(AsterError::from)
}

/// Persists changes on a group row.
pub async fn update<C: ConnectionTrait>(
    db: &C,
    model: user_group::ActiveModel,
) -> Result<user_group::Model> {
    model.update(db).await.map_err(AsterError::from)
}

/// Deletes a group by id; returns whether a row was removed.
pub async fn delete_by_id<C: ConnectionTrait>(db: &C, id: i64) -> Result<bool> {
    let result = UserGroup::delete_by_id(id)
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(result.rows_affected == 1)
}

/// Counts accounts whose effective group is this one. The default group also holds every
/// account with no explicit membership (`NULL`).
pub async fn count_members<C: ConnectionTrait>(db: &C, group: &user_group::Model) -> Result<u64> {
    let mut query = AccountProfile::find();
    if group.is_default {
        query = query.filter(
            Condition::any()
                .add(account_profile::Column::UserGroupId.eq(group.id))
                .add(account_profile::Column::UserGroupId.is_null()),
        );
    } else {
        query = query.filter(account_profile::Column::UserGroupId.eq(group.id));
    }
    query
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}
