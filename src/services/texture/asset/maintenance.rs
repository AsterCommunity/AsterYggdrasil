use crate::db::repository::{minecraft_texture_repo, texture_blob_repo};
use crate::errors::{AsterError, Result};
use crate::runtime::{DatabaseRuntimeState, TextureStorageRuntimeState};
use crate::services::texture::TEXTURE_TRANSACTIONS;
use crate::services::texture::preview::TEXTURE_PREVIEW_STORAGE_PREFIX;
use aster_forge_db::clock::WaitBound;
use aster_yggdrasil_model::types::yggdrasil::MinecraftTextureBlobState;
use std::collections::{HashMap, HashSet};

/// Counters from an orphan texture-blob cleanup sweep over object storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrphanTextureCleanupResult {
    /// Texture-looking blobs found under the texture prefix.
    pub scanned: u64,
    /// Blobs deleted because no `minecraft_texture` row referenced them.
    pub deleted: u64,
    /// Blobs kept because at least one texture row still references them, a
    /// pending moderation report retains them, or an upload is still in flight.
    pub skipped: u64,
    /// Objects or generations whose cleanup failed in this sweep. They stay
    /// recorded (claimed or untracked) and are retried by the next sweep.
    pub failed: u64,
    /// Preview objects deleted because their texture hash has no live
    /// `minecraft_texture` row (the `texture-previews/…` prefix; review
    /// 2026-12-20 m8).
    pub preview_deleted: u64,
}

/// One texture row whose stored object failed a consistency check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureStoreConsistencyIssue {
    /// The `minecraft_texture` row id whose object is inconsistent.
    pub texture_id: i64,
    /// Object-storage key recorded on the texture row.
    pub storage_key: String,
    /// Content hash recorded on the texture row.
    pub hash: String,
    /// Which check the texture failed.
    pub kind: TextureStoreConsistencyIssueKind,
}

/// The two ways a texture row's stored object can be inconsistent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureStoreConsistencyIssueKind {
    /// No object exists at the row's storage key.
    MissingObject,
    /// The object exists but its key does not match the row's content hash
    /// (`<hash[..2]>/<hash>.png` layout).
    HashMismatch,
}

/// Aggregated result of a full texture-store consistency check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureStoreConsistencyReport {
    /// Number of `minecraft_texture` rows examined.
    pub checked: u64,
    /// Rows whose object is missing from storage.
    pub missing: u64,
    /// Rows whose storage key does not match their content hash.
    pub hash_mismatched: u64,
    /// Per-row details for every inconsistency found.
    pub issues: Vec<TextureStoreConsistencyIssue>,
}

/// Deletes texture blobs in object storage that no `minecraft_texture` row
/// references anymore, and returns per-outcome counts.
pub async fn cleanup_orphan_texture_blobs<S>(state: &S) -> Result<OrphanTextureCleanupResult>
where
    S: DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let storage_keys = state.texture_storage().list_keys("").await?;
    let (texture_storage_keys, other_storage_keys): (Vec<_>, Vec<_>) = storage_keys
        .into_iter()
        .partition(|storage_key| is_texture_blob_storage_key(storage_key));
    let preview_storage_keys = other_storage_keys
        .into_iter()
        .filter(|storage_key| is_texture_preview_storage_key(storage_key))
        .collect::<Vec<_>>();
    let mut result = OrphanTextureCleanupResult {
        scanned: aster_forge_utils::numbers::usize_to_u64(
            texture_storage_keys.len(),
            "orphan texture cleanup scanned count",
        )?,
        deleted: 0,
        skipped: 0,
        failed: 0,
        preview_deleted: 0,
    };
    // Generations already handled in the first phase, and whether the first
    // phase counted them as skipped (an upload still in flight).
    let mut visited = HashMap::new();

    // One failing object must not stop the sweep: every failure is logged,
    // counted, and left in place for the next sweep to retry.
    for storage_key in texture_storage_keys {
        match sweep_storage_key(state, &storage_key, &mut visited).await {
            Ok(true) => result.deleted = result.deleted.saturating_add(1),
            Ok(false) => result.skipped = result.skipped.saturating_add(1),
            Err(error) => {
                tracing::warn!(%error, storage_key, "orphan texture object cleanup failed");
                result.failed = result.failed.saturating_add(1);
            }
        }
    }

    // Retry failed deletes and reclaim crashed uploads after the IO budget.
    // No lock: a stale cutoff only reclaims fewer uploads.
    // One hour before now; checked because chrono panics on date overflow.
    let cutoff = state
        .clock()
        .now_unlocked(WaitBound::NoLock)?
        .checked_sub_signed(chrono::Duration::hours(1))
        .ok_or_else(|| AsterError::internal_error("clock value out of representable range"))?;
    for blob in texture_blob_repo::list_all(state.writer_db()).await? {
        let counted_as_skipped = match visited.get(&blob.id) {
            // Attempted (or kept for a live reference) above; a retry in
            // the same sweep would only repeat the outcome.
            Some(false) => continue,
            Some(true) => true,
            None => false,
        };
        match reclaim_blob(state, &blob, cutoff).await {
            Ok(true) => {
                result.deleted = result.deleted.saturating_add(1);
                // The listing above counted this object as skipped while its
                // upload looked in flight; report the sweep's final outcome.
                if counted_as_skipped {
                    result.skipped = result.skipped.saturating_sub(1);
                }
            }
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, blob_id = blob.id, "texture blob generation cleanup failed");
                // One outcome per generation: a failure replaces the earlier
                // in-flight skip.
                if counted_as_skipped {
                    result.skipped = result.skipped.saturating_sub(1);
                }
                result.failed = result.failed.saturating_add(1);
            }
        }
    }
    // Preview objects: the blob-shaped filter above never matched the
    // `texture-previews/…` prefix, so previews of deleted textures used to
    // leak one PNG per preview, unbounded (review 2026-12-20 m8). One
    // failing object must not stop the sweep.
    for storage_key in preview_storage_keys {
        match sweep_preview_storage_key(state, &storage_key).await {
            Ok(true) => result.preview_deleted = result.preview_deleted.saturating_add(1),
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%error, storage_key, "orphan texture preview cleanup failed");
                result.failed = result.failed.saturating_add(1);
            }
        }
    }
    Ok(result)
}

/// First phase for one listed object. Returns `true` when the object was
/// deleted and `false` when it was kept. `visited` records every generation
/// seen, flagged `true` only when it was kept because an upload is still in
/// flight (the second phase may reclaim it once the reservation is stale).
async fn sweep_storage_key<S>(
    state: &S,
    storage_key: &str,
    visited: &mut HashMap<i64, bool>,
) -> Result<bool>
where
    S: DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let Some(blob) = texture_blob_repo::find_by_storage_key(state.writer_db(), storage_key).await?
    else {
        // New uploads persist a reservation before IO and never reuse a
        // generation key, so an untracked key cannot become adopted.
        state.texture_storage().delete(storage_key).await?;
        return Ok(true);
    };
    // An in-flight upload is not an orphan. Timed-out reservations are
    // retired separately with a state/age CAS.
    if blob.state == MinecraftTextureBlobState::Uploading {
        visited.insert(blob.id, true);
        return Ok(false);
    }
    visited.insert(blob.id, false);
    if blob.ref_count != 0 {
        return Ok(false);
    }
    cleanup_blob_generation(state, blob.id).await
}

/// Sweep phase for one listed preview object. Returns `true` when the object
/// was deleted and `false` when its hash is still live. A preview is servable
/// only while some `minecraft_texture` row carries its hash (or the hash is
/// an embedded default skin); once the last row for a hash is gone, every
/// preview object under it is unreachable.
async fn sweep_preview_storage_key<S>(state: &S, storage_key: &str) -> Result<bool>
where
    S: DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let Some(hash) = texture_preview_hash(storage_key) else {
        return Ok(false);
    };
    if crate::services::texture::texture_by_hash(state, &hash)
        .await?
        .is_some()
    {
        return Ok(false);
    }
    if crate::services::texture::builtin::by_hash(&hash).is_some() {
        return Ok(false);
    }
    if crate::db::repository::minecraft_texture_report_repo::hash_has_pending_report(
        state.writer_db(),
        &hash,
    )
    .await?
    {
        return Ok(false);
    }
    state.texture_storage().delete(storage_key).await?;
    Ok(true)
}

fn is_texture_preview_storage_key(storage_key: &str) -> bool {
    texture_preview_hash(storage_key).is_some()
}

fn texture_preview_hash(storage_key: &str) -> Option<String> {
    let rest = storage_key.strip_prefix(TEXTURE_PREVIEW_STORAGE_PREFIX)?;
    let (hash, file_name) = rest.split_once('/')?;
    let valid = hash.len() == 64
        && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        && !file_name.is_empty();
    valid.then(|| hash.to_string())
}

/// Second phase for one recorded generation: unreferenced generations are
/// cleaned up, stale upload reservations are claimed first.
async fn reclaim_blob<S>(
    state: &S,
    blob: &aster_yggdrasil_model::entities::texture_blob::Model,
    cutoff: chrono::DateTime<chrono::Utc>,
) -> Result<bool>
where
    S: DatabaseRuntimeState + TextureStorageRuntimeState,
{
    if blob.ref_count != 0 {
        return Ok(false);
    }
    if blob.state == MinecraftTextureBlobState::Uploading
        && !texture_blob_repo::claim_stale_upload(
            state.writer_db(),
            blob.id,
            cutoff,
            // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
            state.clock().now_unlocked(TEXTURE_TRANSACTIONS)?,
        )
        .await?
    {
        return Ok(false);
    }
    cleanup_blob_generation(state, blob.id).await
}

/// Verifies every stored texture row against object storage: each object must
/// exist and live at the content-addressed key derived from the row's hash.
pub async fn check_texture_storage_consistency<S>(
    state: &S,
) -> Result<TextureStoreConsistencyReport>
where
    S: DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let textures = minecraft_texture_repo::list_all(state.reader_db()).await?;
    let storage_keys = state.texture_storage().list_keys("").await?;
    let storage_key_set = storage_keys.into_iter().collect::<HashSet<_>>();
    let mut report = TextureStoreConsistencyReport {
        checked: aster_forge_utils::numbers::usize_to_u64(
            textures.len(),
            "object storage consistency checked count",
        )?,
        missing: 0,
        hash_mismatched: 0,
        issues: Vec::new(),
    };

    for texture in textures {
        if !storage_key_set.contains(&texture.storage_key) {
            report.missing = report.missing.saturating_add(1);
            report.issues.push(TextureStoreConsistencyIssue {
                texture_id: texture.id,
                storage_key: texture.storage_key,
                hash: texture.hash,
                kind: TextureStoreConsistencyIssueKind::MissingObject,
            });
            continue;
        }

        if !object_storage_key_matches_hash(&texture.storage_key, &texture.hash) {
            report.hash_mismatched = report.hash_mismatched.saturating_add(1);
            report.issues.push(TextureStoreConsistencyIssue {
                texture_id: texture.id,
                storage_key: texture.storage_key,
                hash: texture.hash,
                kind: TextureStoreConsistencyIssueKind::HashMismatch,
            });
        }
    }

    Ok(report)
}

fn object_storage_key_matches_hash(storage_key: &str, hash: &str) -> bool {
    let Some(prefix) = hash.get(..2) else {
        return false;
    };
    if storage_key == format!("{prefix}/{hash}.png") {
        return true;
    }
    storage_key
        .strip_prefix(&format!("{prefix}/{hash}/"))
        .and_then(|name| name.strip_suffix(".png"))
        .is_some_and(|generation| {
            generation.len() == 32 && generation.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

fn is_texture_blob_storage_key(storage_key: &str) -> bool {
    let Some((prefix, rest)) = storage_key.split_once('/') else {
        return false;
    };
    if prefix.len() != 2 || !prefix.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return false;
    }
    let hash = rest
        .split('/')
        .next()
        .unwrap_or_default()
        .trim_end_matches(".png");
    hash.len() == 64
        && hash.bytes().all(|b| b.is_ascii_hexdigit())
        && hash.starts_with(prefix)
        && object_storage_key_matches_hash(storage_key, hash)
}

pub(crate) async fn cleanup_texture_blob_if_unreferenced<S>(state: &S, blob_id: i64, reason: &str)
where
    S: DatabaseRuntimeState + TextureStorageRuntimeState,
{
    if let Err(error) = cleanup_blob_generation(state, blob_id).await {
        tracing::warn!(%error, blob_id, reason, "texture blob cleanup deferred for retry");
    }
}

async fn cleanup_blob_generation<S>(state: &S, blob_id: i64) -> Result<bool>
where
    S: DatabaseRuntimeState + TextureStorageRuntimeState,
{
    let Some(blob) = texture_blob_repo::find_by_id(state.writer_db(), blob_id).await? else {
        return Ok(true);
    };
    if blob.ref_count != 0 {
        return Ok(false);
    }
    // A pending report still needs the bytes to adjudicate what was reported:
    // retain the generation until the last pending report is resolved.
    if crate::db::repository::minecraft_texture_report_repo::hash_has_pending_report(
        state.writer_db(),
        &blob.hash,
    )
    .await?
    {
        return Ok(false);
    }
    if blob.state != MinecraftTextureBlobState::CleanupClaimed
        && !texture_blob_repo::claim_cleanup(
            state.writer_db(),
            blob.id,
            // No lock: one fenced statement; waiting for the row's writers only ages the stamp.
            state.clock().now_unlocked(TEXTURE_TRANSACTIONS)?,
        )
        .await?
    {
        return Ok(false);
    }
    // Never reopen a claimed generation. A delayed worker may still delete
    // this key; a new upload must use its own immutable generation key.
    state.texture_storage().delete(&blob.storage_key).await?;
    texture_blob_repo::delete_claimed(state.writer_db(), blob.id).await?;
    Ok(true)
}
