//! Move the mail outbox into Forge's `aster_forge_mail_outbox`.
//!
//! Before the copy, two kinds of legacy rows are deleted from the product's
//! own `mail_outbox` (Forge's import copies every row it finds, and Forge's
//! table is never written here):
//!
//! - **`processing` rows.** A row claimed by an instance the upgrade stopped
//!   may or may not have reached the SMTP server. Resetting it could send the
//!   mail twice, so it is dropped (the release notes recommend upgrading in
//!   a maintenance window, with the outbox drained).
//! - **Unsent link mail** (`register_activation`, `password_reset`,
//!   `contact_change_confirmation` and `user_invitation` rows still `pending`
//!   or in `retry`). The adoption discards every contact verification token and
//!   every pending invitation (#178), so such a mail could only deliver a dead
//!   link; and the account flows now store the link's whole URL in the payload
//!   (AsterForge #773), which a legacy row (a bare token) does not have. Users
//!   ask for the link again; administrators send the invitations again.
//!
//! Every other row is imported with its id, status, attempt count, next
//! attempt and payload: `pending` and `retry` mail is still delivered, with
//! its attempts counted; `sent` and `failed` rows are history and are never
//! sent again. The deletion is one statement that commits on its own; if the import then fails, a
//! rerun finds nothing more to delete and retries the import.

use aster_forge_mail::legacy::{
    MAIL_OUTBOX_STATUS_COLUMN, MAIL_OUTBOX_TABLE, MAIL_OUTBOX_TEMPLATE_CODE_COLUMN,
};
use sea_orm_migration::prelude::*;

/// The product's template codes of the mails that carry a link the adoption ends.
const LINK_TEMPLATES: [&str; 4] = [
    "register_activation",
    "password_reset",
    "contact_change_confirmation",
    "user_invitation",
];

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The legacy rows the import must not carry over, as the module describes.
pub(crate) fn dropped_rows() -> DeleteStatement {
    let status = Expr::col(Alias::new(MAIL_OUTBOX_STATUS_COLUMN));
    #[expect(
        clippy::disallowed_methods,
        reason = "frozen migration history: this write runs alone under the migration lock, so no concurrent writer can interleave (AsterForge #543)"
    )]
    Query::delete()
        .from_table(Alias::new(MAIL_OUTBOX_TABLE))
        .cond_where(
            Cond::any().add(status.clone().eq("processing")).add(
                Cond::all()
                    .add(
                        Expr::col(Alias::new(MAIL_OUTBOX_TEMPLATE_CODE_COLUMN))
                            .is_in(LINK_TEMPLATES),
                    )
                    .add(status.is_in(["pending", "retry"])),
            ),
        )
        .to_owned()
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        if manager.has_table(MAIL_OUTBOX_TABLE).await? {
            // One statement: atomic on every backend.
            manager.get_connection().execute(&dropped_rows()).await?;
        }
        aster_forge_mail::legacy::import().run(manager).await?;
        Ok(())
    }

    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration(
            "the mail outbox import is one-way; restore a pre-upgrade backup".to_owned(),
        ))
    }
}
