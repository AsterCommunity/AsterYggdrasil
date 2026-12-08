//! What the product's verification links mean on top of Forge's one-time tokens: the
//! purposes, the lifetimes and cooldown periods taken from the runtime policy, and the shared
//! account-row lock.

use aster_forge_auth::verification::{
    CooldownPeriod, Lifetime, MAX_COOLDOWN_SECS, MAX_LIFETIME_SECS, VerificationPurpose,
};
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

/// A link lifetime from a runtime TTL, capped at Forge's 30 days.
pub(super) fn link_lifetime(ttl_secs: u64) -> Result<Lifetime> {
    let secs =
        u32::try_from(ttl_secs.clamp(1, u64::from(MAX_LIFETIME_SECS))).unwrap_or(MAX_LIFETIME_SECS);
    Lifetime::from_secs(secs).map_err(AsterError::from)
}

/// A send cooldown from a runtime interval, capped at Forge's one day.
pub(super) fn cooldown_period(interval_secs: u64) -> Result<CooldownPeriod> {
    let secs = u32::try_from(interval_secs.clamp(1, u64::from(MAX_COOLDOWN_SECS)))
        .unwrap_or(MAX_COOLDOWN_SECS);
    CooldownPeriod::from_secs(secs).map_err(AsterError::from)
}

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
