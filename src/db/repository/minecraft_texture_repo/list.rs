//! Filtered texture listings with the shared keyset pagination.

use super::TextureAsset;
use super::asset::load_assets;
use super::conditions::{
    library_published_condition, library_status_condition, texture_keyword_condition,
    wardrobe_membership_condition,
};
use super::search::fetch_search_slice;
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_api::{CursorPage, PageLimit};
use aster_yggdrasil_model::entities::minecraft_texture::{self, Entity as MinecraftTexture};
use aster_yggdrasil_model::entities::texture_library_round;
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureLibraryRoundStatus, MinecraftTextureLibraryStatus, MinecraftTextureType,
    TextureTagSearchMethod,
};
use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Select,
};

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

/// Paginates a user's wardrobe textures with filters, using the shared `(updated_at, id)`
/// keyset cursor, newest first.
///
/// See [`WardrobeTextureListFilter`] for filter semantics and `fetch_texture_list_slice`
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

/// Paginates publicly readable wardrobe textures (published library round)
/// with the same cursor semantics as [`list_by_user_cursor`].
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
        .filter(library_published_condition());
    apply_wardrobe_filter(query, filter)
}

fn admin_library_query(filter: AdminTextureLibraryListFilter) -> Select<MinecraftTexture> {
    let mut query = MinecraftTexture::find().filter(wardrobe_membership_condition());

    if let Some(texture_type) = filter.texture_type {
        query = query.filter(minecraft_texture::Column::TextureType.eq(texture_type));
    }
    if let Some(library_status) = filter.library_status {
        query = query.filter(library_status_condition(library_status));
    }
    if let Some(published) = filter.published {
        // Publicness is the published round: `published` selects textures with
        // one, `!published` selects everything else.
        if published {
            query = query.filter(library_published_condition());
        } else {
            query = query.filter(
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
