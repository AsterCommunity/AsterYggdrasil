//! The migrated schema matches the SeaORM entities, in both directions: for every product
//! entity, the columns of the table the migrations create equal the columns the entity maps
//! (the AsterDrive `schema_drift` shape), and the set of tables the migrations create equals
//! the known table surface — every product entity plus the Forge-owned tables the product's
//! migrations assemble. A migration that drifted from its entity, an entity without its
//! migration, and a migration table no entity maps fail here with both sides named, instead
//! of at the first CLI database migration or runtime query.
//!
//! Scope: product entities and the Forge table list only. Forge-owned tables' schema is
//! covered by Forge's own tests. The companion unit test
//! (`src/cli/commands/database_migration/plan/tests.rs`) pins `PRODUCT_TABLE_ORDER` to the
//! entity surface, so a new entity added here but not to the plan — or the reverse — fails
//! on its own assertion.

#[macro_use]
mod common;

use std::collections::BTreeSet;

use aster_yggdrasil_model::entities::{
    account_profile, auth_session_extra, external_auth_provider, minecraft_profile,
    minecraft_profile_texture, minecraft_texture, minecraft_texture_report, minecraft_texture_tag,
    minecraft_texture_tag_binding, passkey, texture_blob, texture_library_round, user_ban,
    user_ban_event, user_group, user_operator_scope, wardrobe_item, yggdrasil_session_extra,
    yggdrasil_session_forward_server,
};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, EntityName, EntityTrait, IdenStatic, Iterable,
    Statement,
};

#[derive(Debug)]
struct EntitySchema {
    table_name: &'static str,
    columns: BTreeSet<&'static str>,
}

macro_rules! entity_schema {
    ($entity:path) => {{
        type Entity = $entity;
        EntitySchema {
            table_name: Entity::default().table_name(),
            columns: <Entity as EntityTrait>::Column::iter()
                .map(|column| column.as_str())
                .collect(),
        }
    }};
}

// FIXME: ⚠️ When adding an entity, add it to this list and to `PRODUCT_TABLE_ORDER`
// (`src/cli/commands/database_migration/plan.rs`, asserted by `plan/tests.rs`). An entity
// missing here escapes the schema drift check; one missing from the plan escapes the CLI
// database migration's copy, which refuses to run on a source holding unlisted tables.
/// Enumerate current entities so drift checks cover the complete migrated schema.
fn all_entity_schemas() -> Vec<EntitySchema> {
    vec![
        entity_schema!(account_profile::Entity),
        entity_schema!(auth_session_extra::Entity),
        entity_schema!(external_auth_provider::Entity),
        entity_schema!(minecraft_profile::Entity),
        entity_schema!(minecraft_profile_texture::Entity),
        entity_schema!(minecraft_texture::Entity),
        entity_schema!(minecraft_texture_report::Entity),
        entity_schema!(minecraft_texture_tag::Entity),
        entity_schema!(minecraft_texture_tag_binding::Entity),
        entity_schema!(passkey::Entity),
        entity_schema!(texture_blob::Entity),
        entity_schema!(texture_library_round::Entity),
        entity_schema!(user_ban::Entity),
        entity_schema!(user_ban_event::Entity),
        entity_schema!(user_group::Entity),
        entity_schema!(user_operator_scope::Entity),
        entity_schema!(wardrobe_item::Entity),
        entity_schema!(yggdrasil_session_extra::Entity),
        entity_schema!(yggdrasil_session_forward_server::Entity),
    ]
}

async fn database_columns(
    db: &DatabaseConnection,
    table_name: &str,
) -> Result<BTreeSet<String>, sea_orm::DbErr> {
    let backend = db.get_database_backend();
    let rows = match backend {
        DbBackend::Sqlite => {
            let table_name = quote_sqlite_identifier(table_name);
            db.query_all_raw(Statement::from_string(
                backend,
                format!("PRAGMA table_info({table_name})"),
            ))
            .await?
        }
        DbBackend::Postgres => {
            let table_name = sql_string_literal(table_name);
            db.query_all_raw(Statement::from_string(
                backend,
                format!(
                    "SELECT column_name \
                     FROM information_schema.columns \
                     WHERE table_schema = 'public' AND table_name = {table_name} \
                     ORDER BY ordinal_position"
                ),
            ))
            .await?
        }
        DbBackend::MySql => {
            let table_name = sql_string_literal(table_name);
            db.query_all_raw(Statement::from_string(
                backend,
                format!(
                    "SELECT column_name \
                     FROM information_schema.columns \
                     WHERE table_schema = DATABASE() AND table_name = {table_name} \
                     ORDER BY ordinal_position"
                ),
            ))
            .await?
        }
        other => panic!("unsupported test database backend for schema drift check: {other:?}"),
    };

    let column_index = if backend == DbBackend::Sqlite { 1 } else { 0 };
    rows.into_iter()
        .map(|row| row.try_get_by_index::<String>(column_index))
        .collect()
}

fn quote_sqlite_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

fn sql_string_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn format_set<T>(values: T) -> String
where
    T: IntoIterator,
    T::Item: std::fmt::Display,
{
    values
        .into_iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

async fn database_tables(db: &DatabaseConnection) -> Result<BTreeSet<String>, sea_orm::DbErr> {
    let backend = db.get_database_backend();
    let sql = match backend {
        DbBackend::Sqlite => {
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'"
                .to_owned()
        }
        DbBackend::Postgres => {
            "SELECT table_name FROM information_schema.tables WHERE table_schema = 'public'"
                .to_owned()
        }
        DbBackend::MySql => "SELECT table_name FROM information_schema.tables \
                             WHERE table_schema = DATABASE()"
            .to_owned(),
        other => panic!("unsupported test database backend for schema drift check: {other:?}"),
    };
    let rows = db
        .query_all_raw(Statement::from_string(backend, sql))
        .await?;
    rows.into_iter()
        .map(|row| row.try_get_by_index::<String>(0))
        .collect()
}

#[actix_web::test]
async fn test_entity_columns_match_migrated_database_schema() {
    let state = common::setup().await;
    let db = state.writer_db();
    let mut mismatches = Vec::new();

    for entity in all_entity_schemas() {
        let actual = database_columns(db, entity.table_name)
            .await
            .unwrap_or_else(|err| panic!("failed to inspect table {}: {err}", entity.table_name));
        let expected = entity
            .columns
            .iter()
            .map(|column| (*column).to_string())
            .collect::<BTreeSet<_>>();

        if actual != expected {
            let missing = expected.difference(&actual).collect::<Vec<_>>();
            let extra = actual.difference(&expected).collect::<Vec<_>>();
            mismatches.push(format!(
                "{}: missing=[{}], extra=[{}]",
                entity.table_name,
                format_set(missing),
                format_set(extra)
            ));
        }
    }

    assert!(
        mismatches.is_empty(),
        "migration/entity schema drift detected:\n{}",
        mismatches.join("\n")
    );

    // The table set itself is compared in both directions: a migration that creates a
    // table no entity maps, or an entity whose table the migrations never create, fails
    // here instead of at the first CLI database migration run.
    let mut expected_tables: BTreeSet<String> = all_entity_schemas()
        .into_iter()
        .map(|entity| entity.table_name.to_string())
        .collect();
    let forge_tables = aster_yggdrasil_migration::forge_migrations()
        .tables()
        .unwrap_or_else(|err| panic!("the forge migration tables should assemble: {err}"));
    expected_tables.extend(forge_tables.into_iter().map(str::to_string));
    expected_tables.extend(known_migration_artifact_tables(db.get_database_backend()));

    let actual_tables = database_tables(db)
        .await
        .unwrap_or_else(|err| panic!("failed to list the migrated tables: {err}"));
    let missing = expected_tables
        .difference(&actual_tables)
        .collect::<Vec<_>>();
    let unexpected = actual_tables
        .difference(&expected_tables)
        .collect::<Vec<_>>();
    assert!(
        missing.is_empty() && unexpected.is_empty(),
        "the migrated table set and the known table surface diverged: \
         missing=[{}], unexpected=[{}]",
        format_set(missing),
        format_set(unexpected)
    );
}

/// The sealed storage shape of `yggdrasil_session_extras.client_token` (#244): the column takes
/// the envelope's size class (`large_text`) on the backends that enforce a length, so a sealing
/// regression that shrank it back fails here; that stored values are envelopes, not plaintext,
/// is pinned by the upgrade test in the migration crate and the client-token integration test.
#[actix_web::test]
async fn test_client_token_column_has_the_envelope_size_class() {
    let state = common::setup().await;
    let db = state.writer_db();
    let backend = db.get_database_backend();
    let declared = match backend {
        sea_orm::DbBackend::Sqlite => {
            let rows = db
                .query_all_raw(sea_orm::Statement::from_string(
                    backend,
                    "PRAGMA table_info(yggdrasil_session_extras)".to_owned(),
                ))
                .await
                .unwrap();
            rows.into_iter()
                .map(|row| {
                    // PRAGMA table_info: (cid, name, type, notnull, dflt_value, pk).
                    (
                        row.try_get_by_index::<String>(1).unwrap(),
                        row.try_get_by_index::<String>(2).unwrap(),
                    )
                })
                .find(|(name, _)| name == "client_token")
                .map(|(_, declared)| declared)
                .expect("the client_token column exists")
        }
        sea_orm::DbBackend::Postgres | sea_orm::DbBackend::MySql => {
            let qualified = if backend == sea_orm::DbBackend::Postgres {
                "table_schema = 'public'"
            } else {
                "table_schema = DATABASE()"
            };
            let rows = db
                .query_all_raw(sea_orm::Statement::from_string(
                    backend,
                    format!(
                        "SELECT data_type FROM information_schema.columns \
                         WHERE {qualified} AND table_name = 'yggdrasil_session_extras' \
                         AND column_name = 'client_token'"
                    ),
                ))
                .await
                .unwrap();
            rows.into_iter()
                .next()
                .expect("the client_token column exists")
                .try_get_by_index::<String>(0)
                .unwrap()
        }
        other => panic!("unsupported test database backend: {other:?}"),
    };
    let expected = match backend {
        sea_orm::DbBackend::Sqlite => "varchar(255)", // declared, never enforced there
        sea_orm::DbBackend::Postgres => "text",
        sea_orm::DbBackend::MySql => "mediumtext",
        other => unreachable!("unsupported test database backend: {other:?}"),
    };
    assert_eq!(
        declared, expected,
        "the client token column must keep the sealed envelope's size class"
    );
}

/// Tables a released migration legitimately leaves behind: the two migration histories
/// the run itself writes, the SQLite FTS5 shadow tables the texture search indexes spawn
/// (derived from the search table constants, never hardcoded), and the backfill marker
/// m20261129 persists so an interrupted import can resume (the CLI migration plan
/// allowlists the same marker). A genuinely orphaned table still fails the assertion.
fn known_migration_artifact_tables(backend: DbBackend) -> BTreeSet<String> {
    let mut known: BTreeSet<String> = [
        "seaql_migrations",
        aster_forge_db_migration::FORGE_MIGRATION_TABLE,
        "m20261129_stage",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();

    // FTS5 spawns the virtual table itself plus one shadow table per suffix for each
    // search index; all six appear in sqlite_master as type='table' on SQLite and only
    // there — a PostgreSQL/MySQL migration run never sees them, so the expectation is
    // declared per backend. Listing them here is what keeps the guard honest about them.
    if backend == DbBackend::Sqlite {
        for base in [
            aster_yggdrasil_migration::texture_search::SQLITE_WARDROBE_DISPLAY_NAME.virtual_table,
            aster_yggdrasil_migration::texture_search::SQLITE_TEXTURE_TAG_NAME.virtual_table,
        ] {
            known.insert(base.to_owned());
            for suffix in ["_config", "_content", "_data", "_docsize", "_idx"] {
                known.insert(format!("{base}{suffix}"));
            }
        }
    }
    known
}
