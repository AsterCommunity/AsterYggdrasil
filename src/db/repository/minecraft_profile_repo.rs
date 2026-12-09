//! Minecraft profile repository.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_api::CursorSlice;
use aster_forge_db::lock::LockingSelect;
use aster_forge_db::search_query;
use aster_forge_db::transaction::InTransaction;
use aster_forge_validation::name_key::FoldedName;
use aster_yggdrasil_model::entities::minecraft_profile::{self, Entity as MinecraftProfile};
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureModel;
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, ExprTrait, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect, Set, sea_query::Expr,
};

/// Optional filters for admin profile listing; all set filters combine with AND.
#[derive(Debug, Clone, Default)]
pub struct MinecraftProfileFilters {
    /// Restricts results to profiles owned by this user.
    pub user_id: Option<i64>,
    /// Profile name match, ignoring ASCII letter case (as player names compare), when
    /// non-empty. Matches by key only, unconfirmed: a key collision would list the colliding
    /// row instead of the wanted one (the key is unique, so they can't both exist).
    pub name: Option<String>,
    /// Exact profile UUID match when non-empty.
    pub uuid: Option<String>,
    /// Case-insensitive substring match against name or UUID when non-empty.
    pub query: Option<String>,
}

/// The player name a lookup asks for, folded once; every lookup by name goes through here.
///
/// Player names are 3 to 16 ASCII letters, digits and underscores
/// (`minecraft_profile_name_is_valid`), for which Forge's folding is ASCII lowercase, so a lookup
/// ignores ASCII letter case as Minecraft does. Any other spelling is no player's name and finds
/// nothing (`None`): the folding goes beyond ASCII case (`ſ` folds to `s`), so `ſteve` would
/// otherwise find `Steve`.
///
/// Only the wanted name is validated here. Confirming a row with [`FoldedName::matches`] equals
/// an ASCII case-insensitive comparison because stored names are valid player names too: every
/// write validates them (create, rename, the admin rename). A name stored outside those paths
/// that isn't valid (`ſteve` written by hand) could match a valid one through the folding.
fn wanted_player_name(name: &str) -> Option<FoldedName> {
    aster_yggdrasil_protocol::minecraft_profile_name_is_valid(name).then(|| FoldedName::new(name))
}

/// Inserts a new Minecraft profile row.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    now: DateTime<Utc>,
    user_id: i64,
    uuid: &str,
    name: &str,
    texture_model: MinecraftTextureModel,
    uploadable_textures: &str,
) -> Result<minecraft_profile::Model> {
    minecraft_profile::ActiveModel {
        user_id: Set(user_id),
        uuid: Set(uuid.to_string()),
        name: Set(name.to_string()),
        name_key: Set(FoldedName::new(name).key()),
        texture_model: Set(texture_model),
        uploadable_textures: Set(uploadable_textures.to_string()),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    // Keep the classified database error kind: callers map name collisions.
    .map_err(AsterError::from)
}

/// Counts all Minecraft profiles.
pub async fn count_all<C: ConnectionTrait>(db: &C) -> Result<u64> {
    MinecraftProfile::find()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Counts profiles created in the `[start, end)` interval.
pub async fn count_created_between<C: ConnectionTrait>(
    db: &C,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<u64> {
    MinecraftProfile::find()
        .filter(minecraft_profile::Column::CreatedAt.gte(start))
        .filter(minecraft_profile::Column::CreatedAt.lt(end))
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a profile by id.
///
/// Returns `Err(record_not_found)` when no profile with that id exists.
pub async fn find_by_id<C: ConnectionTrait>(db: &C, id: i64) -> Result<minecraft_profile::Model> {
    MinecraftProfile::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .ok_or_else(|| AsterError::record_not_found(format!("minecraft profile #{id}")))
}

/// Loads a profile by its Minecraft UUID.
///
/// Returns `None` when no profile carries that UUID.
pub async fn find_by_uuid<C: ConnectionTrait>(
    db: &C,
    uuid: &str,
) -> Result<Option<minecraft_profile::Model>> {
    MinecraftProfile::find()
        .filter(minecraft_profile::Column::Uuid.eq(uuid))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a profile by UUID scoped to its owner.
///
/// Returns `None` when the UUID is unknown or the profile belongs to a different user.
pub async fn find_by_uuid_for_user<C: ConnectionTrait>(
    db: &C,
    uuid: &str,
    user_id: i64,
) -> Result<Option<minecraft_profile::Model>> {
    MinecraftProfile::find()
        .filter(minecraft_profile::Column::Uuid.eq(uuid))
        .filter(minecraft_profile::Column::UserId.eq(user_id))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads the profile whose name is `name`, ignoring ASCII letter case.
///
/// Returns `None` when no profile uses that name in any letter case.
pub async fn find_by_name<C: ConnectionTrait>(
    db: &C,
    name: &str,
) -> Result<Option<minecraft_profile::Model>> {
    let Some(wanted) = wanted_player_name(name) else {
        return Ok(None);
    };
    Ok(MinecraftProfile::find()
        .filter(minecraft_profile::Column::NameKey.eq(wanted.key()))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .filter(|profile| wanted.matches(&profile.name)))
}

/// Deletes a profile by id, returning the removed row.
///
/// Returns `None` when no profile with that id exists. Bound textures and tokens are not
/// touched here; callers handle cleanup.
pub async fn delete_by_id<C: ConnectionTrait>(
    db: &C,
    id: i64,
) -> Result<Option<minecraft_profile::Model>> {
    let Some(existing) = MinecraftProfile::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
    else {
        return Ok(None);
    };
    MinecraftProfile::delete_by_id(id)
        .exec(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(Some(existing))
}

/// Locks the profile row for the rest of the caller's transaction
/// (`SELECT ... FOR UPDATE` on PostgreSQL/MySQL; a plain read on SQLite, where
/// the single-writer model provides the same serialization). Returns `None`
/// when the id is unknown.
pub async fn lock_by_id<C: InTransaction>(
    db: &C,
    id: i64,
) -> Result<Option<aster_forge_db::lock::Locked<'_, minecraft_profile::Model>>> {
    MinecraftProfile::find_by_id(id)
        .one_for_update(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(aster_forge_db::lock::LockedOne::into_option)
}

/// Renames a profile in place, stamping `updated_at`; the UUID stays fixed across renames.
///
/// Returns `None` when no profile with that id exists.
pub async fn update_name_by_id<C: ConnectionTrait>(
    db: &C,
    now: DateTime<Utc>,
    id: i64,
    name: &str,
) -> Result<Option<minecraft_profile::Model>> {
    let Some(existing) = MinecraftProfile::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
    else {
        return Ok(None);
    };
    let mut active: minecraft_profile::ActiveModel = existing.into();
    active.name = Set(name.to_string());
    active.name_key = Set(FoldedName::new(name).key());
    active.updated_at = Set(now);
    // Keep the classified database error kind: callers map name collisions.
    let updated = active.update(db).await.map_err(AsterError::from)?;
    Ok(Some(updated))
}

/// Refreshes only a profile's `updated_at`, returning the updated row.
///
/// Returns `None` when no profile with that id exists.
pub async fn touch_by_id<C: ConnectionTrait>(
    db: &C,
    now: DateTime<Utc>,
    id: i64,
) -> Result<Option<minecraft_profile::Model>> {
    let Some(existing) = MinecraftProfile::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
    else {
        return Ok(None);
    };
    let mut active: minecraft_profile::ActiveModel = existing.into();
    active.updated_at = Set(now);
    // Keep the classified database error kind: callers map name collisions.
    let updated = active.update(db).await.map_err(AsterError::from)?;
    Ok(Some(updated))
}

/// Lists all profiles owned by a user, ordered by id ascending.
pub async fn list_by_user<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
) -> Result<Vec<minecraft_profile::Model>> {
    MinecraftProfile::find()
        .filter(minecraft_profile::Column::UserId.eq(user_id))
        .order_by_asc(minecraft_profile::Column::Id)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Paginates profiles using a keyset cursor over ascending id with the given filters.
///
/// The returned [`CursorSlice`] carries the filtered total count; its next cursor is the last
/// item's id (absent on the last page). `limit` 0 yields an empty page.
pub async fn list_cursor<C: ConnectionTrait>(
    db: &C,
    filters: MinecraftProfileFilters,
    limit: u64,
    after_id: Option<i64>,
) -> Result<CursorSlice<minecraft_profile::Model>> {
    let base = apply_filters(MinecraftProfile::find(), &filters);
    let total = base
        .clone()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    if total == 0 || limit == 0 {
        return Ok(CursorSlice::empty(total));
    }

    let mut query = base;
    if let Some(after_id) = after_id {
        query = query.filter(minecraft_profile::Column::Id.gt(after_id));
    }

    let items = query
        .order_by_asc(minecraft_profile::Column::Id)
        .limit(limit.saturating_add(1))
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(CursorSlice::from_overfetch(items, total, limit))
}

fn apply_filters(
    mut query: sea_orm::Select<MinecraftProfile>,
    filters: &MinecraftProfileFilters,
) -> sea_orm::Select<MinecraftProfile> {
    if let Some(user_id) = filters.user_id {
        query = query.filter(minecraft_profile::Column::UserId.eq(user_id));
    }
    if let Some(name) = filters
        .name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        query = query.filter(match wanted_player_name(name) {
            Some(wanted) => minecraft_profile::Column::NameKey.eq(wanted.key()),
            None => Expr::value(false),
        });
    }
    if let Some(uuid) = filters
        .uuid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        query = query.filter(minecraft_profile::Column::Uuid.eq(uuid));
    }
    if let Some(search) = filters
        .query
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        query = query.filter(
            search_query::lower_like_condition(minecraft_profile::Column::Name, search).or(
                search_query::lower_like_condition(minecraft_profile::Column::Uuid, search),
            ),
        );
    }
    query
}

/// Batch-loads profiles by name, ignoring ASCII letter case, ordered by id ascending.
///
/// A `names` slice without a valid player name returns an empty list without querying; names
/// without a profile are simply absent from the result.
pub async fn list_by_names<C: ConnectionTrait>(
    db: &C,
    names: &[String],
) -> Result<Vec<minecraft_profile::Model>> {
    let wanted: Vec<FoldedName> = names
        .iter()
        .filter_map(|name| wanted_player_name(name))
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }

    let profiles = MinecraftProfile::find()
        .filter(minecraft_profile::Column::NameKey.is_in(wanted.iter().map(FoldedName::key)))
        .order_by_asc(minecraft_profile::Column::Id)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(profiles
        .into_iter()
        .filter(|profile| wanted.iter().any(|name| name.matches(&profile.name)))
        .collect())
}
