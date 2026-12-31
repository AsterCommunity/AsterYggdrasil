//! Minecraft profile repository.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_api::{CursorPage, IdCursor, PageLimit};
use aster_forge_db::lock::{Locked, LockedOne, LockingSelect};
use aster_forge_db::search_query;
use aster_forge_db::transaction::InTransaction;
use aster_forge_validation::name_key::{FoldedName, NameKey};
use aster_yggdrasil_model::entities::minecraft_profile::{self, Entity as MinecraftProfile};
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
    /// Profile name match ignoring letter case (as player names compare) when non-empty.
    pub name: Option<String>,
    /// Exact profile UUID match when non-empty.
    pub uuid: Option<String>,
    /// Case-insensitive substring match against name or UUID when non-empty.
    pub query: Option<String>,
}

/// The key a player name is stored and unique under: Forge's folding, the one the migration's
/// fill wrote (`m20261212_000003_player_name_keys`). Every write of a name sets it from here.
pub fn name_key(name: &str) -> NameKey {
    FoldedName::new(name).key()
}

/// The player name a lookup asks for, folded once; every lookup by name goes through here.
///
/// The canonical Minecraft rule admits only ASCII, so a lookup ignores ASCII letter case as
/// Minecraft does. Under the Unicode rule Forge's full case folding applies, and any spelling
/// outside the effective rule finds nothing (`None`). [`find_by_name`] and [`list_by_names`]
/// confirm a row found by key against its stored name.
fn wanted_player_name(name: &str, allow_non_ascii: bool) -> Option<FoldedName> {
    aster_yggdrasil_protocol::profile_name_is_valid(name, allow_non_ascii)
        .then(|| FoldedName::new(name))
}

/// Inserts a new Minecraft profile row, with its name's key.
pub async fn create<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    uuid: &str,
    name: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<minecraft_profile::Model> {
    minecraft_profile::ActiveModel {
        user_id: Set(user_id),
        uuid: Set(uuid.to_string()),
        name: Set(name.to_string()),
        name_key: Set(name_key(name)),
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

/// Counts profiles owned by `user_id`.
pub async fn count_by_user_id<C: ConnectionTrait>(db: &C, user_id: i64) -> Result<u64> {
    MinecraftProfile::find()
        .filter(minecraft_profile::Column::UserId.eq(user_id))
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

/// Loads the profile whose name is `name`, ignoring letter case: by its key, confirmed against
/// the stored name.
///
/// Returns `None` when no profile uses that name in any letter case.
pub async fn find_by_name<C: ConnectionTrait>(
    db: &C,
    name: &str,
    allow_non_ascii: bool,
) -> Result<Option<minecraft_profile::Model>> {
    let Some(wanted) = wanted_player_name(name, allow_non_ascii) else {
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
) -> Result<Option<Locked<'_, minecraft_profile::Model>>> {
    MinecraftProfile::find_by_id(id)
        .one_for_update(db)
        .await
        .map(LockedOne::into_option)
        .map_aster_err(AsterError::database_operation)
}

/// Renames a profile in place, stamping `updated_at`; the UUID stays fixed across renames.
///
/// Returns `None` when no profile with that id exists.
pub async fn update_name_by_id<C: ConnectionTrait>(
    db: &C,
    id: i64,
    name: &str,
    now: chrono::DateTime<chrono::Utc>,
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
    active.name_key = Set(name_key(name));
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
    id: i64,
    now: chrono::DateTime<chrono::Utc>,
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
/// The page carries the filtered total count; its next cursor is the last item's id (absent on
/// the last page).
pub async fn list_cursor<C: ConnectionTrait>(
    db: &C,
    filters: MinecraftProfileFilters,
    limit: PageLimit,
    after_id: Option<i64>,
    allow_non_ascii: bool,
) -> Result<CursorPage<minecraft_profile::Model, IdCursor>> {
    let base = apply_filters(MinecraftProfile::find(), &filters, allow_non_ascii);
    let total = base
        .clone()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)?;

    let mut query = base;
    if let Some(after_id) = after_id {
        query = query.filter(minecraft_profile::Column::Id.gt(after_id));
    }

    let items = query
        .order_by_asc(minecraft_profile::Column::Id)
        .limit(limit.overfetch())
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(CursorPage::from_overfetch(items, total, limit, |profile| {
        IdCursor { id: profile.id }
    }))
}

fn apply_filters(
    mut query: sea_orm::Select<MinecraftProfile>,
    filters: &MinecraftProfileFilters,
    allow_non_ascii: bool,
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
        query = query.filter(match wanted_player_name(name, allow_non_ascii) {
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

/// Batch-loads profiles by name, ignoring letter case, ordered by id ascending.
///
/// Without a valid player name among `names` it returns an empty list without querying; names
/// without a profile are simply absent from the result.
pub async fn list_by_names<C: ConnectionTrait>(
    db: &C,
    names: &[String],
    allow_non_ascii: bool,
) -> Result<Vec<minecraft_profile::Model>> {
    let wanted: Vec<FoldedName> = names
        .iter()
        .filter_map(|name| wanted_player_name(name, allow_non_ascii))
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
        .filter(|profile| wanted.contains(&FoldedName::new(&profile.name)))
        .collect())
}

/// Counts live profiles whose stored names the effective policy would reject.
pub async fn count_names_outside_policy<C: ConnectionTrait>(
    db: &C,
    allow_non_ascii: bool,
) -> Result<usize> {
    let names = MinecraftProfile::find()
        .select_only()
        .column(minecraft_profile::Column::Name)
        .into_tuple::<String>()
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(names
        .into_iter()
        .filter(|name| !aster_yggdrasil_protocol::profile_name_is_valid(name, allow_non_ascii))
        .count())
}

/// Counts Minecraft profiles per user in one grouped query.
///
/// Returns a map keyed by user id; users in `user_ids` without profiles are absent from the
/// map, and an empty slice returns an empty map without querying.
pub async fn count_by_user_ids<C: ConnectionTrait>(
    db: &C,
    user_ids: &[i64],
) -> Result<std::collections::HashMap<i64, u64>> {
    if user_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }

    let rows = MinecraftProfile::find()
        .select_only()
        .column(minecraft_profile::Column::UserId)
        .column_as(minecraft_profile::Column::Id.count(), "profile_count")
        .filter(minecraft_profile::Column::UserId.is_in(user_ids.iter().copied()))
        .group_by(minecraft_profile::Column::UserId)
        .into_tuple::<(i64, i64)>()
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;

    rows.into_iter()
        .map(|(user_id, count)| {
            aster_forge_utils::numbers::i64_to_u64(count, "profile count")
                .map_err(AsterError::from)
                .map(|count| (user_id, count))
        })
        .collect()
}
