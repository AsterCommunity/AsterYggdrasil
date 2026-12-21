//! Drop `minecraft_textures.visibility` — publicness is expressed solely by
//! the library round.
//!
//! The column predates the library round: it promised that `public` textures
//! are served to other players, but the serving judgment (binding or
//! Published round) never read it — a `public` unpublished unbound texture
//! answers 404 while a `private` bound one serves normally. Publicness is
//! what a Published round says it is; submission itself is the intent to
//! publish, and every other asset is a private one consumable through
//! bindings.
//!
//! Down restores the column with the `private` default for every row; the
//! previous per-row values are not recoverable (the column carried no
//! serving semantics at removal time, so nothing observable is lost).

use aster_forge_db_migration::ddl::short_text;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum MinecraftTextures {
    Table,
    Visibility,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if !manager
            .has_column("minecraft_textures", "visibility")
            .await?
        {
            return Ok(());
        }
        manager
            .alter_table(
                Table::alter()
                    .table(MinecraftTextures::Table)
                    .drop_column(MinecraftTextures::Visibility)
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager
            .has_column("minecraft_textures", "visibility")
            .await?
        {
            return Ok(());
        }
        manager
            .alter_table(
                Table::alter()
                    .table(MinecraftTextures::Table)
                    .add_column(short_text("visibility", 16).not_null().default("private"))
                    .to_owned(),
            )
            .await
    }
}

#[cfg(test)]
mod tests;
