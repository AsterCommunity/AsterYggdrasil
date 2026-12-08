//! What the product's verification links mean on top of Forge's one-time tokens: the
//! purposes and the shared account-row lock. Lifetimes and cooldown periods come from the
//! runtime policy as Forge's types.

use aster_forge_auth::verification::VerificationPurpose;
use aster_forge_db::lock::Locked;
use aster_forge_db::transaction::InTransaction;
use aster_forge_utils::reverse_dns::ReverseDns;
use aster_yggdrasil_model::entities::user;

use crate::api::error_code::AsterErrorCode;
use crate::db::repository::user_repo;
use crate::errors::{AsterError, Result};

/// Account activation after registration. A persistence contract: renaming it orphans every
/// outstanding link.
pub const REGISTER_ACTIVATION: VerificationPurpose = VerificationPurpose::new(ReverseDns::new(
    "com.astercosm.yggdrasil.register-activation",
));
/// Password reset.
pub const PASSWORD_RESET: VerificationPurpose =
    VerificationPurpose::new(ReverseDns::new("com.astercosm.yggdrasil.password-reset"));
/// Email change; the token's target is the address the confirmation writes.
pub const CONTACT_CHANGE: VerificationPurpose =
    VerificationPurpose::new(ReverseDns::new("com.astercosm.yggdrasil.contact-change"));

/// Whole seconds of a cooldown's remaining wait, for `Retry-After`.
pub(super) fn retry_after_seconds(retry_after: std::time::Duration) -> u64 {
    retry_after.as_secs().max(1)
}

/// Locks the user row inside the caller's transaction and requires an active
/// account. Missing and inactive accounts both report `AuthUserDisabled`. The
/// returned witness is what the caller reads its clock with.
pub(super) async fn lock_active_user<C: InTransaction>(
    txn: &C,
    user_id: i64,
) -> Result<Locked<'_, user::Model>> {
    user_repo::lock_by_id(txn, user_id)
        .await?
        .filter(|locked| locked.status.is_active())
        .ok_or_else(|| {
            AsterError::auth_forbidden_code(AsterErrorCode::AuthUserDisabled, "user is disabled")
        })
}

/// Maps a failed write of a confirmed address to `users.email`. Its unique index is the one
/// arbiter of ownership: a unique violation, classified structurally, means another account
/// confirmed the address first, and the caller is asked to choose another one. Every other
/// failure keeps its database classification.
pub(super) fn map_confirmed_email_write_error(error: sea_orm::DbErr) -> AsterError {
    let error = AsterError::from(error);
    if error.database_error_kind() == Some(aster_forge_db::DatabaseErrorKind::UniqueConstraint) {
        return super::super::shared::email_already_exists_error();
    }
    error
}
