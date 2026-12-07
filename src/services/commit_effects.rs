//! Yggdrasil's side effects of a write transaction.
//!
//! The transaction boundary itself is Forge's
//! [`aster_forge_db::transaction::with_effects`]: the mutations run in **one**
//! writer transaction, the [`CommitEffects`] collector lives outside the
//! transaction closure, and [`TransactionEffects::finish`] runs with the
//! [`TransactionOutcome`] the boundary observed. Code that participates in a
//! larger operation exposes an `*_on(txn, effects, ..)` form so the caller can
//! compose it into its own transaction instead of committing a fragment early.
//!
//! This module owns what the effects are and how each reacts to the outcome:
//!
//! - cache invalidation (tokens, profile textures properties, profile name
//!   summaries, texture hashes) runs when the commit succeeded **or** its
//!   outcome is unknown (the server may have committed although the client saw
//!   an error), so a committed-but-unreported change never leaves stale cache
//!   entries behind;
//! - physical cleanup (blob deletion) runs only after a confirmed commit; a
//!   rolled back or uncertain transaction keeps the objects, and the persistent
//!   blob lifecycle retries them later.
//!
//! A transaction that is known to have rolled back skips both: nothing was
//! changed, and some invalidations (profile touch) are themselves writes.

use crate::db::ForgeStores;
use crate::runtime::{
    CacheRuntimeState, ClockRuntimeState, DatabaseRuntimeState, TextureStorageRuntimeState,
};
use crate::texture_storage::TextureStore;
use aster_forge_cache::CacheBackend;
use aster_forge_db::transaction::{TransactionEffects, TransactionOutcome};
use aster_forge_utils::time::Clock;
use sea_orm::DatabaseConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Side effects recorded inside a write transaction and applied after it ends.
///
/// Every recorded effect is idempotent, so recording the same key twice or
/// applying an invalidation for a row that did not change is harmless.
pub(crate) struct CommitEffects {
    handles: EffectHandles,
    token_hashes: BTreeSet<String>,
    profile_texture_ids: BTreeSet<i64>,
    profile_names: BTreeSet<String>,
    texture_hashes: BTreeSet<String>,
    blob_cleanups: BTreeMap<i64, &'static str>,
}

/// Owned handles the effects run against once the transaction has ended.
///
/// The collector owns them instead of borrowing the caller's state, so the
/// effect future is `'static` and stays `Send` under the higher-ranked
/// lifetimes of scheduled tasks. Effects run after the transaction, so every
/// database access goes to the writer.
struct EffectHandles {
    cache: Arc<dyn CacheBackend>,
    writer: DatabaseConnection,
    forge_stores: ForgeStores,
    clock: Arc<dyn Clock>,
    texture_storage: Arc<dyn TextureStore>,
}

impl CacheRuntimeState for EffectHandles {
    fn cache(&self) -> &Arc<dyn CacheBackend> {
        &self.cache
    }
}

impl ClockRuntimeState for EffectHandles {
    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }
}

impl DatabaseRuntimeState for EffectHandles {
    fn writer_db(&self) -> &DatabaseConnection {
        &self.writer
    }

    fn reader_db(&self) -> &DatabaseConnection {
        &self.writer
    }

    fn forge_stores(&self) -> &ForgeStores {
        &self.forge_stores
    }
}

impl TextureStorageRuntimeState for EffectHandles {
    fn texture_storage(&self) -> &Arc<dyn TextureStore> {
        &self.texture_storage
    }
}

impl CommitEffects {
    /// Starts an empty collector whose effects run against `state`'s cache,
    /// writer database, and texture storage.
    pub(crate) fn new<S>(state: &S) -> Self
    where
        S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState,
    {
        Self {
            handles: EffectHandles {
                cache: Arc::clone(state.cache()),
                writer: state.writer_db().clone(),
                forge_stores: state.forge_stores().clone(),
                clock: Arc::clone(state.clock()),
                texture_storage: Arc::clone(state.texture_storage()),
            },
            token_hashes: BTreeSet::new(),
            profile_texture_ids: BTreeSet::new(),
            profile_names: BTreeSet::new(),
            texture_hashes: BTreeSet::new(),
            blob_cleanups: BTreeMap::new(),
        }
    }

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
}

impl TransactionEffects for CommitEffects {
    async fn finish(self, outcome: TransactionOutcome) {
        if !outcome.may_have_committed() {
            return;
        }
        let state = &self.handles;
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
        if !outcome.is_committed() {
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
