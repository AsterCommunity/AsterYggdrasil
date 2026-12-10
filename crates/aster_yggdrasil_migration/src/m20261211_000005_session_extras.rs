//! Yggdrasil's per-session extras beside Forge's session table (`aster_forge_auth_sessions`),
//! and the end of the legacy launcher token table.
//!
//! Forge's session store owns every session row: the panel's (a signed access and refresh pair)
//! and the launchers' (an opaque bearer token, the Yggdrasil `accessToken`). What only Yggdrasil
//! knows about a session lives in two tables keyed by the session's `sid`, each with a foreign
//! key into the session table that is `ON DELETE CASCADE` (Forge's cleanup deletes ended rows,
//! and `Sessions::connect` refuses to start on any other delete action):
//!
//! - `auth_session_extras`: a panel session's client address, user agent and last activity, for
//!   the device list.
//! - `yggdrasil_session_extras`: a launcher session's `clientToken`, its selected Minecraft
//!   profile (`SET NULL` when the profile is deleted, as before) and when a profile rename
//!   temporarily invalidated it, plus its client address and user agent.
//!
//! `yggdrasil_tokens` is dropped without an import. Forge has no bearer session import, and the
//! account import moved every account's session version on by one, so no launcher token issued
//! before the upgrade could be honoured: every launcher signs in again (`authenticate`). Revoked
//! and expired tokens are gone with the table; a temporarily invalidated token does not come back
//! as a valid one.
//!
//! Runs after the account import and reshape (`m20261211_000002`..`000004`), which ended every
//! legacy session. Irreversible: `down` refuses.
//!
//! TODO(1.0): the drop of `yggdrasil_tokens` is part of the adoption of Forge's session table;
//! remove it when the history is squashed into a baseline that starts after the adoption
//! (0.1.0).

use aster_forge_auth::SESSIONS_TABLE;
use aster_forge_db_migration::ddl::{binary_key, timestamp};
use sea_orm_migration::prelude::*;

/// The panel session extras table.
pub(crate) const AUTH_SESSION_EXTRAS: &str = "auth_session_extras";
/// The launcher session extras table.
pub(crate) const YGGDRASIL_SESSION_EXTRAS: &str = "yggdrasil_session_extras";
/// The legacy launcher token table, dropped.
pub(crate) const LEGACY_YGGDRASIL_TOKENS: &str = "yggdrasil_tokens";

/// The session id's length in Forge's session table (`binary_key(.., 64)`); a foreign key needs
/// the same type and, on MySQL, the same collation.
const SESSION_ID_LEN: u32 = 64;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let backend = manager.get_database_backend();
        manager
            .drop_table(
                Table::drop()
                    .table(Alias::new(LEGACY_YGGDRASIL_TOKENS))
                    .if_exists()
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(Alias::new(AUTH_SESSION_EXTRAS))
                    .if_not_exists()
                    .col(
                        binary_key(backend, "session_id", SESSION_ID_LEN)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("user_agent"))
                            .string_len(512)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("ip_address"))
                            .string_len(128)
                            .null(),
                    )
                    .col(timestamp(backend, "last_seen_at").not_null())
                    .foreign_key(&mut session_key(AUTH_SESSION_EXTRAS))
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(Alias::new(YGGDRASIL_SESSION_EXTRAS))
                    .if_not_exists()
                    .col(
                        binary_key(backend, "session_id", SESSION_ID_LEN)
                            .not_null()
                            .primary_key(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("client_token"))
                            .string_len(255)
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("selected_profile_id"))
                            .big_integer()
                            .null(),
                    )
                    .col(timestamp(backend, "temporarily_invalidated_at").null())
                    .col(
                        ColumnDef::new(Alias::new("user_agent"))
                            .string_len(512)
                            .null(),
                    )
                    .col(
                        ColumnDef::new(Alias::new("ip_address"))
                            .string_len(128)
                            .null(),
                    )
                    .foreign_key(&mut session_key(YGGDRASIL_SESSION_EXTRAS))
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_yggdrasil_session_extras_selected_profile")
                            .from(
                                Alias::new(YGGDRASIL_SESSION_EXTRAS),
                                Alias::new("selected_profile_id"),
                            )
                            .to(Alias::new("minecraft_profiles"), Alias::new("id"))
                            .on_delete(ForeignKeyAction::SetNull),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("idx_yggdrasil_session_extras_selected_profile")
                    .table(Alias::new(YGGDRASIL_SESSION_EXTRAS))
                    .col(Alias::new("selected_profile_id"))
                    .if_not_exists()
                    .to_owned(),
            )
            .await
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the launcher token reset is irreversible; restore a pre-upgrade backup".to_owned(),
        ))
    }
}

/// The extras row's key into Forge's session table: deleted with the session.
fn session_key(table: &'static str) -> ForeignKeyCreateStatement {
    ForeignKey::create()
        .name(format!("fk_{table}_session"))
        .from(Alias::new(table), Alias::new("session_id"))
        .to(Alias::new(SESSIONS_TABLE), Alias::new("id"))
        .on_delete(ForeignKeyAction::Cascade)
        .to_owned()
}
