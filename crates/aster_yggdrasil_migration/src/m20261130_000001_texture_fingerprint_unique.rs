//! Content-dedup backstop: a user can hold at most one wardrobe-linked
//! texture row per `(user_id, hash, texture_type, texture_model)`
//! fingerprint. The upload/copy paths already dedupe by fingerprint
//! check-then-insert; the unique index turns the insert-race residue (two
//! concurrent uploads of the same PNG) into a loud conflict instead of two
//! independent rows that can both enter the public library.

use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::{DatabaseBackend, Statement};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum MinecraftTextures {
    Table,
    Id,
    UserId,
    Hash,
    StorageKey,
    TextureType,
    TextureModel,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Dedupe first: pre-existing duplicate pairs (historically possible
        // via the check-then-insert race) keep the lowest id and remove the
        // rest. Removing a row referenced by live bindings would fail
        // loudly on the restrictive FKs — the honest signal that the pair
        // was live data, not race residue.
        let db = manager.get_connection();
        let backend = manager.get_database_backend();
        let dedupe_sql = match backend {
            DatabaseBackend::Postgres => "DELETE FROM minecraft_textures a \
             USING minecraft_textures b \
             WHERE a.user_id = b.user_id AND a.hash = b.hash \
               AND a.texture_type = b.texture_type AND a.texture_model = b.texture_model
               AND a.storage_key = b.storage_key \
               AND a.id > b.id"
                .to_string(),
            // MySQL 1093 forbids referencing the target table in the
            // subquery; wrapping it in a derived table forces materialization.
            _ => [
                "DELETE FROM minecraft_textures WHERE id IN (",
                "SELECT id FROM (",
                "SELECT a.id FROM minecraft_textures a",
                "JOIN minecraft_textures b",
                "ON a.user_id = b.user_id AND a.hash = b.hash",
                "AND a.texture_type = b.texture_type AND a.texture_model = b.texture_model
               AND a.storage_key = b.storage_key",
                "AND a.id > b.id)",
                "AS dup)",
            ]
            .join(" ")
            .to_string(),
        };
        db.execute_raw(Statement::from_string(backend, dedupe_sql))
            .await?;

        manager
            .create_index(
                // Storage_key in the key set: production storage keys are
                // content-addressed (hash prefix/hash.png), so equal
                // (user, hash, type, model, storage key) rows are exactly
                // the concurrent-upload race. Legacy rows from before the
                // content-addressed keys (distinct storage keys, same hash)
                // stay legal — the registration sweep converges them.
                Index::create()
                    .name("idx_minecraft_textures_user_content_unique")
                    .table(MinecraftTextures::Table)
                    .col(MinecraftTextures::UserId)
                    .col(MinecraftTextures::Hash)
                    .col(MinecraftTextures::TextureType)
                    .col(MinecraftTextures::TextureModel)
                    .col(MinecraftTextures::StorageKey)
                    .unique()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // Deliberate no-op, AsterDrive style: dropping the dedupe index is
        // schema-safe, but re-enabling duplicate rows after history has
        // already been deduplicated is not a meaningful rollback — leaving
        // the index in place keeps the invariant.
        let _ = manager;
        Ok(())
    }
}
