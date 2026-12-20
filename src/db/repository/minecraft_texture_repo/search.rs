//! Ranked search slices over filtered texture listings.
//!
//! Discipline for ranked cursors: a value the cursor seeks by must be a
//! stored column before anything compares against it. Materialize the
//! expression in a derived table (as `fetch_search_slice` does), then filter
//! and order on that column. MySQL evaluates `MATCH ... AGAINST` per
//! occurrence without promising the same value twice — even within one
//! statement — so a seek that repeats the rank expression next to its select
//! list can disagree with itself about the same row, silently skipping pages.
//! PostgreSQL and SQLite happen to agree with themselves, which is exactly
//! why the flat shape passed everywhere but MySQL for so long.

use super::TextureAsset;
use super::TextureListPosition;
use super::asset::load_assets;
use crate::errors::{AsterError, MapAsterErr, Result};
use aster_forge_api::{CursorPage, PageLimit};
use aster_yggdrasil_model::entities::minecraft_texture::{self, Entity as MinecraftTexture};
use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, ExprTrait, Order, PaginatorTrait, QueryFilter,
    QuerySelect, QueryTrait, Select,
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
///
/// The rank expression is evaluated exactly once per row, inside a derived
/// table; the seek filter and the ordering read that stored value. Repeating
/// the expression in the seek (as the flat query used to) makes MySQL
/// evaluate its embedded `MATCH ... AGAINST` subqueries per occurrence, and
/// different occurrences of the same expression disagree on the same row —
/// a row ranked 2 in one copy evaluates 0 in another, so the cursor seek
/// drops or reorders rows and a page walk loses entries.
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
    // The ranking read: the listing's filters plus the match, each row once.
    let matched = base.filter(exprs.matched.clone());
    let total = matched
        .clone()
        .count(db)
        .await
        .map_aster_err(AsterError::database_operation)?;
    let inner = matched
        .select_only()
        .column(minecraft_texture::Column::Id)
        .column(minecraft_texture::Column::UpdatedAt)
        .expr_as(exprs.rank, "texture_rank")
        .into_query();

    let ranked = Alias::new("texture_search_ranked");
    let rank = Expr::col((ranked.clone(), Alias::new("texture_rank")));
    let updated_at = Expr::col((ranked.clone(), Alias::new("updated_at")));
    let id = Expr::col((ranked.clone(), Alias::new("id")));
    let mut query = Query::select();
    query
        .from_subquery(inner, ranked)
        .expr(id.clone())
        .expr(updated_at.clone())
        .expr(rank.clone());
    if let Some(after) = after {
        let rank_value = after.rank.ok_or_else(|| {
            AsterError::validation_error("a search cursor must carry the relevance rank")
        })?;
        query.cond_where(
            Condition::any()
                .add(rank.clone().lt(rank_value))
                .add(
                    Condition::all()
                        .add(rank.clone().eq(rank_value))
                        .add(updated_at.clone().lt(after.updated_at)),
                )
                .add(
                    Condition::all()
                        .add(rank.clone().eq(rank_value))
                        .add(updated_at.clone().eq(after.updated_at))
                        .add(id.clone().lt(after.id)),
                ),
        );
    }
    query
        .order_by_expr(rank, Order::Desc)
        .order_by_expr(updated_at, Order::Desc)
        .order_by_expr(id, Order::Desc)
        .limit(limit.overfetch());
    let rows = db
        .query_all(&query)
        .await
        .map_aster_err(AsterError::database_operation)?;
    let ranked = rows
        .into_iter()
        .map(|row| {
            Ok((
                row.try_get_by_index(0)?,
                row.try_get_by_index(1)?,
                row.try_get_by_index(2)?,
            ))
        })
        .collect::<Result<Vec<(i64, DateTime<Utc>, i64)>>>()?;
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
