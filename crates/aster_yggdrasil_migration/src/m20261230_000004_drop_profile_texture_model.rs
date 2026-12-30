//! Drop the per-profile `texture_model` and `uploadable_textures` columns.
//!
//! `texture_model` always stored `default` and no product path read it: a
//! profile's skin-arm metadata comes from its bound skin texture.
//! `uploadable_textures` snapshotted the global `yggdrasil_allow_skin_upload` /
//! `yggdrasil_allow_cape_upload` switches at creation time; upload checks and
//! the Yggdrasil `uploadableTextures` property now read those switches live, so
//! a profile row keeps no copy.
//!
//! Reversible: the old columns had finite defaults, so down restores them with
//! `default` and `skin,cape`.

use aster_forge_db_migration::ddl::short_text;
use sea_orm_migration::prelude::*;

const TABLE: &str = "minecraft_profiles";
const TEXTURE_MODEL: &str = "texture_model";
const UPLOADABLE_TEXTURES: &str = "uploadable_textures";
const DEFAULT_MODEL: &str = "default";
const DEFAULT_UPLOADABLE_TEXTURES: &str = "skin,cape";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager.has_column(TABLE, TEXTURE_MODEL).await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(MinecraftProfiles::Table)
                        .drop_column(MinecraftProfiles::TextureModel)
                        .to_owned(),
                )
                .await?;
        }
        if manager.has_column(TABLE, UPLOADABLE_TEXTURES).await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(MinecraftProfiles::Table)
                        .drop_column(MinecraftProfiles::UploadableTextures)
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager.has_column(TABLE, TEXTURE_MODEL).await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(MinecraftProfiles::Table)
                        .add_column(
                            short_text(TEXTURE_MODEL, 16)
                                .not_null()
                                .default(DEFAULT_MODEL),
                        )
                        .to_owned(),
                )
                .await?;
        }
        if !manager.has_column(TABLE, UPLOADABLE_TEXTURES).await? {
            manager
                .alter_table(
                    Table::alter()
                        .table(MinecraftProfiles::Table)
                        .add_column(
                            short_text(UPLOADABLE_TEXTURES, 64)
                                .not_null()
                                .default(DEFAULT_UPLOADABLE_TEXTURES),
                        )
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}

#[derive(DeriveIden)]
enum MinecraftProfiles {
    Table,
    TextureModel,
    UploadableTextures,
}

#[cfg(test)]
mod tests;
