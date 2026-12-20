//! Ranked search slices over filtered texture listings.

use super::TextureAsset;
use super::TextureListPosition;
use super::asset::load_assets;
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_api::{CursorPage, PageLimit};
use aster_yggdrasil_model::entities::minecraft_texture::{self, Entity as MinecraftTexture};
use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, ExprTrait, Order, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect, Select,
};

/// Loads the assets of `ids` in that order through the listing's own filtered
/// query (without the search match), so a row that stopped passing the
/// listing filters (made private, left the library, deleted) between the
/// ranking read and this one drops out of the page instead of being returned
/// unfiltered. Callers that need both reads
/// consistent run them in one read snapshot.
pub(super) async fn load_ranked_assets<C: ConnectionTrait>(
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
pub(super) async fn fetch_search_slice<C: ConnectionTrait>(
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
    let exprs = crate::db::repository::texture_search::texture_search_exprs(
        db.get_database_backend(),
        search,
    );
    // The reload below keeps the listing filters (ownership,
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
