//! Minecraft texture asset repository.

use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_api::{CursorPage, PageLimit};
use aster_forge_db::lock::{Locked, LockingSelect};
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_model::entities::minecraft_texture::{self, Entity as MinecraftTexture};
use aster_yggdrasil_model::entities::texture_blob;
use aster_yggdrasil_model::entities::texture_library_round;
use aster_yggdrasil_model::entities::wardrobe_item;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureBlobState, yggdrasil::MinecraftTextureLibraryRoundStatus,
    yggdrasil::MinecraftTextureLibraryStatus, yggdrasil::MinecraftTextureModel,
    yggdrasil::MinecraftTextureType, yggdrasil::MinecraftTextureVisibility,
    yggdrasil::TextureTagSearchMethod,
};
use chrono::{DateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, EntityTrait,
    ExprTrait, ModelTrait, Order, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Select,
    Set,
};
use std::ops::Deref;

/// Logical texture metadata together with the first-class physical blob it references.
#[derive(Debug, Clone, PartialEq)]
pub struct TextureAsset {
    /// Logical user/profile/library asset row.
    pub texture: minecraft_texture::Model,
    /// Physical object row and cleanup lifecycle.
    pub blob: texture_blob::Model,
    /// Content identity projection owned by the blob.
    pub hash: String,
    /// Object storage key projection owned by the blob.
    pub storage_key: String,
    /// MIME type projection owned by the blob.
    pub mime_type: String,
    /// File size projection owned by the blob.
    pub file_size: i64,
}

impl TextureAsset {
    pub(crate) fn from_parts(texture: minecraft_texture::Model, blob: texture_blob::Model) -> Self {
        Self {
            hash: blob.hash.clone(),
            storage_key: blob.storage_key.clone(),
            mime_type: blob.mime_type.clone(),
            file_size: blob.file_size,
            texture,
            blob,
        }
    }
}

impl Deref for TextureAsset {
    type Target = minecraft_texture::Model;

    fn deref(&self) -> &Self::Target {
        &self.texture
    }
}

pub(crate) async fn attach_blob<C: ConnectionTrait>(
    db: &C,
    texture: minecraft_texture::Model,
) -> Result<TextureAsset> {
    let blob = crate::db::repository::texture_blob_repo::find_by_id(db, texture.blob_id)
        .await?
        .ok_or_else(|| {
            AsterError::record_not_found(format!("texture blob '{}'", texture.blob_id))
        })?;
    Ok(TextureAsset::from_parts(texture, blob))
}

/// Runs an asset listing query with its blobs joined in the same statement.
///
/// One statement reads a consistent asset/blob pair per row: a concurrent
/// deletion cannot remove a blob between two reads, and no per-row id list
/// is bound (SQLite caps bind parameters). The inner join cannot drop rows
/// because `blob_id` is a non-null foreign key with `NO ACTION` semantics.
async fn load_assets<C: ConnectionTrait>(
    db: &C,
    query: Select<MinecraftTexture>,
) -> Result<Vec<TextureAsset>> {
    Ok(query
        .find_both_related(texture_blob::Entity)
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .into_iter()
        .map(|(texture, blob)| TextureAsset::from_parts(texture, blob))
        .collect())
}

/// "The texture is a wardrobe entry" filter: its id appears in
/// `wardrobe_items`.
fn wardrobe_membership_condition() -> Condition {
    minecraft_texture::Column::Id
        .in_subquery(
            sea_orm::sea_query::Query::select()
                .column(wardrobe_item::Column::TextureId)
                .from(wardrobe_item::Entity)
                .to_owned(),
        )
        .into()
}

pub(crate) fn blob_hash_condition(hash: &str) -> Condition {
    minecraft_texture::Column::BlobId
        .in_subquery(active_blob_ids_for_hash(hash))
        .into()
}

/// Ids of the active blob generations holding `hash`.
fn active_blob_ids_for_hash(hash: &str) -> sea_orm::sea_query::SelectStatement {
    sea_orm::sea_query::Query::select()
        .column(texture_blob::Column::Id)
        .from(texture_blob::Entity)
        .and_where(texture_blob::Column::Hash.eq(hash))
        .and_where(texture_blob::Column::State.eq(MinecraftTextureBlobState::Active))
        .to_owned()
}

/// "The texture is publicly published in the library" filter.
fn library_published_condition() -> Condition {
    minecraft_texture::Column::Id
        .in_subquery(
            sea_orm::sea_query::Query::select()
                .column(texture_library_round::Column::TextureId)
                .from(texture_library_round::Entity)
                .and_where(
                    texture_library_round::Column::Status
                        .eq(MinecraftTextureLibraryRoundStatus::Published),
                )
                .to_owned(),
        )
        .into()
}

/// "The texture's library entry has exactly this status" filter; `Private`
/// means the texture is not publicly listed: it either never joined the
/// library (no entry) or left it (a `Withdrawn` entry, which the metadata
/// projection also renders as `Private`).
fn library_status_condition(status: MinecraftTextureLibraryStatus) -> Condition {
    use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureLibraryRoundStatus;
    let latest = sea_orm::sea_query::Query::select()
        .expr(sea_orm::sea_query::Expr::col(texture_library_round::Column::Id).max())
        .from(texture_library_round::Entity)
        .group_by_col(texture_library_round::Column::TextureId)
        .to_owned();
    let mut matching = sea_orm::sea_query::Query::select();
    matching
        .column(texture_library_round::Column::TextureId)
        .from(texture_library_round::Entity)
        .and_where(texture_library_round::Column::Id.in_subquery(latest));
    if status == MinecraftTextureLibraryStatus::Private {
        matching.and_where(
            texture_library_round::Column::Status.ne(MinecraftTextureLibraryRoundStatus::Withdrawn),
        );
        return minecraft_texture::Column::Id
            .not_in_subquery(matching.to_owned())
            .into();
    }
    matching.and_where(texture_library_round::Column::Status.eq(status.as_str()));
    minecraft_texture::Column::Id
        .in_subquery(matching.to_owned())
        .into()
}

/// Input for registering an uploaded texture file as a texture record.
#[derive(Debug, Clone)]
pub struct CreateMinecraftTexture {
    /// Owning user.
    pub user_id: i64,
    /// Texture slot type (skin, cape, ...).
    pub texture_type: MinecraftTextureType,
    /// First-class physical blob backing this asset.
    pub blob_id: i64,
    /// Image width in pixels.
    pub width: i32,
    /// Image height in pixels.
    pub height: i32,
    /// Player model the texture targets (default or slim arms).
    pub texture_model: MinecraftTextureModel,
    /// Who may read the texture.
    pub visibility: MinecraftTextureVisibility,
}

/// Optional filters for wardrobe texture listings; all set filters combine with AND.
#[derive(Debug, Clone, Default)]
pub struct WardrobeTextureListFilter {
    /// Restricts results to one texture slot type when set.
    pub texture_type: Option<MinecraftTextureType>,
    /// Tag ids the results must be bound to (meaning depends on `tag_search_method`).
    pub tag_ids: Vec<i64>,
    /// Whether the texture must carry all of `tag_ids` or any of them.
    pub tag_search_method: TextureTagSearchMethod,
    /// Case-insensitive substring match against hash, MIME type, display name, and enum names
    /// when non-empty.
    pub keyword: Option<String>,
    /// Text search over display name, tag names, and uploader name; when set, results are
    /// relevance-ranked (see [`TextureListPosition::rank`]). Must be trimmed and non-empty.
    pub search: Option<String>,
}

/// Optional filters for the admin texture library listing; all set filters combine with AND.
#[derive(Debug, Clone, Default)]
pub struct AdminTextureLibraryListFilter {
    /// Restricts results to one texture slot type when set.
    pub texture_type: Option<MinecraftTextureType>,
    /// Restricts results to one visibility when set.
    pub visibility: Option<MinecraftTextureVisibility>,
    /// Restricts results to one library review status when set.
    pub library_status: Option<MinecraftTextureLibraryStatus>,
    /// When true, only library-published public textures; when false, everything else.
    pub published: Option<bool>,
    /// Tag ids the results must be bound to (meaning depends on `tag_search_method`).
    pub tag_ids: Vec<i64>,
    /// Whether the texture must carry all of `tag_ids` or any of them.
    pub tag_search_method: TextureTagSearchMethod,
    /// Case-insensitive substring match against hash, MIME type, display name, and enum names
    /// when non-empty.
    pub keyword: Option<String>,
    /// Text search over display name, tag names, and uploader name; when set, results are
    /// relevance-ranked. Must be trimmed and non-empty.
    pub search: Option<String>,
}

/// Keyset position in a texture listing: the last item of the previous page.
///
/// Listings order by `(updated_at, id)` descending; searches order by
/// `(rank, updated_at, id)` descending, so `rank` is set exactly when the
/// listing has a search query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureListPosition {
    /// `updated_at` of the last item.
    pub updated_at: DateTime<Utc>,
    /// Id of the last item (tie breaker).
    pub id: i64,
    /// Relevance tier of the last item when searching: 3 display name,
    /// 2 tag, 1 uploader.
    pub rank: Option<i64>,
}

/// Partial wardrobe metadata update; `None` fields are left unchanged.
///
/// Double-`Option` fields distinguish clearing a value (`Some(None)`) from leaving it alone
/// (`None`).
#[derive(Debug, Clone)]
pub struct UpdateWardrobeTextureMetadata {
    /// Replaces or clears the wardrobe display name when set.
    pub display_name: Option<Option<String>>,
    /// Replaces the player model when set.
    pub texture_model: Option<MinecraftTextureModel>,
    /// Replaces the visibility when set; switching to private also resets library review state.
    pub visibility: Option<MinecraftTextureVisibility>,
}

/// Inserts a new texture record with `Private` library status.
///
/// Acquires the blob reference and inserts the asset as two statements, so it
/// takes a transaction: a failed insert must roll the reference back.
pub async fn create(
    db: &DatabaseTransaction,
    input: CreateMinecraftTexture,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<TextureAsset> {
    if !crate::db::repository::texture_blob_repo::increment_ref_count(db, input.blob_id, now)
        .await?
    {
        return Err(blob_reference_refused(db, input.blob_id).await?);
    }
    insert_texture_for_blob(db, input, now).await
}

/// Explains why `increment_ref_count` refused a blob reference.
///
/// The blob id always comes from an earlier read; if the generation was
/// claimed for cleanup (or already deleted) since then, the caller lost a
/// race with retirement rather than referencing a missing row. That outcome
/// is classified as a serialization failure so publication retry loops start
/// over with a fresh lookup (which then publishes a new generation) instead
/// of failing the request.
async fn blob_reference_refused<C: ConnectionTrait>(db: &C, blob_id: i64) -> Result<AsterError> {
    let blob = crate::db::repository::texture_blob_repo::find_by_id(db, blob_id).await?;
    Ok(match blob {
        None => AsterError::database_operation_classified(
            format!("texture blob #{blob_id} was deleted concurrently"),
            aster_forge_db::DatabaseErrorKind::SerializationFailure,
        ),
        Some(blob) if blob.state == MinecraftTextureBlobState::CleanupClaimed => {
            AsterError::database_operation_classified(
                format!("texture blob #{blob_id} was claimed for cleanup concurrently"),
                aster_forge_db::DatabaseErrorKind::SerializationFailure,
            )
        }
        Some(blob) if blob.ref_count == i32::MAX => {
            AsterError::internal_error(format!("texture blob #{blob_id} reference overflow"))
        }
        Some(_) => AsterError::record_not_found(format!("active texture blob #{blob_id}")),
    })
}

async fn insert_texture_for_blob<C: ConnectionTrait>(
    db: &C,
    input: CreateMinecraftTexture,
    now: chrono::DateTime<Utc>,
) -> Result<TextureAsset> {
    let blob = crate::db::repository::texture_blob_repo::find_by_id(db, input.blob_id)
        .await?
        .ok_or_else(|| AsterError::record_not_found(format!("texture blob #{}", input.blob_id)))?;
    let texture = minecraft_texture::ActiveModel {
        user_id: Set(input.user_id),
        texture_type: Set(input.texture_type),
        blob_id: Set(blob.id),
        width: Set(input.width),
        height: Set(input.height),
        texture_model: Set(input.texture_model),
        visibility: Set(input.visibility),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(db)
    .await
    .map_aster_err(AsterError::database_operation)?;
    Ok(TextureAsset::from_parts(texture, blob))
}

/// Stamps `updated_at` on a texture row (used by review flows so library
/// listings ordered by `updated_at` reflect the change).
pub async fn touch_by_id<C: ConnectionTrait>(
    db: &C,
    id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<()> {
    let mut active: minecraft_texture::ActiveModel = minecraft_texture::Entity::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .ok_or_else(|| AsterError::record_not_found(format!("texture #{id}")))?
        .into();
    active.updated_at = Set(now);
    active
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(())
}

#[cfg(test)]
/// Sets both timestamps for deterministic repository-backed test fixtures.
pub async fn set_created_and_updated_at<C: ConnectionTrait>(
    db: &C,
    id: i64,
    timestamp: DateTime<Utc>,
) -> Result<()> {
    let mut active: minecraft_texture::ActiveModel = minecraft_texture::Entity::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .ok_or_else(|| AsterError::record_not_found(format!("texture #{id}")))?
        .into();
    active.created_at = Set(timestamp);
    active.updated_at = Set(timestamp);
    active
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    Ok(())
}

/// Counts all texture records.
pub async fn count_all<C: ConnectionTrait>(db: &C) -> Result<u64> {
    MinecraftTexture::find()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Counts textures uploaded in the `[start, end)` interval.
pub async fn count_created_between<C: ConnectionTrait>(
    db: &C,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<u64> {
    MinecraftTexture::find()
        .filter(minecraft_texture::Column::CreatedAt.gte(start))
        .filter(minecraft_texture::Column::CreatedAt.lt(end))
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Loads a texture by id scoped to its owner.
///
/// Returns `None` when the texture does not exist or belongs to a different user.
pub async fn find_by_id_for_user<C: ConnectionTrait>(
    db: &C,
    id: i64,
    user_id: i64,
) -> Result<Option<TextureAsset>> {
    let texture = MinecraftTexture::find()
        .filter(minecraft_texture::Column::Id.eq(id))
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match texture {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Loads a texture by id, regardless of owner or visibility.
///
/// Returns `None` when no texture with that id exists.
pub async fn find_by_id<C: ConnectionTrait>(db: &C, id: i64) -> Result<Option<TextureAsset>> {
    let texture = MinecraftTexture::find_by_id(id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match texture {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Batch-loads textures by id, ordered by id ascending.
///
/// An empty `ids` slice returns an empty list without querying; unknown ids are simply absent.
pub async fn find_by_ids<C: ConnectionTrait>(db: &C, ids: &[i64]) -> Result<Vec<TextureAsset>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    load_assets(
        db,
        MinecraftTexture::find()
            .filter(minecraft_texture::Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(minecraft_texture::Column::Id),
    )
    .await
}

/// Loads a texture readable through the public wardrobe: wardrobe item, public visibility,
/// and published library status must all hold.
///
/// Returns `None` when any of those conditions fails.
pub async fn find_public_wardrobe_by_id<C: ConnectionTrait>(
    db: &C,
    id: i64,
) -> Result<Option<TextureAsset>> {
    let rows = MinecraftTexture::find()
        .filter(minecraft_texture::Column::Id.eq(id))
        .filter(wardrobe_membership_condition())
        .filter(minecraft_texture::Column::Visibility.eq(MinecraftTextureVisibility::Public))
        .filter(library_published_condition())
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match rows {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Lists all wardrobe textures owned by a user, most recently updated first.
pub async fn list_by_user<C: ConnectionTrait>(db: &C, user_id: i64) -> Result<Vec<TextureAsset>> {
    load_assets(
        db,
        MinecraftTexture::find()
            .filter(minecraft_texture::Column::UserId.eq(user_id))
            .filter(wardrobe_membership_condition())
            .order_by_desc(minecraft_texture::Column::UpdatedAt)
            .order_by_desc(minecraft_texture::Column::Id),
    )
    .await
}

/// Lists the ids of every asset the account owns, regardless of wardrobe
/// membership or bindings, in id order. Account deletion routes each one
/// through the deletion gateway.
pub async fn list_ids_by_owner<C: ConnectionTrait>(db: &C, user_id: i64) -> Result<Vec<i64>> {
    MinecraftTexture::find()
        .select_only()
        .column(minecraft_texture::Column::Id)
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .order_by_asc(minecraft_texture::Column::Id)
        .into_tuple::<i64>()
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)
}

/// Paginates a user's wardrobe textures with filters, using the shared `(updated_at, id)`
/// keyset cursor, newest first.
///
/// See [`WardrobeTextureListFilter`] for filter semantics and [`fetch_updated_at_cursor_slice`]
/// for pagination behavior.
pub async fn list_by_user_cursor<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    limit: PageLimit,
    after: Option<TextureListPosition>,
    filter: WardrobeTextureListFilter,
) -> Result<CursorPage<TextureAsset, TextureListPosition>> {
    let search = filter.search.clone();
    let base = current_user_wardrobe_query(user_id, filter);
    fetch_texture_list_slice(db, base, search.as_deref(), limit, after).await
}

/// Paginates publicly readable wardrobe textures (public visibility plus published library
/// status) with the same cursor semantics as [`list_by_user_cursor`].
pub async fn list_public_wardrobe_cursor<C: ConnectionTrait>(
    db: &C,
    limit: PageLimit,
    after: Option<TextureListPosition>,
    filter: WardrobeTextureListFilter,
) -> Result<CursorPage<TextureAsset, TextureListPosition>> {
    let search = filter.search.clone();
    let base = public_wardrobe_query(filter);
    fetch_texture_list_slice(db, base, search.as_deref(), limit, after).await
}

/// Paginates wardrobe textures across all owners for the admin library view, with the same
/// cursor semantics as [`list_by_user_cursor`].
pub async fn list_admin_library_textures_cursor<C: ConnectionTrait>(
    db: &C,
    limit: PageLimit,
    after: Option<TextureListPosition>,
    filter: AdminTextureLibraryListFilter,
) -> Result<CursorPage<TextureAsset, TextureListPosition>> {
    let search = filter.search.clone();
    let base = admin_library_query(filter);
    fetch_texture_list_slice(db, base, search.as_deref(), limit, after).await
}

fn current_user_wardrobe_query(
    user_id: i64,
    filter: WardrobeTextureListFilter,
) -> Select<MinecraftTexture> {
    let query = MinecraftTexture::find()
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .filter(wardrobe_membership_condition());
    apply_wardrobe_filter(query, filter)
}

fn public_wardrobe_query(filter: WardrobeTextureListFilter) -> Select<MinecraftTexture> {
    let query = MinecraftTexture::find()
        .filter(wardrobe_membership_condition())
        .filter(minecraft_texture::Column::Visibility.eq(MinecraftTextureVisibility::Public))
        .filter(library_published_condition());
    apply_wardrobe_filter(query, filter)
}

fn admin_library_query(filter: AdminTextureLibraryListFilter) -> Select<MinecraftTexture> {
    let mut query = MinecraftTexture::find().filter(wardrobe_membership_condition());

    if let Some(texture_type) = filter.texture_type {
        query = query.filter(minecraft_texture::Column::TextureType.eq(texture_type));
    }
    if let Some(visibility) = filter.visibility {
        query = query.filter(minecraft_texture::Column::Visibility.eq(visibility));
    }
    if let Some(library_status) = filter.library_status {
        query = query.filter(library_status_condition(library_status));
    }
    if let Some(published) = filter.published {
        if published {
            query = query
                .filter(
                    minecraft_texture::Column::Visibility.eq(MinecraftTextureVisibility::Public),
                )
                .filter(library_published_condition());
        } else {
            query = query.filter(
                Condition::any()
                    .add(
                        minecraft_texture::Column::Visibility
                            .ne(MinecraftTextureVisibility::Public),
                    )
                    .add(
                        minecraft_texture::Column::Id.not_in_subquery(
                            sea_orm::sea_query::Query::select()
                                .column(texture_library_round::Column::TextureId)
                                .from(texture_library_round::Entity)
                                .and_where(
                                    texture_library_round::Column::Status
                                        .eq(MinecraftTextureLibraryRoundStatus::Published),
                                )
                                .to_owned(),
                        ),
                    ),
            );
        }
    }

    query = apply_tag_filter(
        query,
        &WardrobeTextureListFilter {
            texture_type: None,
            tag_ids: filter.tag_ids,
            tag_search_method: filter.tag_search_method,
            keyword: None,
            search: None,
        },
    );

    if let Some(keyword) = filter
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        query = query.filter(texture_keyword_condition(keyword));
    }

    query
}

fn apply_wardrobe_filter(
    mut query: Select<MinecraftTexture>,
    filter: WardrobeTextureListFilter,
) -> Select<MinecraftTexture> {
    if let Some(texture_type) = filter.texture_type {
        query = query.filter(minecraft_texture::Column::TextureType.eq(texture_type));
    }

    query = apply_tag_filter(query, &filter);

    if let Some(keyword) = filter
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        query = query.filter(texture_keyword_condition(keyword));
    }

    query
}

/// Fetches one page: newest first without a search, relevance first (then
/// newest) with one. Both fetch one row more than `limit` to detect a following page.
async fn fetch_texture_list_slice<C: ConnectionTrait>(
    db: &C,
    base: Select<MinecraftTexture>,
    search: Option<&str>,
    limit: PageLimit,
    after: Option<TextureListPosition>,
) -> Result<CursorPage<TextureAsset, TextureListPosition>> {
    match search {
        Some(search) => fetch_search_slice(db, base, search, limit, after).await,
        None => fetch_updated_at_slice(db, base, limit, after).await,
    }
}

async fn fetch_updated_at_slice<C: ConnectionTrait>(
    db: &C,
    base: Select<MinecraftTexture>,
    limit: PageLimit,
    after: Option<TextureListPosition>,
) -> Result<CursorPage<TextureAsset, TextureListPosition>> {
    let total = base
        .clone()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)?;

    let mut query = base;
    if let Some(after) = after {
        query = query.filter(
            Condition::any()
                .add(minecraft_texture::Column::UpdatedAt.lt(after.updated_at))
                .add(
                    Condition::all()
                        .add(minecraft_texture::Column::UpdatedAt.eq(after.updated_at))
                        .add(minecraft_texture::Column::Id.lt(after.id)),
                ),
        );
    }

    let items = load_assets(
        db,
        query
            .order_by_desc(minecraft_texture::Column::UpdatedAt)
            .order_by_desc(minecraft_texture::Column::Id)
            .limit(limit.overfetch()),
    )
    .await?;
    Ok(CursorPage::from_overfetch(items, total, limit, |last| {
        TextureListPosition {
            updated_at: last.updated_at,
            id: last.id,
            rank: None,
        }
    }))
}

/// Loads the assets of `ids` in that order through the listing's own filtered
/// query (without the search match), so a row that stopped passing the
/// listing filters (made private, left the library, deleted) between the
/// ranking read and this one drops out of the page instead of being returned
/// unfiltered. Callers that need both reads
/// consistent run them in one read snapshot.
async fn load_ranked_assets<C: ConnectionTrait>(
    db: &C,
    filtered: Select<MinecraftTexture>,
    ids: &[i64],
) -> Result<Vec<TextureAsset>> {
    let mut assets = load_assets(
        db,
        filtered.filter(minecraft_texture::Column::Id.is_in(ids.iter().copied())),
    )
    .await?
    .into_iter()
    .map(|asset| (asset.id, asset))
    .collect::<std::collections::HashMap<_, _>>();
    Ok(ids.iter().filter_map(|id| assets.remove(id)).collect())
}

/// Search page ordered by `(rank, updated_at, id)` descending. Ids and ranks
/// are selected first (the rank is a SQL expression the next position must
/// carry), then the assets are loaded and returned in that order.
async fn fetch_search_slice<C: ConnectionTrait>(
    db: &C,
    base: Select<MinecraftTexture>,
    search: &str,
    limit: PageLimit,
    after: Option<TextureListPosition>,
) -> Result<CursorPage<TextureAsset, TextureListPosition>> {
    // No stored name can contain NUL (PostgreSQL text rejects it outright),
    // so such a query matches nothing and is not sent to the database.
    if search.contains('\0') {
        return Ok(CursorPage::new(Vec::new(), 0, limit.get(), None));
    }
    let exprs = super::texture_search::texture_search_exprs(db.get_database_backend(), search);
    // The reload below keeps the listing filters (visibility, ownership,
    // moderation) but not the match itself: the ranking read already
    // evaluated it, and re-running MySQL FULLTEXT searches inside a
    // differently planned second query is what we must not depend on.
    let listing = base.clone();
    let base = base.filter(exprs.matched);
    let total = base
        .clone()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)?;

    let mut query = base.clone();
    if let Some(after) = after {
        let rank = after.rank.ok_or_else(|| {
            AsterError::validation_error("a search cursor must carry the relevance rank")
        })?;
        query = query.filter(
            Condition::any()
                .add(exprs.rank.clone().lt(rank))
                .add(
                    Condition::all()
                        .add(exprs.rank.clone().eq(rank))
                        .add(minecraft_texture::Column::UpdatedAt.lt(after.updated_at)),
                )
                .add(
                    Condition::all()
                        .add(exprs.rank.clone().eq(rank))
                        .add(minecraft_texture::Column::UpdatedAt.eq(after.updated_at))
                        .add(minecraft_texture::Column::Id.lt(after.id)),
                ),
        );
    }
    let ranked = query
        .select_only()
        .column(minecraft_texture::Column::Id)
        .column(minecraft_texture::Column::UpdatedAt)
        .expr(exprs.rank.clone())
        .order_by(exprs.rank, Order::Desc)
        .order_by_desc(minecraft_texture::Column::UpdatedAt)
        .order_by_desc(minecraft_texture::Column::Id)
        .limit(limit.overfetch())
        .into_tuple::<(i64, DateTime<Utc>, i64)>()
        .all(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    let ranked = CursorPage::from_overfetch(ranked, total, limit, |(id, updated_at, rank)| {
        TextureListPosition {
            updated_at: *updated_at,
            id: *id,
            rank: Some(*rank),
        }
    });

    let ids = ranked.items.iter().map(|(id, ..)| *id).collect::<Vec<_>>();
    let items = load_ranked_assets(db, listing, &ids).await?;
    Ok(CursorPage::new(
        items,
        ranked.total,
        ranked.limit,
        ranked.next_cursor,
    ))
}

fn apply_tag_filter(
    mut query: Select<MinecraftTexture>,
    filter: &WardrobeTextureListFilter,
) -> Select<MinecraftTexture> {
    if filter.tag_ids.is_empty() {
        return query;
    }

    match filter.tag_search_method {
        TextureTagSearchMethod::All => {
            for tag_id in &filter.tag_ids {
                query = query.filter(texture_has_tag_condition(*tag_id));
            }
            query
        }
        TextureTagSearchMethod::Any => query.filter(
            minecraft_texture::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(aster_yggdrasil_model::entities::minecraft_texture_tag_binding::Column::TextureId)
                    .from(aster_yggdrasil_model::entities::minecraft_texture_tag_binding::Entity)
                    .and_where(
                        aster_yggdrasil_model::entities::minecraft_texture_tag_binding::Column::TagId
                            .is_in(filter.tag_ids.clone()),
                    )
                    .to_owned(),
            ),
        ),
    }
}

fn texture_has_tag_condition(tag_id: i64) -> Condition {
    minecraft_texture::Column::Id
        .in_subquery(
            sea_orm::sea_query::Query::select()
                .column(aster_yggdrasil_model::entities::minecraft_texture_tag_binding::Column::TextureId)
                .from(aster_yggdrasil_model::entities::minecraft_texture_tag_binding::Entity)
                .and_where(aster_yggdrasil_model::entities::minecraft_texture_tag_binding::Column::TagId.eq(tag_id))
                .to_owned(),
        )
        .into()
}

/// Finds the user's wardrobe texture matching an upload fingerprint: owner, slot type, content
/// hash, and player model must all match.
///
/// Used to deduplicate re-uploads of the same file; returns `None` on first upload or any
/// mismatch.
pub async fn find_wardrobe_by_fingerprint<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    texture_type: MinecraftTextureType,
    hash: &str,
    texture_model: MinecraftTextureModel,
) -> Result<Option<TextureAsset>> {
    let rows = MinecraftTexture::find()
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .filter(minecraft_texture::Column::TextureType.eq(texture_type))
        .filter(blob_hash_condition(hash))
        .filter(minecraft_texture::Column::TextureModel.eq(texture_model))
        .filter(wardrobe_membership_condition())
        .order_by_asc(minecraft_texture::Column::Id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match rows {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Finds a user's wardrobe texture by exact display name.
///
/// Display names are unique per user; returns `None` when the user has no wardrobe texture
/// under that name.
pub async fn find_wardrobe_by_display_name<C: ConnectionTrait>(
    db: &C,
    user_id: i64,
    display_name: &str,
) -> Result<Option<TextureAsset>> {
    let rows = MinecraftTexture::find()
        .filter(minecraft_texture::Column::UserId.eq(user_id))
        .filter(wardrobe_membership_condition())
        .filter(
            minecraft_texture::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .and_where(wardrobe_item::Column::UserId.eq(user_id))
                    .and_where(wardrobe_item::Column::DisplayName.eq(display_name))
                    .to_owned(),
            ),
        )
        .order_by_asc(minecraft_texture::Column::Id)
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match rows {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Lists every texture record across all owners, ordered by id ascending.
pub async fn list_all<C: ConnectionTrait>(db: &C) -> Result<Vec<TextureAsset>> {
    load_assets(
        db,
        MinecraftTexture::find().order_by_asc(minecraft_texture::Column::Id),
    )
    .await
}

/// Loads logical assets referencing active physical generations of this hash.
pub async fn list_by_hash<C: ConnectionTrait>(db: &C, hash: &str) -> Result<Vec<TextureAsset>> {
    load_assets(
        db,
        MinecraftTexture::find()
            .filter(blob_hash_condition(hash))
            .order_by_asc(minecraft_texture::Column::Id),
    )
    .await
}

/// Loads an arbitrary texture record with the given content hash.
///
/// Returns `None` when the hash is unknown; used mainly to check whether a file was already
/// uploaded by anyone.
pub async fn find_by_hash<C: ConnectionTrait>(db: &C, hash: &str) -> Result<Option<TextureAsset>> {
    let rows = MinecraftTexture::find()
        .filter(blob_hash_condition(hash))
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    match rows {
        Some(texture) => Ok(Some(attach_blob(db, texture).await?)),
        None => Ok(None),
    }
}

/// Reports whether `hash` still resolves to the blob generation stored under
/// `storage_key`, i.e. whether [`find_by_hash`] would return an asset with
/// that key. One indexed statement; validates a cached hash lookup on hit.
pub async fn hash_resolves_to_storage_key<C: ConnectionTrait>(
    db: &C,
    hash: &str,
    storage_key: &str,
) -> Result<bool> {
    let mut generation = active_blob_ids_for_hash(hash);
    generation.and_where(texture_blob::Column::StorageKey.eq(storage_key));
    MinecraftTexture::find()
        .select_only()
        .column(minecraft_texture::Column::Id)
        .filter(minecraft_texture::Column::BlobId.in_subquery(generation))
        .into_tuple::<i64>()
        .one(db)
        .await
        .map_aster_err(AsterError::database_operation)
        .map(|texture_id| texture_id.is_some())
}

/// Updates wardrobe metadata on a texture owned by `user_id`.
///
/// Returns `None` without modifying anything when the texture belongs to another user or is
/// not a wardrobe item. Switching visibility to `Private` also resets the library review
/// state (status back to `Private`, timestamps, reviewer, and note cleared).
///
/// Takes the owner's profile row lock first, like every other owner-level wardrobe write
/// (collection, library copy): the model change below rewrites the entry's fingerprint, the
/// `(user_id, fingerprint)` tuple a concurrent collection of another asset of the same owner
/// inserts. Without this lock the two transactions meet at the unique index instead of
/// serializing on the owner row. The lock also reports a purged owner: its assets are gone
/// with it, so the update reports the asset as absent.
pub async fn update_wardrobe_metadata_for_user<C: InTransaction>(
    db: &C,
    texture: TextureAsset,
    user_id: i64,
    input: UpdateWardrobeTextureMetadata,
    clock: &aster_forge_db::clock::TxnClock,
) -> Result<Option<TextureAsset>> {
    if texture.user_id != user_id {
        return Ok(None);
    }
    // The owner lock precedes the asset row lock, the order every owner-level
    // wardrobe write uses (uploads, bound-asset collection, library copies),
    // so this update cannot interleave with one of them at the wardrobe's
    // `(user_id, fingerprint)` index while its rewrite below is in flight.
    if crate::db::repository::account_profile_repo::lock_by_id(db, user_id)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    // Lock the asset row before touching referencing rows: under PostgreSQL
    // READ COMMITTED a concurrent submission that inserted an uncommitted
    // published round is invisible to the DELETE below until this lock
    // waits for it — after the wait, the delete sees the new round and the
    // visibility switch withdraws it instead of orphaning a published round
    // on a private texture.
    let Some(texture) = lock_by_id(db, texture.id).await? else {
        return Ok(None);
    };
    let now = clock.now(&texture)?;
    let mut active: minecraft_texture::ActiveModel = texture.into_row().texture.into();
    if let Some(texture_model) = input.texture_model {
        active.texture_model = Set(texture_model);
    }
    if let Some(visibility) = input.visibility {
        active.visibility = Set(visibility);
        if visibility == MinecraftTextureVisibility::Private {
            // Leaving the wardrobe's public surface also withdraws the
            // library entry (resetting to the never-submitted state).
            texture_library_round::Entity::update_many()
                .col_expr(
                    texture_library_round::Column::Status,
                    sea_orm::sea_query::Expr::value(MinecraftTextureLibraryRoundStatus::Withdrawn),
                )
                .filter(texture_library_round::Column::TextureId.eq(active.id.clone().unwrap()))
                .filter(texture_library_round::Column::Status.is_in([
                    MinecraftTextureLibraryRoundStatus::PendingReview,
                    MinecraftTextureLibraryRoundStatus::Published,
                ]))
                .exec(db)
                .await
                .map_aster_err(AsterError::database_operation)?;
        }
    }
    active.updated_at = Set(now);
    let row = active
        .update(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    let updated = attach_blob(db, row).await?;
    if input.texture_model.is_some() {
        // The model is part of the wardrobe fingerprint; a collision with
        // another entry of the owner fails with a classified
        // `UniqueConstraint` error.
        crate::db::repository::wardrobe_item_repo::refresh_fingerprint(db, &updated).await?;
    }
    Ok(Some(updated))
}

/// Locks the texture row for the rest of the caller's transaction
/// (`SELECT ... FOR UPDATE` on PostgreSQL/MySQL; a plain read on SQLite,
/// where the single-writer model provides the same serialization). Blocks
/// concurrent rows referencing this asset via foreign-key checks (e.g. a
/// wardrobe entry insert) until the transaction commits. Returns `None`
/// when the id is unknown.
pub async fn lock_by_id<C: InTransaction>(
    db: &C,
    id: i64,
) -> Result<Option<Locked<'_, TextureAsset>>> {
    let Some(texture) = MinecraftTexture::find()
        .filter(minecraft_texture::Column::Id.eq(id))
        .one_for_update(db)
        .await
        .map_aster_err(AsterError::database_operation)?
        .into_option()
    else {
        return Ok(None);
    };
    let asset = attach_blob(db, (*texture).clone()).await?;
    Ok(Some(texture.map(|_| asset)))
}

/// Deletes any texture asset row by id for administrative cleanup, returning
/// the removed record.
///
/// Returns `None` when the id is unknown. Does not check ownership: callers
/// must first remove every row referencing the asset (wardrobe entry,
/// library entry, profile bindings).
/// Deletion gateway: call this only from `services::texture::deletion` (the CI
/// guardrail enforces it), which owns the referencing-row cleanup and cache
/// invalidation side effects. Deleting the row and releasing its blob
/// reference are two statements, so it takes a transaction.
pub(crate) async fn delete_by_id_admin(
    db: &impl aster_forge_db::transaction::InTransaction,
    id: i64,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Option<TextureAsset>> {
    let Some(texture) = find_by_id(db, id).await? else {
        return Ok(None);
    };
    texture
        .texture
        .clone()
        .delete(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    if !super::texture_blob_repo::decrement_ref_count(db, texture.blob_id, now).await? {
        return Err(AsterError::internal_error(
            "texture blob reference underflow",
        ));
    }
    Ok(Some(texture))
}

fn texture_keyword_condition(keyword: &str) -> Condition {
    let normalized = keyword.to_ascii_lowercase();
    let mut condition = Condition::any()
        .add(
            minecraft_texture::Column::BlobId.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(texture_blob::Column::Id)
                    .from(texture_blob::Entity)
                    .cond_where(
                        Condition::any()
                            .add(texture_blob::Column::Hash.contains(keyword))
                            .add(texture_blob::Column::MimeType.contains(keyword)),
                    )
                    .to_owned(),
            ),
        )
        .add(
            minecraft_texture::Column::Id.in_subquery(
                sea_orm::sea_query::Query::select()
                    .column(wardrobe_item::Column::TextureId)
                    .from(wardrobe_item::Entity)
                    .and_where(wardrobe_item::Column::DisplayName.contains(keyword))
                    .to_owned(),
            ),
        );

    if normalized == MinecraftTextureType::Skin.as_str() {
        condition =
            condition.add(minecraft_texture::Column::TextureType.eq(MinecraftTextureType::Skin));
    }
    if normalized == MinecraftTextureType::Cape.as_str() {
        condition =
            condition.add(minecraft_texture::Column::TextureType.eq(MinecraftTextureType::Cape));
    }
    if normalized == MinecraftTextureModel::Default.as_str() {
        condition = condition
            .add(minecraft_texture::Column::TextureModel.eq(MinecraftTextureModel::Default));
    }
    if normalized == MinecraftTextureModel::Slim.as_str() {
        condition =
            condition.add(minecraft_texture::Column::TextureModel.eq(MinecraftTextureModel::Slim));
    }

    condition
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "Test-only code: assertions index freshly built rows, JSON bodies and fixture buffers with known shapes; string fixtures are ASCII constants sliced at literal offsets."
)]
mod tests {
    use super::{CreateMinecraftTexture, create, list_all, list_by_hash};
    use crate::db::repository::texture_blob_repo;
    use aster_yggdrasil_model::entities::minecraft_texture;
    use aster_yggdrasil_model::types::{
        user::UserRole,
        yggdrasil::{MinecraftTextureModel, MinecraftTextureType, MinecraftTextureVisibility},
    };
    use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter};

    /// A migrated test state and the account that owns the textures.
    async fn state_and_owner() -> (crate::runtime::AppState, i64) {
        let state = crate::runtime::test_support::setup_state().await;
        let owner = crate::runtime::test_support::create_account(
            &state,
            "texture-owner",
            "texture-repo-owner@example.test",
            UserRole::User,
        )
        .await;
        (state, owner.id())
    }

    async fn blob(db: &sea_orm::DatabaseConnection, hash: &str) -> i64 {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        texture_blob_repo::create(
            db,
            texture_blob_repo::CreateTextureBlob {
                hash,
                storage_key: &format!("{}/{hash}.png", &hash[..2]),
                mime_type: "image/png",
                file_size: 4,
            },
            now,
        )
        .await
        .unwrap()
        .id
    }

    fn texture_input(user_id: i64, blob_id: i64) -> CreateMinecraftTexture {
        CreateMinecraftTexture {
            user_id,
            texture_type: MinecraftTextureType::Skin,
            blob_id,
            width: 64,
            height: 64,
            texture_model: MinecraftTextureModel::Default,
            visibility: MinecraftTextureVisibility::Private,
        }
    }

    #[tokio::test]
    async fn ranked_reload_keeps_the_listing_filters_and_rank_order() {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        let (state, user_id) = state_and_owner().await;
        let db = state.writer_db().clone();
        let shared = blob(&db, "ee55").await;
        let mut ids = Vec::new();
        for visibility in [
            MinecraftTextureVisibility::Public,
            MinecraftTextureVisibility::Public,
            MinecraftTextureVisibility::Public,
        ] {
            let asset = aster_forge_db::transaction::with_transaction(&db, async |txn| {
                create(
                    txn,
                    CreateMinecraftTexture {
                        visibility,
                        ..texture_input(user_id, shared)
                    },
                    now,
                )
                .await
            })
            .await
            .unwrap();
            ids.push(asset.id);
        }
        // The ranking read selected these in this order; then the middle
        // one was made private before the assets were loaded.
        let ranked = vec![ids[2], ids[1], ids[0]];
        let mut private: minecraft_texture::ActiveModel =
            minecraft_texture::Entity::find_by_id(ids[1])
                .one(&db)
                .await
                .unwrap()
                .unwrap()
                .into();
        private.visibility = sea_orm::Set(MinecraftTextureVisibility::Private);
        private.update(&db).await.unwrap();

        let public_only = minecraft_texture::Entity::find()
            .filter(minecraft_texture::Column::Visibility.eq(MinecraftTextureVisibility::Public));
        let loaded = super::load_ranked_assets(&db, public_only, &ranked)
            .await
            .unwrap()
            .iter()
            .map(|asset| asset.id)
            .collect::<Vec<_>>();
        assert_eq!(loaded, vec![ids[2], ids[0]]);
    }

    #[tokio::test]
    async fn listings_join_each_asset_with_its_blob() {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        let (state, user_id) = state_and_owner().await;
        let db = state.writer_db().clone();
        let shared = blob(&db, "aa11").await;
        let other = blob(&db, "bb22").await;
        let mut expected = Vec::new();
        for blob_id in [shared, other, shared, shared] {
            let asset = aster_forge_db::transaction::with_transaction(&db, async |txn| {
                create(txn, texture_input(user_id, blob_id), now).await
            })
            .await
            .unwrap();
            expected.push((asset.id, blob_id));
        }

        let listed = list_all(&db).await.unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|asset| (asset.id, asset.blob.id))
                .collect::<Vec<_>>(),
            expected
        );
        for asset in &listed {
            assert_eq!(asset.texture.blob_id, asset.blob.id);
            assert_eq!(asset.hash, asset.blob.hash);
            assert_eq!(asset.storage_key, asset.blob.storage_key);
        }
        assert_eq!(list_by_hash(&db, "aa11").await.unwrap().len(), 3);
        assert_eq!(list_by_hash(&db, "bb22").await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn create_on_retired_blob_is_a_retryable_conflict() {
        let now = crate::runtime::clock::system_clock()
            .now_unlocked(aster_forge_db::clock::WaitBound::NoLock)
            .expect("the system clock should read");
        let (state, user_id) = state_and_owner().await;
        let db = state.writer_db().clone();

        let claimed = blob(&db, "cc33").await;
        assert!(
            texture_blob_repo::claim_cleanup(&db, claimed, now)
                .await
                .unwrap()
        );
        let error = aster_forge_db::transaction::with_transaction(&db, async |txn| {
            create(txn, texture_input(user_id, claimed), now).await
        })
        .await
        .unwrap_err();
        assert_eq!(
            error.database_error_kind(),
            Some(aster_forge_db::DatabaseErrorKind::SerializationFailure)
        );

        assert!(
            texture_blob_repo::delete_claimed(&db, claimed)
                .await
                .unwrap()
        );
        let error = aster_forge_db::transaction::with_transaction(&db, async |txn| {
            create(txn, texture_input(user_id, claimed), now).await
        })
        .await
        .unwrap_err();
        assert_eq!(
            error.database_error_kind(),
            Some(aster_forge_db::DatabaseErrorKind::SerializationFailure)
        );

        // An unpublished reservation is caller misuse, not a lost race.
        let reserved = texture_blob_repo::reserve_upload(
            &db,
            texture_blob_repo::CreateTextureBlob {
                hash: "dd44",
                storage_key: "dd/dd44/0.png",
                mime_type: "image/png",
                file_size: 4,
            },
            now,
        )
        .await
        .unwrap();
        let error = aster_forge_db::transaction::with_transaction(&db, async |txn| {
            create(txn, texture_input(user_id, reserved.id), now).await
        })
        .await
        .unwrap_err();
        assert_eq!(error.database_error_kind(), None);
        assert_eq!(error.status_code(), actix_web::http::StatusCode::NOT_FOUND);
    }
}
