//! Byte-serving queries: hash lookups, the public serving judgment, and the
//! in-process LRU read path. Metadata projections live in
//! [`crate::services::texture::asset::metadata`].

use actix_web::web::Bytes;
use tokio::io::AsyncReadExt;

use crate::db::repository::minecraft_texture_repo;
use crate::errors::{AsterError, Result};
use crate::runtime::{
    CacheRuntimeState, DatabaseRuntimeState, MetricsRuntimeState, TextureStorageRuntimeState,
};
use crate::services::texture::{TextureBlob, TextureBlobBytes, is_valid_texture_hash};

/// Looks up a wardrobe texture asset by its SHA-256 hash; `None` for invalid
/// hashes or unknown content.
pub async fn texture_by_hash<S: DatabaseRuntimeState>(
    state: &S,
    hash: &str,
) -> Result<Option<minecraft_texture_repo::TextureAsset>> {
    if !is_valid_texture_hash(hash) {
        tracing::debug!(hash, "texture lookup skipped invalid hash");
        return Ok(None);
    }
    let texture = minecraft_texture_repo::find_by_hash(state.reader_db(), hash).await?;
    tracing::debug!(hash, found = texture.is_some(), "looked up texture by hash");
    Ok(texture)
}

/// Resolves a hash to the object-storage key of its texture blob through the
/// hash lookup cache. Invalid hashes yield `None`.
///
/// The cache is a hint and the database is the truth (the AsterDrive
/// share-token cache pattern): a hit is confirmed with one indexed statement
/// that the hash still resolves to the cached generation's storage key. A
/// mismatch (the asset was deleted, or the hash now resolves to another
/// generation) drops the entry and falls through to a fresh lookup. A missed
/// or racing invalidation therefore costs one extra read: a lookup that
/// starts after a deletion (or generation change) committed never resolves
/// to the retired generation, on this node or any other node sharing the
/// cache. A lookup already validated before the commit may still finish with
/// the key it saw; that in-flight window is accepted, not locked away. Fills
/// need no conditional write for the same reason: a fill racing a deletion
/// is caught by the next hit's validation.
pub async fn texture_blob_by_hash<S>(state: &S, hash: &str) -> Result<Option<TextureBlob>>
where
    S: CacheRuntimeState + DatabaseRuntimeState + MetricsRuntimeState,
{
    if !is_valid_texture_hash(hash) {
        tracing::debug!(hash, "texture blob lookup skipped invalid hash");
        return Ok(None);
    }
    if let Some(cached) =
        crate::services::texture::cache::lookup::get_texture_blob_lookup(state, hash).await
    {
        if minecraft_texture_repo::hash_resolves_to_storage_key(
            state.reader_db(),
            hash,
            &cached.storage_key,
        )
        .await?
        {
            state
                .metrics()
                .record_cache_event("texture_blob_lookup", "hit");
            tracing::debug!(hash, "texture blob lookup cache hit");
            return Ok(Some(cached));
        }
        state
            .metrics()
            .record_cache_event("texture_blob_lookup", "stale");
        tracing::debug!(
            hash,
            cached_storage_key = %cached.storage_key,
            "texture blob lookup cache entry is stale; refreshing"
        );
        crate::services::texture::cache::lookup::invalidate_texture_blob_lookup(state, hash).await;
    } else {
        state
            .metrics()
            .record_cache_event("texture_blob_lookup", "miss");
    }
    let blob = minecraft_texture_repo::find_by_hash(state.reader_db(), hash)
        .await?
        .map(|texture| TextureBlob {
            storage_key: texture.storage_key,
        });
    if let Some(filled) = blob.as_ref() {
        crate::services::texture::cache::lookup::set_texture_blob_lookup(state, hash, filled).await;
    }
    tracing::debug!(
        hash,
        found = blob.is_some(),
        "looked up texture blob by hash"
    );
    Ok(blob)
}

/// Whether `hash` may be served through the public, unauthenticated Yggdrasil
/// texture routes (`/textures/{hash}` and the previews rendered from it).
///
/// The byte layer judges **consumption semantics**, not raw visibility; at
/// least one grant must hold:
///
/// - an active profile binding references the hash (protocol consumption:
///   protocol uploads default to `Private` and launchers constantly load
///   Private-bound skins), or
/// - the texture's library round is `Published`.
///
/// Owner-facing paths (wardrobe, admin review) keep their own scoping and do
/// not go through this judgment.
///
/// Judged **per request, before any cache is consulted** — including byte-LRU
/// hits — following the `texture_blob_by_hash` rule that the cache is a hint
/// for content lookup while the database is the truth for serving permission.
/// Invalidation-on-write was rejected: the grant's inputs span profile
/// binds/unbinds, review decisions, withdrawals, and visibility switches
/// across many write paths, so a missed hook would silently resurrect
/// revoked content, while the per-request cost is one indexed existence
/// statement on the bound hot path (the common launcher case) and two on the
/// published-only path.
///
/// The content lookup and this grant check are two independent statements, so
/// a takedown committing between them answers an in-flight request with 404
/// even though it was authorized when it started. That window is accepted on
/// purpose: revocation must fail closed, and folding both reads into one
/// statement would narrow — not close — the window (a takedown between the
/// statement and the byte serve remains) while making the hot-path query
/// heavier.
async fn texture_serving_granted<C: sea_orm::ConnectionTrait>(db: &C, hash: &str) -> Result<bool> {
    if crate::db::repository::minecraft_profile_texture_repo::hash_has_active_binding(db, hash)
        .await?
    {
        return Ok(true);
    }
    crate::db::repository::texture_library_round_repo::hash_has_published_round(db, hash).await
}

/// [`texture_blob_by_hash`] gated by the public serving judgment: `None` when
/// no active generation holds the hash or when no consumption grant applies
/// (the caller answers 404 without cacheable headers).
pub async fn serving_texture_blob_by_hash<S>(state: &S, hash: &str) -> Result<Option<TextureBlob>>
where
    S: CacheRuntimeState + DatabaseRuntimeState + MetricsRuntimeState,
{
    let Some(blob) = texture_blob_by_hash(state, hash).await? else {
        return Ok(None);
    };
    if !texture_serving_granted(state.reader_db(), hash).await? {
        tracing::debug!(hash, "texture serving judgment rejected the hash");
        return Ok(None);
    }
    Ok(Some(blob))
}

/// Every active generation of `hash`, gated by the public serving judgment:
/// empty when no row holds the hash or when no consumption grant applies.
///
/// One hash can hold several rows — the same image bound by different players
/// under different skin models — so callers that derive render decisions from
/// a row must read **all** of them instead of an arbitrary single row.
pub async fn serving_textures_by_hash<S: DatabaseRuntimeState>(
    state: &S,
    hash: &str,
) -> Result<Vec<minecraft_texture_repo::TextureAsset>> {
    if !is_valid_texture_hash(hash) {
        return Ok(Vec::new());
    }
    let textures = minecraft_texture_repo::list_by_hash(state.reader_db(), hash).await?;
    if textures.is_empty() {
        return Ok(Vec::new());
    }
    if !texture_serving_granted(state.reader_db(), hash).await? {
        tracing::debug!(hash, "texture serving judgment rejected the hash");
        return Ok(Vec::new());
    }
    Ok(textures)
}

/// Reads a texture blob's bytes for serving, through the in-process LRU.
///
/// Hits return the resident copy without touching object storage; misses read
/// the object once (metadata for the content type, then the stream), populate
/// the cache, and return the bytes.
///
/// The `texture` key may come from the hash lookup cache, which can hold a
/// generation that was retired after the lookup filled it (a fill racing a
/// deletion). Generation keys are immutable, so a missing object is detected
/// structurally: the stale lookup entry is evicted, the hash is resolved again
/// from the database, and a newer generation is read once.
pub async fn read_texture_blob_bytes<S>(
    state: &S,
    hash: &str,
    texture: &TextureBlob,
) -> Result<TextureBlobBytes>
where
    S: CacheRuntimeState + DatabaseRuntimeState + TextureStorageRuntimeState + MetricsRuntimeState,
{
    if let Some(cached) = crate::services::texture::cache::bytes::get_texture_bytes(hash) {
        state
            .metrics()
            .record_cache_event("texture_blob_bytes", "hit");
        tracing::debug!(hash, "texture blob bytes cache hit");
        return Ok(TextureBlobBytes {
            bytes: cached.bytes,
            content_type: cached.content_type,
        });
    }
    state
        .metrics()
        .record_cache_event("texture_blob_bytes", "miss");

    let (bytes, content_type) = match read_texture_object(state, &texture.storage_key).await {
        Ok(object) => object,
        Err(aster_yggdrasil_texture_storage::TextureStoreError::NotFound { context }) => {
            tracing::debug!(
                hash,
                storage_key = %texture.storage_key,
                context,
                "texture blob object missing; repairing hash lookup"
            );
            crate::services::texture::cache::lookup::invalidate_texture_blob_lookup(state, hash)
                .await;
            let Some(current) = minecraft_texture_repo::find_by_hash(state.writer_db(), hash)
                .await?
                .filter(|current| current.storage_key != texture.storage_key)
            else {
                return Err(AsterError::record_not_found_code(
                    crate::api::error_code::AsterErrorCode::MinecraftTextureNotFound,
                    format!("texture blob object for hash {hash}"),
                ));
            };
            let object = read_texture_object(state, &current.storage_key).await?;
            crate::services::texture::cache::lookup::set_texture_blob_lookup(
                state,
                hash,
                &TextureBlob {
                    storage_key: current.storage_key,
                },
            )
            .await;
            object
        }
        Err(error) => return Err(error.into()),
    };
    let payload = Bytes::from(bytes);
    crate::services::texture::cache::bytes::store_texture_bytes(
        hash,
        payload.clone(),
        content_type,
    );
    Ok(TextureBlobBytes {
        bytes: payload,
        content_type: content_type.to_owned(),
    })
}

async fn read_texture_object<S>(
    state: &S,
    storage_key: &str,
) -> std::result::Result<(Vec<u8>, &'static str), aster_yggdrasil_texture_storage::TextureStoreError>
where
    S: TextureStorageRuntimeState,
{
    let metadata = state.texture_storage().metadata(storage_key).await?;
    let mut stream = state.texture_storage().get_stream(storage_key).await?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.map_err(|error| {
        aster_yggdrasil_texture_storage::TextureStoreError::backend(format!(
            "read texture blob object: {error}"
        ))
    })?;
    tracing::debug!(
        storage_key,
        size = bytes.len(),
        "read texture blob from object storage"
    );
    Ok((bytes, metadata.content_type))
}
