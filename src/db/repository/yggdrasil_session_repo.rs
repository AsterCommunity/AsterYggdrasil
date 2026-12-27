//! Repository of `yggdrasil_session_extras`: a launcher session's Yggdrasil protocol state
//! (`clientToken`, selected profile, temporary invalidation), keyed by the `sid` of its bearer
//! session in Forge's session table and deleted with it. The `clientToken` is stored sealed
//! (`aster_yggdrasil_migration::secrets`), so no plaintext secret is at rest beside the hashed
//! access token.
//!
//! The `accessToken` is Forge's bearer token (`Sessions::issue_bearer_in`, `bearer`,
//! `rotate_bearer_in`, `revoke_bearer_in`, `revoke_bearers_in`), stored only as its hash; whether
//! a session is live is Forge's answer, checked on every request. This table holds nothing that
//! makes a session live: a row whose session ended is deleted by Forge's cleanup.

use crate::errors::{AsterError, Result};
use aster_forge_db::lock::{Locked, LockingSelect};
use aster_forge_db::transaction::InTransaction;
use aster_yggdrasil_migration::secrets::{SealedSecretSubject, SecretKeys};
use aster_yggdrasil_model::entities::yggdrasil_session_extra::{
    self, Entity as YggdrasilSessionExtra,
};
use chrono::{DateTime, Utc};
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QuerySelect, Set,
};

/// A launcher's `clientToken`, sealed for exactly one extras row: [`Self::seal`] is the only
/// constructor, so a plaintext token or another session's envelope cannot reach [`create`] —
/// and the envelope carries the `sid` it is bound to, which [`create`] writes as the row's key.
#[derive(Clone)]
pub struct SealedClientToken {
    session_id: String,
    sealed: String,
}

impl SealedClientToken {
    /// Seals `client_token` with the product master key for the session `session_id`
    /// (`SealedSecretSubject::ClientToken`).
    ///
    /// # Errors
    ///
    /// An internal error when sealing fails. For a constructed key set the
    /// failure is unreachable by construction — recorded here so the branch's
    /// coverage gap is a documented fact, not an oversight: the master key is
    /// validated at construction (printable ASCII, 32–1024 bytes, 8 distinct
    /// bytes), HKDF-SHA256 expansion to 32 bytes and AES-256-GCM key setup
    /// from those derived bytes cannot fail, and every subject's context is a
    /// non-empty constant. The mapping exists so a future crypto change fails
    /// loudly here instead of storing a plaintext token; there is no keyless
    /// state (the configuration refuses to start without a valid master key),
    /// so no test can inject this failure without test-only plumbing in
    /// production code.
    pub fn seal(keys: &SecretKeys, session_id: &str, client_token: &str) -> Result<Self> {
        let sealed = keys
            .seal(
                &SealedSecretSubject::ClientToken {
                    session_id: session_id.to_owned(),
                },
                client_token,
            )
            .map_err(|error| {
                AsterError::internal_error(format!(
                    "sealing the client token of launcher session {session_id} failed: {error}"
                ))
            })?;
        Ok(Self {
            session_id: session_id.to_owned(),
            sealed,
        })
    }

    /// The bearer session's `sid` the envelope is bound to.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The envelope [`create`] stores in the `client_token` column.
    #[must_use]
    pub fn stored_client_token(&self) -> &str {
        &self.sealed
    }
}

impl std::fmt::Debug for SealedClientToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SealedClientToken")
            .field("session_id", &self.session_id)
            .finish_non_exhaustive()
    }
}

/// The extras of a new launcher session, written in the transaction that issued it.
pub struct NewYggdrasilSession<'a> {
    /// The launcher's `clientToken`, sealed for the session it names: both the row's key and
    /// the stored envelope come from it.
    pub sealed_client_token: SealedClientToken,
    /// The profile selected at `authenticate` (the only one the account has), if any.
    pub selected_profile_id: Option<i64>,
    /// The launcher's user agent.
    pub user_agent: Option<&'a str>,
    /// The launcher's client address.
    pub ip_address: Option<&'a str>,
}

/// Inserts the extras of a launcher session Forge has just issued, under its account's lock.
pub async fn create<T: InTransaction>(
    txn: &T,
    session: NewYggdrasilSession<'_>,
) -> Result<yggdrasil_session_extra::Model> {
    yggdrasil_session_extra::ActiveModel {
        session_id: Set(session.sealed_client_token.session_id().to_owned()),
        client_token: Set(session.sealed_client_token.stored_client_token().to_owned()),
        selected_profile_id: Set(session.selected_profile_id),
        temporarily_invalidated_at: Set(None),
        user_agent: Set(session.user_agent.map(str::to_owned)),
        ip_address: Set(session.ip_address.map(str::to_owned)),
    }
    .insert(txn)
    .await
    .map_err(AsterError::from)
}

/// The extras of a live bearer session (`Sessions::bearer` found it); `None` when the session
/// has none, which the protocol treats as an invalid token.
pub async fn find_by_session_id<C: ConnectionTrait>(
    db: &C,
    session_id: &str,
) -> Result<Option<yggdrasil_session_extra::Model>> {
    YggdrasilSessionExtra::find_by_id(session_id.to_owned())
        .one(db)
        .await
        .map_err(AsterError::from)
}

/// Locks a launcher session's extras, after its account's lock (a refresh or a join).
pub async fn lock_by_session_id<'t, T: InTransaction>(
    txn: &'t T,
    session_id: &str,
) -> Result<Option<Locked<'t, yggdrasil_session_extra::Model>>> {
    Ok(YggdrasilSessionExtra::find_by_id(session_id.to_owned())
        .one_for_update(txn)
        .await
        .map_err(AsterError::from)?
        .into_option())
}

/// A refresh's protocol state: the selected profile (kept, or chosen now) and the temporary
/// invalidation lifted. Forge's `rotate_bearer_in` keeps the `sid`, so the row stays the
/// session's.
pub async fn renew<T: InTransaction>(
    txn: &T,
    session_id: &str,
    selected_profile_id: Option<i64>,
) -> Result<()> {
    #[expect(
        clippy::disallowed_methods,
        reason = "a single row by its unique key; nothing to order against another multi-row writer (AsterForge #543)"
    )]
    YggdrasilSessionExtra::update_many()
        .col_expr(
            yggdrasil_session_extra::Column::SelectedProfileId,
            Expr::value(selected_profile_id),
        )
        .col_expr(
            yggdrasil_session_extra::Column::TemporarilyInvalidatedAt,
            Expr::value(Option::<DateTime<Utc>>::None),
        )
        .filter(yggdrasil_session_extra::Column::SessionId.eq(session_id))
        .exec(txn)
        .await
        .map_err(AsterError::from)?;
    Ok(())
}

/// The `sid`s of the launcher sessions that selected `profile_id`, for their revocation
/// (`Sessions::revoke_in`) when the profile is deleted.
pub async fn session_ids_for_profile<C: ConnectionTrait>(
    db: &C,
    profile_id: i64,
) -> Result<Vec<String>> {
    YggdrasilSessionExtra::find()
        .select_only()
        .column(yggdrasil_session_extra::Column::SessionId)
        .filter(yggdrasil_session_extra::Column::SelectedProfileId.eq(profile_id))
        .into_tuple::<String>()
        .all(db)
        .await
        .map_err(AsterError::from)
}

/// Marks every launcher session that selected `profile_id` temporarily invalid (the profile was
/// renamed): `validate` refuses them and `refresh` renews them with the new name. Returns how
/// many.
pub async fn temporarily_invalidate_for_profile<T: aster_forge_db::transaction::InTransaction>(
    txn: &T,
    profile_id: i64,
    now: DateTime<Utc>,
) -> Result<u64> {
    // One statement per key in key order (AsterForge #543): the invalidation and the profile
    // deletion's protocol-state delete both write several rows of this table, so they must take
    // the rows in one order. A session already invalidated stays as it is, checked again under
    // its row lock.
    let updated = aster_forge_db::lock::KeyOrdered::rows(
        YggdrasilSessionExtra::find()
            .filter(yggdrasil_session_extra::Column::SelectedProfileId.eq(profile_id))
            .filter(yggdrasil_session_extra::Column::TemporarilyInvalidatedAt.is_null()),
    )
    .recheck(
        sea_orm::Condition::all()
            .add(yggdrasil_session_extra::Column::TemporarilyInvalidatedAt.is_null()),
    )
    .update(txn, |update| {
        update.col_expr(
            yggdrasil_session_extra::Column::TemporarilyInvalidatedAt,
            Expr::value(Some(now)),
        )
    })
    .await
    .map_err(AsterError::from)?;
    Ok(updated)
}

/// Deletes the protocol state of every launcher session that selected `profile_id` (the profile
/// is being deleted, in this transaction): Forge's sessions stay until they expire, but a session
/// without protocol state is refused on every request, so its token stops at once. Returns how
/// many.
pub async fn delete_for_profile<T: aster_forge_db::transaction::InTransaction>(
    txn: &T,
    profile_id: i64,
) -> Result<u64> {
    // One statement per key in key order (AsterForge #543), matching the rename's
    // invalidation of the same rows.
    let deleted = aster_forge_db::lock::KeyOrdered::rows(
        YggdrasilSessionExtra::find()
            .filter(yggdrasil_session_extra::Column::SelectedProfileId.eq(profile_id)),
    )
    .delete(txn)
    .await
    .map_err(AsterError::from)?;
    Ok(deleted)
}
