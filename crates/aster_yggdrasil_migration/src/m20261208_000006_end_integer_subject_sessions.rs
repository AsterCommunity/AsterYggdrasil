//! Ends every stored refresh session.
//!
//! Tokens are now issued with the account's public id as their subject; every token issued
//! before carried the integer user id and is refused. The stored sessions were all issued with
//! that subject, so they are deleted instead of staying listed until they expire. Users sign in
//! again. Irreversible: the sessions are gone.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .exec_stmt(Query::delete().from_table(AuthSessions::Table).to_owned())
            .await
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "deleted refresh sessions cannot be restored".to_owned(),
        ))
    }
}

#[derive(DeriveIden)]
enum AuthSessions {
    Table,
}
