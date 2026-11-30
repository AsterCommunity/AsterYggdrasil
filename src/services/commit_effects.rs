//! Transaction boundary with deferred post-commit side effects.
//!
//! Multi-step writes that also invalidate caches or release physical objects
//! share one failure model:
//!
//! 1. The database mutations run inside **one** writer transaction. Code that
//!    participates in a larger operation exposes an `*_on(txn, effects, ..)`
//!    form so the caller can compose it into its own transaction instead of
//!    committing a fragment early.
//! 2. While mutating, the code records what must happen afterwards in
//!    [`CommitEffects`]. The collector lives **outside** the transaction
//!    closure, so the recorded effects survive every outcome.
//! 3. After the transaction ends, [`with_commit_effects`] applies them:
//!    - cache invalidation runs when the commit succeeded **or** its outcome
//!      is unknown (the server may have committed although the client saw an
//!      error), so a committed-but-unreported change never leaves stale cache
//!      entries behind;
//!    - physical cleanup (object deletion) runs only after a confirmed commit;
//!      a rolled back or uncertain transaction keeps the objects, and the
//!      persistent blob lifecycle retries them later.
//!
//! A transaction that is known to have rolled back skips both: nothing was
//! changed, and some invalidations (profile touch) are themselves writes.

use crate::errors::Result;
use crate::runtime::{CacheRuntimeState, DatabaseRuntimeState, TextureStorageRuntimeState};
use std::collections::{BTreeMap, BTreeSet};

/// Side effects recorded inside a write transaction and applied after it ends.
///
/// Every recorded effect is idempotent, so recording the same key twice or
/// applying an invalidation for a row that did not change is harmless.
#[derive(Debug, Default)]
pub(crate) struct CommitEffects {
    token_hashes: BTreeSet<String>,
    profile_texture_ids: BTreeSet<i64>,
    profile_names: BTreeSet<String>,
    texture_hashes: BTreeSet<String>,
    blob_cleanups: BTreeMap<i64, &'static str>,
}

impl CommitEffects {
    /// Evicts cached Yggdrasil access tokens by hash.
    pub(crate) fn invalidate_tokens<I>(&mut self, hashes: I)
    where
        I: IntoIterator<Item = String>,
    {
        self.token_hashes.extend(hashes);
    }

    /// Evicts a profile's cached textures property and bumps its row version.
    pub(crate) fn invalidate_profile_textures(&mut self, profile_id: i64) {
        self.profile_texture_ids.insert(profile_id);
    }

    /// Evicts the cached name → profile summary lookup.
    pub(crate) fn invalidate_profile_name(&mut self, name: &str) {
        self.profile_names.insert(name.to_owned());
    }

    /// Evicts the hash → blob lookup and the hash-keyed byte cache.
    pub(crate) fn invalidate_texture_hash(&mut self, hash: &str) {
        self.texture_hashes.insert(hash.to_owned());
    }

    /// Releases a blob generation's object once the commit is confirmed, if no
    /// asset references it anymore. Uncertain commits leave the generation to
    /// the persistent cleanup sweep.
    pub(crate) fn cleanup_blob_after_commit(&mut self, blob_id: i64, reason: &'static str) {
        self.blob_cleanups.entry(blob_id).or_insert(reason);
    }

    async fn apply<S>(self, state: &S, outcome: CommitOutcome)
    where
        S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
    {
        if outcome == CommitOutcome::RolledBack {
            return;
        }
        if !self.token_hashes.is_empty() {
            let hashes = self.token_hashes.into_iter().collect::<Vec<_>>();
            crate::services::yggdrasil::session_flow::invalidate_token_cache_hashes(state, &hashes)
                .await;
        }
        for name in &self.profile_names {
            crate::services::yggdrasil::session_flow::invalidate_profile_name_summary_cache(
                state, name,
            )
            .await;
        }
        for profile_id in self.profile_texture_ids {
            crate::services::texture::invalidate_profile_texture_caches(state, profile_id).await;
        }
        for hash in &self.texture_hashes {
            crate::services::texture::invalidate_texture_hash_caches(state, hash).await;
        }
        if outcome != CommitOutcome::Committed {
            if !self.blob_cleanups.is_empty() {
                tracing::warn!(
                    blob_count = self.blob_cleanups.len(),
                    "commit outcome unknown; blob cleanup deferred to the maintenance sweep"
                );
            }
            return;
        }
        for (blob_id, reason) in self.blob_cleanups {
            crate::services::texture::cleanup_texture_blob_if_unreferenced(state, blob_id, reason)
                .await;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommitOutcome {
    Committed,
    Unknown,
    RolledBack,
}

impl CommitOutcome {
    fn of<T>(result: &Result<T>) -> Self {
        match result {
            Ok(_) => Self::Committed,
            Err(error) if error.database_commit_outcome_is_unknown() => Self::Unknown,
            Err(_) => Self::RolledBack,
        }
    }
}

/// Runs `operation` in one writer transaction and applies the effects it
/// recorded according to the transaction outcome (see the module docs).
///
/// The original error, including [`crate::errors::AsterError::DatabaseCommitOutcomeUnknown`],
/// is returned unchanged after the effects ran.
pub(crate) async fn with_commit_effects<S, T, F>(state: &S, operation: F) -> Result<T>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
    F: AsyncFnOnce(&sea_orm::DatabaseTransaction, &mut CommitEffects) -> Result<T>,
{
    let mut effects = CommitEffects::default();
    let result = aster_forge_db::transaction::with_transaction(
        state.writer_db(),
        async |txn| -> Result<T> { operation(txn, &mut effects).await },
    )
    .await;
    effects.apply(state, CommitOutcome::of(&result)).await;
    result
}

#[cfg(test)]
mod tests {
    use super::{CommitOutcome, Result};
    use crate::errors::AsterError;

    #[test]
    fn commit_outcome_classifies_success_unknown_and_rollback() {
        let ok: Result<()> = Ok(());
        assert_eq!(CommitOutcome::of(&ok), CommitOutcome::Committed);

        let unknown: Result<()> = Err(AsterError::database_commit_outcome_unknown(
            "connection closed during commit",
            None,
        ));
        assert_eq!(CommitOutcome::of(&unknown), CommitOutcome::Unknown);

        let rolled_back: Result<()> = Err(AsterError::database_operation("constraint failed"));
        assert_eq!(CommitOutcome::of(&rolled_back), CommitOutcome::RolledBack);
    }
}
