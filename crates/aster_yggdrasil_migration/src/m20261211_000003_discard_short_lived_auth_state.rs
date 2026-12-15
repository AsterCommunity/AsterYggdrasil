//! Drops the short-lived legacy auth state whose job Forge's account kernel now does, without
//! importing it, and voids the legacy invitations.
//!
//! - `auth_sessions` (panel sessions). Forge has no session import, and an imported session could
//!   not be honoured: the account import moves every `session_version` on by one, so a session
//!   issued before the upgrade is stale by design, and from the adoption on a token's `sub` is the
//!   account's public id, signed only by Forge's session store from a row it wrote. Every user
//!   signs in again with a password (or a passkey); nothing about the account changes.
//! - `contact_verification_tokens` (activation, email change and password reset links). Forge's
//!   changelog: products' contact verification tokens are discarded at the adoption, not
//!   imported. Outstanding links stop working and users ask for new ones: an account awaiting
//!   activation asks for the activation mail again (it is never marked verified by this), an
//!   email change in progress is started again (the import cleared `pending_email`), a password
//!   reset is asked for again. A mail still queued with such a link carries a dead link.
//! - `external_auth_login_flows` and `external_auth_email_verification_flows` (external sign-ins
//!   in progress), through Forge's `external::store::legacy::{login_flows, pending_flows}`
//!   `discard`: those sign-ins start again.
//! - `user_invitations` is dropped, and with it every invitation not yet accepted: invitations
//!   are Forge's (`aster_forge_auth_invitations`, AF #747) and Forge has no invitation import. A
//!   legacy invitation's address is not part of the account import and may differ in case or form
//!   from the canonical address, and its link is a legacy token Forge never issued. The number of
//!   pending invitations voided is logged at INFO; administrators send them again. Accepted ones
//!   are history only: their accounts were imported like any other.
//!
//! It runs after the account import, so a refused import leaves all of it in place for the
//! previous release. Each step is idempotent. Irreversible: `down` refuses.
//!
//! TODO(1.0): part of the adoption of Forge's account table; remove when the history is squashed
//! into a baseline that starts after the adoption (0.1.0).

use aster_forge_auth::external::store::legacy;
use sea_orm_migration::prelude::*;
use sea_orm_migration::sea_orm::ConnectionTrait as _;

/// The legacy tables dropped without a Forge helper (Forge has no legacy mapping for them).
pub(crate) const DROPPED: [&str; 2] = ["auth_sessions", "contact_verification_tokens"];

/// The legacy invitations table, dropped after its pending rows are counted.
pub(crate) const INVITATIONS: &str = "user_invitations";

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in DROPPED {
            manager
                .drop_table(
                    Table::drop()
                        .table(Alias::new(table))
                        .if_exists()
                        .to_owned(),
                )
                .await?;
        }
        legacy::login_flows().discard(manager).await?;
        legacy::pending_flows().discard(manager).await?;
        if manager.has_table(INVITATIONS).await? {
            let pending = Query::select()
                .expr(Expr::col(Asterisk).count())
                .from(Alias::new(INVITATIONS))
                .and_where(Expr::col(Alias::new("status")).eq("pending"))
                .to_owned();
            let voided: i64 = match manager.get_connection().query_one(&pending).await? {
                Some(row) => row.try_get_by_index(0)?,
                None => 0,
            };
            manager
                .drop_table(Table::drop().table(Alias::new(INVITATIONS)).to_owned())
                .await?;
            tracing::info!(
                voided,
                "voided the invitations not yet accepted; administrators send them again"
            );
        }
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "discarding the legacy auth state is irreversible; restore a pre-upgrade backup"
                .to_owned(),
        ))
    }
}
