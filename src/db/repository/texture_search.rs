//! Text search conditions over textures: wardrobe display name, tag names, and
//! the uploader's username and profile display name.
//!
//! The query is matched as one case-insensitive substring (a phrase, not
//! separate words) against each field. Per backend the match reads the
//! database-maintained indexes from migration
//! `m20261201_000001_texture_search_indexes`:
//!
//! - SQLite: FTS5 trigram `MATCH` on a quoted phrase for queries of three or
//!   more characters; shorter queries (and `account_profiles.display_name`,
//!   which has no FTS table) use `LOWER(column) LIKE`, whose case folding is
//!   ASCII-only.
//! - PostgreSQL: `ILIKE '%q%'`, accelerated by the `pg_trgm` GIN indexes for
//!   three or more characters.
//! - MySQL: ngram `MATCH ... AGAINST` in boolean mode on a quoted phrase for
//!   queries of three or more letters and digits only; anything else uses
//!   `LOWER(column) LIKE`. Case and accent sensitivity follow the column
//!   collation.
//!
//! The uploader's username is matched by Forge's account search instead (a
//! folded substring `LIKE` over the live accounts, on every backend).
//!
//! Wildcards and quotes in the query are always literal (escaped `LIKE`
//! patterns, quoted FTS phrases, bound parameters). These conditions only
//! select candidates; callers apply visibility and moderation filters.

use aster_forge_auth::accounts::{AccountFilter, AccountSearch};
use aster_forge_db::search_query::{
    escape_like_query, lower_like_condition, mysql_boolean_mode_query, sqlite_fts_match_condition,
    sqlite_match_query,
};
use aster_yggdrasil_migration::texture_search::{
    SQLITE_TEXTURE_TAG_NAME, SQLITE_WARDROBE_DISPLAY_NAME,
};
use aster_yggdrasil_model::entities::{
    account_profile, minecraft_texture, minecraft_texture_tag, minecraft_texture_tag_binding,
    wardrobe_item,
};
use sea_orm::sea_query::{Expr, IntoColumnRef, Query, SimpleExpr, extension::postgres::PgExpr};
use sea_orm::{ColumnTrait, Condition, DbBackend};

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
    ///
    /// This expression embeds FULLTEXT `MATCH` subqueries, which MySQL
    /// evaluates per occurrence without promising equal results — never
    /// repeat it inside one statement (seek plus select list). Ranked cursors
    /// materialize it once in a derived table first; see
    /// `minecraft_texture_repo::search` for the shape and the incident.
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
    let tag = minecraft_texture::Column::Id.in_subquery(
        Query::select()
            .column(minecraft_texture_tag_binding::Column::TextureId)
            .from(minecraft_texture_tag_binding::Entity)
            .and_where(
                minecraft_texture_tag_binding::Column::TagId.in_subquery(
                    Query::select()
                        .column(minecraft_texture_tag::Column::Id)
                        .from(minecraft_texture_tag::Entity)
                        .and_where(column_contains(
                            backend,
                            minecraft_texture_tag::Column::Name,
                            Some((
                                minecraft_texture_tag::Column::Id,
                                SQLITE_TEXTURE_TAG_NAME.virtual_table,
                            )),
                            query,
                        ))
                        .to_owned(),
                ),
            )
            .to_owned(),
    );
    // The uploader's username is in Forge's account table: Forge's account search restricts the
    // uploader column to the live accounts whose username contains the query.
    let username = AccountSearch::username(query).map(|search| {
        AccountFilter {
            search: Some(search),
            ..AccountFilter::default()
        }
        .restrict(minecraft_texture::Column::UserId)
    });
    let display_name_of_uploader = minecraft_texture::Column::UserId.in_subquery(
        Query::select()
            .column(account_profile::Column::Id)
            .from(account_profile::Entity)
            .and_where(column_contains(
                backend,
                account_profile::Column::DisplayName,
                None::<(account_profile::Column, &str)>,
                query,
            ))
            .to_owned(),
    );
    let uploader = Condition::any()
        .add_option(username)
        .add(display_name_of_uploader);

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
            DbBackend::MySql | _ => statement.to_string(MysqlQueryBuilder),
        }
    }

    #[test]
    fn sqlite_uses_the_fts_tables_for_long_queries_and_like_otherwise() {
        let sql = render(DbBackend::Sqlite, "dragon");
        for table in [
            "wardrobe_items_search_fts",
            "minecraft_texture_tags_search_fts",
        ] {
            assert!(sql.contains(table), "{table} missing from {sql}");
        }
        assert!(sql.contains("MATCH"), "{sql}");
        // The uploader's username is Forge's account search.
        assert!(sql.contains(aster_forge_auth::ACCOUNTS_TABLE), "{sql}");
        // account_profiles has no FTS table on SQLite.
        assert!(sql.contains(r#"LOWER("display_name") LIKE"#), "{sql}");

        let short = render(DbBackend::Sqlite, "dr");
        assert!(!short.contains("MATCH"), "{short}");
        assert!(!short.contains("_search_fts"), "{short}");
    }

    #[test]
    fn postgres_uses_escaped_ilike_on_every_field() {
        let sql = render(DbBackend::Postgres, "50%_off");
        // Display name, tag and uploader display name, once in the match and once in the rank.
        assert_eq!(sql.matches("ILIKE").count(), 3 * 2, "{sql}");
        // Wildcards arrive escaped with PostgreSQL's default escape character.
        assert!(sql.contains(r"ILIKE E'%50\\%\\_off%'"), "{sql}");
    }

    #[test]
    fn mysql_uses_match_against_only_for_plain_long_queries() {
        let sql = render(DbBackend::MySql, "dragon");
        assert!(sql.contains("MATCH(`display_name`) AGAINST"), "{sql}");
        assert!(sql.contains("MATCH(`name`) AGAINST"), "{sql}");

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
