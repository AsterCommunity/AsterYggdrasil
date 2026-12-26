//! Make "one wardrobe entry per user and texture fingerprint" a database
//! invariant.
//!
//! Until now the rule was enforced only by application code: uploads and
//! library copies lock the owner and look the fingerprint up first, while the
//! legacy-binding registration task did neither. This migration adds
//! `wardrobe_items.fingerprint` (`{texture_type}:{texture_model}:{hash}` of
//! the collected asset, maintained by the repository on every write) and a
//! unique index on `(user_id, fingerprint)`, so concurrent writers converge
//! on one entry through the constraint instead of call order.
//!
//! Existing duplicates are grandfathered, not merged: within each duplicate
//! group the entry of the lowest texture id (the one fingerprint lookups
//! already resolve to) keeps its fingerprint, the others store NULL, which
//! every supported backend treats as distinct in a unique index. Merging
//! would have to fold display names, tags, library rounds, reports, and
//! profile bindings of independent assets into one, which a schema
//! migration cannot do without losing user-visible data. Grandfathered
//! entries keep working exactly as before; every entry written after this
//! migration carries a fingerprint and is held to the constraint.

use aster_forge_db_migration::ddl::binary_key;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{DatabaseBackend, Statement};

#[derive(DeriveMigrationName)]
pub struct Migration;

const FINGERPRINT_INDEX: &str = "idx_wardrobe_items_user_fingerprint";

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // The index is created last, so its presence proves the backfill and
        // grandfathering finished (MySQL commits each DDL statement on its
        // own, so a failed run may resume with the column already present).
        // Re-running the backfill under the index could trip it mid-update.
        if manager
            .has_index("wardrobe_items", FINGERPRINT_INDEX)
            .await?
        {
            return Ok(());
        }
        if !manager.has_column("wardrobe_items", "fingerprint").await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(WardrobeItems::Table)
                        .add_column(
                            binary_key(manager.get_database_backend(), "fingerprint", 96).null(),
                        )
                        .to_owned(),
                )
                .await?;
        }
        backfill_fingerprints(manager).await?;
        grandfather_duplicates(manager).await?;
        manager
            .create_index(
                Index::create()
                    .name(FINGERPRINT_INDEX)
                    .table(WardrobeItems::Table)
                    .col(WardrobeItems::UserId)
                    .col(WardrobeItems::Fingerprint)
                    .unique()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager
            .has_index("wardrobe_items", FINGERPRINT_INDEX)
            .await?
        {
            manager
                .drop_index(
                    Index::drop()
                        .name(FINGERPRINT_INDEX)
                        .table(WardrobeItems::Table)
                        .to_owned(),
                )
                .await?;
        }
        if manager.has_column("wardrobe_items", "fingerprint").await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(WardrobeItems::Table)
                        .drop_column(WardrobeItems::Fingerprint)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden)]
enum WardrobeItems {
    Table,
    UserId,
    Fingerprint,
}

/// Fills every entry's fingerprint from its asset and the asset's blob. Must
/// match `wardrobe_item_repo::wardrobe_fingerprint`.
async fn backfill_fingerprints(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let backend = manager.get_database_backend();
    // MySQL treats `||` as logical OR unless PIPES_AS_CONCAT is set.
    let fingerprint = match backend {
        DatabaseBackend::MySql => "CONCAT(t.texture_type, ':', t.texture_model, ':', b.hash)",
        DatabaseBackend::Postgres | DatabaseBackend::Sqlite | _ => {
            "t.texture_type || ':' || t.texture_model || ':' || b.hash"
        }
    };
    manager
        .get_connection()
        .execute_raw(Statement::from_string(
            backend,
            format!(
                "UPDATE wardrobe_items SET fingerprint = (\
                   SELECT {fingerprint} FROM minecraft_textures t \
                   JOIN minecraft_texture_blobs b ON b.id = t.blob_id \
                   WHERE t.id = wardrobe_items.texture_id)"
            ),
        ))
        .await?;
    Ok(())
}

/// Clears the fingerprint of every entry that duplicates an entry of the same
/// user with a lower texture id. The derived table materializes the ids first:
/// MySQL rejects a subquery that reads the table being updated (error 1093).
async fn grandfather_duplicates(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let backend = manager.get_database_backend();
    manager
        .get_connection()
        .execute_raw(Statement::from_string(
            backend,
            "UPDATE wardrobe_items SET fingerprint = NULL WHERE id IN (\
               SELECT id FROM (\
                 SELECT later.id AS id FROM wardrobe_items later \
                 JOIN wardrobe_items earlier \
                   ON earlier.user_id = later.user_id \
                  AND earlier.fingerprint = later.fingerprint \
                  AND earlier.texture_id < later.texture_id\
               ) duplicates\
             )"
            .to_string(),
        ))
        .await?;
    Ok(())
}
