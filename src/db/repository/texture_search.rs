//! Text search conditions over textures: wardrobe display name, tag names, and
//! the uploader's username and profile display name.
//!
//! The query is matched as one case-insensitive substring (a phrase, not
//! separate words) against each field. Per backend the match reads the
//! database-maintained indexes from migration
//! `m20261201_000001_texture_search_indexes`:
//!
//! - SQLite: FTS5 trigram `MATCH` on a quoted phrase for queries of three or
//!   more characters; shorter queries (and `user_profiles.display_name`, which
//!   has no FTS table) use `LOWER(column) LIKE`, whose case folding is
//!   ASCII-only.
//! - PostgreSQL: `ILIKE '%q%'`, accelerated by the `pg_trgm` GIN indexes for
//!   three or more characters.
//! - MySQL: ngram `MATCH ... AGAINST` in boolean mode on a quoted phrase for
//!   queries of three or more letters and digits only; anything else uses
//!   `LOWER(column) LIKE`. Case and accent sensitivity follow the column
//!   collation.
//!
//! Wildcards and quotes in the query are always literal (escaped `LIKE`
//! patterns, quoted FTS phrases, bound parameters). These conditions only
//! select candidates; callers apply visibility and moderation filters.

use aster_forge_db::search_query::{
    escape_like_query, lower_like_condition, mysql_boolean_mode_query, sqlite_fts_match_condition,
    sqlite_match_query,
};
use aster_yggdrasil_migration::texture_search::{
    SQLITE_TEXTURE_TAG_NAME, SQLITE_USER_USERNAME, SQLITE_WARDROBE_DISPLAY_NAME,
};
use aster_yggdrasil_model::entities::{
    minecraft_texture, minecraft_texture_tag, minecraft_texture_tag_binding, user, user_profile,
    wardrobe_item,
};
use sea_orm::sea_query::{Expr, IntoColumnRef, Query, SimpleExpr, extension::postgres::PgExpr};
use sea_orm::{ColumnTrait, Condition, DbBackend, ExprTrait};

/// Relevance tier of a display-name match (highest).
pub const DISPLAY_NAME_RANK: i64 = 3;
/// Relevance tier of a tag-name match.
pub const TAG_RANK: i64 = 2;
/// Relevance tier of an uploader-name match (lowest).
pub const UPLOADER_RANK: i64 = 1;

/// The match condition and relevance expression for one search query.
#[derive(Debug, Clone)]
pub struct TextureSearchExprs {
    /// True when any searched field matches.
    pub matched: Condition,
    /// The highest matching tier: display name, then tag, then uploader.
    pub rank: SimpleExpr,
}

/// Builds the search condition and relevance expression for `query` on the
/// given backend. `query` must already be trimmed and non-empty.
pub fn texture_search_exprs(backend: DbBackend, query: &str) -> TextureSearchExprs {
    let display_name = minecraft_texture::Column::Id.in_subquery(
        Query::select()
            .column(wardrobe_item::Column::TextureId)
            .from(wardrobe_item::Entity)
            .and_where(column_contains(
                backend,
                wardrobe_item::Column::DisplayName,
                Some((
                    wardrobe_item::Column::Id,
                    SQLITE_WARDROBE_DISPLAY_NAME.virtual_table,
                )),
                query,
            ))
            .to_owned(),
    );
    // One subquery level with a join, not `IN (... IN (...))`: MySQL turns a
    // nested IN into a dependent subquery re-run per binding row, and a
    // FULLTEXT MATCH re-executed that way only matches on its first run.
    let tag = minecraft_texture::Column::Id.in_subquery(
        Query::select()
            .column((
                minecraft_texture_tag_binding::Entity,
                minecraft_texture_tag_binding::Column::TextureId,
            ))
            .from(minecraft_texture_tag_binding::Entity)
            .inner_join(
                minecraft_texture_tag::Entity,
                Expr::col((
                    minecraft_texture_tag::Entity,
                    minecraft_texture_tag::Column::Id,
                ))
                .equals((
                    minecraft_texture_tag_binding::Entity,
                    minecraft_texture_tag_binding::Column::TagId,
                )),
            )
            .and_where(column_contains(
                backend,
                (
                    minecraft_texture_tag::Entity,
                    minecraft_texture_tag::Column::Name,
                ),
                Some((
                    (
                        minecraft_texture_tag::Entity,
                        minecraft_texture_tag::Column::Id,
                    ),
                    SQLITE_TEXTURE_TAG_NAME.virtual_table,
                )),
                query,
            ))
            .to_owned(),
    );
    let uploader = Expr::expr(
        minecraft_texture::Column::UserId.in_subquery(
            Query::select()
                .column(user::Column::Id)
                .from(user::Entity)
                .and_where(column_contains(
                    backend,
                    user::Column::Username,
                    Some((user::Column::Id, SQLITE_USER_USERNAME.virtual_table)),
                    query,
                ))
                .to_owned(),
        ),
    )
    .or(minecraft_texture::Column::UserId.in_subquery(
        Query::select()
            .column(user_profile::Column::UserId)
            .from(user_profile::Entity)
            .and_where(column_contains(
                backend,
                user_profile::Column::DisplayName,
                None::<(user_profile::Column, &str)>,
                query,
            ))
            .to_owned(),
    ));

    let rank = Expr::case(display_name.clone(), Expr::val(DISPLAY_NAME_RANK))
        .case(tag.clone(), Expr::val(TAG_RANK))
        .case(uploader.clone(), Expr::val(UPLOADER_RANK))
        .finally(Expr::val(0_i64))
        .into();
    TextureSearchExprs {
        matched: Condition::any().add(display_name).add(tag).add(uploader),
        rank,
    }
}

/// "`column` contains `query`" on one table. `sqlite_fts` names the row id
/// column and the FTS5 table mirroring `column`, when there is one.
fn column_contains<C, I>(
    backend: DbBackend,
    column: C,
    sqlite_fts: Option<(I, &str)>,
    query: &str,
) -> SimpleExpr
where
    C: IntoColumnRef + Copy,
    I: IntoColumnRef + Copy,
{
    match backend {
        // PostgreSQL's default LIKE escape character is the backslash the
        // pattern is escaped with.
        DbBackend::Postgres => Expr::col(column).ilike(format!("%{}%", escape_like_query(query))),
        DbBackend::MySql => match mysql_boolean_mode_query(query) {
            Some(boolean_query) => Expr::cust_with_exprs(
                "MATCH(?) AGAINST (? IN BOOLEAN MODE)",
                [Expr::col(column), Expr::val(boolean_query)],
            ),
            None => lower_like_condition(column, query),
        },
        DbBackend::Sqlite => match (sqlite_fts, sqlite_match_query(query)) {
            (Some((id_column, fts_table)), Some(match_query)) => {
                sqlite_fts_match_condition(id_column, fts_table, &match_query)
            }
            _ => lower_like_condition(column, query),
        },
        _ => lower_like_condition(column, query),
    }
}

#[cfg(test)]
mod tests {
    use super::texture_search_exprs;
    use sea_orm::DbBackend;
    use sea_orm::sea_query::{MysqlQueryBuilder, PostgresQueryBuilder, Query, SqliteQueryBuilder};

    fn render(backend: DbBackend, query: &str) -> String {
        let exprs = texture_search_exprs(backend, query);
        let statement = Query::select()
            .expr(exprs.rank)
            .from(aster_yggdrasil_model::entities::minecraft_texture::Entity)
            .cond_where(exprs.matched)
            .to_owned();
        match backend {
            DbBackend::Sqlite => statement.to_string(SqliteQueryBuilder),
            DbBackend::Postgres => statement.to_string(PostgresQueryBuilder),
            _ => statement.to_string(MysqlQueryBuilder),
        }
    }

    #[test]
    fn sqlite_uses_the_fts_tables_for_long_queries_and_like_otherwise() {
        let sql = render(DbBackend::Sqlite, "dragon");
        for table in [
            "wardrobe_items_search_fts",
            "minecraft_texture_tags_search_fts",
            "users_search_fts",
        ] {
            assert!(sql.contains(table), "{table} missing from {sql}");
        }
        assert!(sql.contains("MATCH"), "{sql}");
        // user_profiles has no FTS table on SQLite.
        assert!(sql.contains(r#"LOWER("display_name") LIKE"#), "{sql}");

        let short = render(DbBackend::Sqlite, "dr");
        assert!(!short.contains("MATCH"), "{short}");
        assert!(!short.contains("_search_fts"), "{short}");
    }

    #[test]
    fn postgres_uses_escaped_ilike_on_every_field() {
        let sql = render(DbBackend::Postgres, "50%_off");
        assert_eq!(sql.matches("ILIKE").count(), 4 * 2, "{sql}");
        // Wildcards arrive escaped with PostgreSQL's default escape character.
        assert!(sql.contains(r"ILIKE E'%50\\%\\_off%'"), "{sql}");
    }

    #[test]
    fn mysql_uses_match_against_only_for_plain_long_queries() {
        let sql = render(DbBackend::MySql, "dragon");
        assert!(sql.contains("MATCH(`display_name`) AGAINST"), "{sql}");
        assert!(
            sql.contains("MATCH(`minecraft_texture_tags`.`name`) AGAINST"),
            "{sql}"
        );
        // The tag match is one join level deep, never a nested IN that MySQL
        // would re-run as a dependent subquery.
        assert!(sql.contains("INNER JOIN `minecraft_texture_tags`"), "{sql}");
        assert!(
            !sql.contains("IN (SELECT `id` FROM `minecraft_texture_tags`"),
            "{sql}"
        );
        assert!(sql.contains("MATCH(`username`) AGAINST"), "{sql}");

        let punctuated = render(DbBackend::MySql, "red-dragon");
        assert!(!punctuated.contains("MATCH("), "{punctuated}");
        assert!(punctuated.contains("LIKE"), "{punctuated}");
    }

    #[test]
    fn rank_orders_display_name_over_tag_over_uploader() {
        let sql = render(DbBackend::Sqlite, "dragon");
        let display_name = sql.find("THEN 3").expect("display name tier");
        let tag = sql.find("THEN 2").expect("tag tier");
        let uploader = sql.find("THEN 1").expect("uploader tier");
        assert!(display_name < tag && tag < uploader, "{sql}");
        assert!(sql.contains("ELSE 0"), "{sql}");
    }
}
