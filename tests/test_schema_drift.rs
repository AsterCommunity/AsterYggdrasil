//! The migrated schema matches the SeaORM entities: for every product entity, the columns of
//! the table the migrations create equal the columns the entity maps (the AsterDrive
//! `schema_drift` shape). A table or column that appears on only one side — a migration that
//! drifted from its entity, or an entity without its migration — fails here with both sides
//! named, instead of at the first CLI database migration or runtime query.
//!
//! Scope: product entities only. Forge-owned tables enter the CLI copy plan through
//! `aster_yggdrasil_migration::forge_migrations().tables()` and their schema is covered by
//! Forge's own tests. The companion unit test
//! (`src/cli/commands/database_migration/plan/tests.rs`) pins `PRODUCT_TABLE_ORDER` to this
//! same entity surface, so a new entity added here but not to the plan — or the reverse —
//! fails on its own assertion.

#[macro_use]
mod common;

use std::collections::BTreeSet;

use aster_yggdrasil_model::entities::{
    account_profile, auth_session_extra, external_auth_provider, minecraft_profile,
    minecraft_profile_texture, minecraft_texture, minecraft_texture_report, minecraft_texture_tag,
    minecraft_texture_tag_binding, passkey, texture_blob, texture_library_round, user_ban,
    user_ban_event, user_operator_scope, wardrobe_item, yggdrasil_session_extra,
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
}
