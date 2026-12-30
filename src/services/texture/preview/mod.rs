//! Texture preview lookup, fingerprinting, cache, and rendering entrypoints.

pub(super) mod cache;

use std::io::Cursor;
use std::path::{Path, PathBuf};

use aster_yggdrasil_render::{
    DecodedSkin, RenderWorkspace, SkinModel, render_decoded_preview_with_workspace,
};
use image::{ExtendedColorType, ImageEncoder};
use serde::Serialize;
use sha2::Digest;
use tokio::io::AsyncReadExt;

use self::cache as preview_cache;
use crate::api::error_code::AsterErrorCode;
use crate::config::texture_preview::TexturePreviewSpec;
use crate::db::repository::minecraft_texture_repo;
use crate::errors::{AsterError, MapAsterErr, Result};
use crate::runtime::{
    AppConfigRuntimeState, AppState, DatabaseRuntimeState, MetricsRuntimeState,
    RuntimeConfigRuntimeState, TaskQueueRuntimeState, TextureStorageRuntimeState,
};
use crate::services::ops::task::types::TexturePreviewGenerateTaskPayload;
use crate::services::texture::{builtin as default_skin, is_valid_texture_hash};
use actix_web::web::Bytes;
use aster_yggdrasil_model::types::yggdrasil::{MinecraftTextureModel, MinecraftTextureType};

/// `Cache-Control` for preview responses; previews are content-addressed by
/// texture hash plus render fingerprint, so they never change once written.
/// The one-day window matches the byte route's `TEXTURE_CACHE_CONTROL`
/// withdrawal propagation horizon (see its comment there).
pub const TEXTURE_PREVIEW_CACHE_CONTROL: &str = "public, max-age=86400, immutable";

/// A rendered preview PNG together with the object-storage key it is cached
/// under.
#[derive(Debug, Clone)]
pub struct TexturePreviewBytes {
    /// Encoded PNG payload of the preview image.
    pub bytes: Bytes,
    /// Object-storage key the preview is persisted to.
    pub storage_key: String,
}

/// Returns the canonical preview URL path for the given skin hash and model,
/// or `None` when previews are disabled for this texture type (only skins get
/// previews) or the hash is not valid.
pub fn current_texture_preview_url(
    runtime_config: &crate::config::RuntimeConfig,
    hash: &str,
    texture_type: MinecraftTextureType,
    texture_model: MinecraftTextureModel,
) -> Option<String> {
    if texture_type != MinecraftTextureType::Skin || !is_valid_texture_hash(hash) {
        return None;
    }
    let policy = runtime_config.texture_preview();
    Some(format!(
        "/api/v1/pub/texture-previews/{hash}/{}",
        preview_file_name(&policy.spec, texture_model)
    ))
}

/// Outcome of a preview lookup on the request path.
///
/// `Ready` carries the cached PNG; `Accepted` means the request should come
/// back after the worker finished (or started) generating the preview task.
#[derive(Debug, Clone)]
pub enum TexturePreviewLookup {
    /// Cached preview found; serve [`TexturePreviewBytes`] directly.
    Ready(TexturePreviewBytes),
    /// No cached preview yet; a generation task has been queued and the
    /// client should retry after the worker finishes.
    Accepted,
}

/// Drops both in-process texture byte caches (preview and raw blob bytes);
/// test isolation only.
///
/// nextest runs each test in its own process so these caches never leak
/// across cases, but `cargo test` shares one process per test binary, where
/// cached entries from an earlier case could satisfy a later case that needs
/// a cache miss or a failure path. Tests exercising those paths call this
/// first.
#[doc(hidden)]
#[cfg(feature = "test-support")]
pub fn clear_texture_byte_caches_for_tests() {
    preview_cache::clear_for_tests();
    crate::services::texture::cache::bytes::clear_for_tests();
}

/// Endpoint-side preview lookup for the public hash-keyed route: serves cached
/// previews and routes cache misses into the `texture_preview_generate`
/// background task. Rendering never happens inline — the api process stays
/// render-free and the worker process owns GPU-free projection work.
///
/// The hash passes through the public serving judgment and the requested file
/// name declares the render model; owner and staff reads of unpublished
/// textures go through [`texture_preview_for_texture`], which serves the same
/// objects without either.
pub async fn texture_preview_by_hash<S>(
    state: &S,
    hash: &str,
    file_name: &str,
) -> Result<TexturePreviewLookup>
where
    S: DatabaseRuntimeState
        + RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + AppConfigRuntimeState
        + TaskQueueRuntimeState
        + MetricsRuntimeState,
{
    if !is_valid_texture_hash(hash) {
        return Err(texture_preview_not_found("invalid texture hash"));
    }
    let texture_model = resolve_preview_texture_model(state, hash, file_name).await?;
    texture_preview_lookup(state, hash, texture_model).await
}

/// Endpoint-side preview lookup for the authenticated site routes: the caller
/// (wardrobe owner or admin reviewer) has already judged access by texture id,
/// so the texture row alone supplies the identity and no serving grant applies.
/// Skins render previews; other texture types have none.
pub async fn texture_preview_for_texture<S>(
    state: &S,
    texture: &minecraft_texture_repo::TextureAsset,
) -> Result<TexturePreviewLookup>
where
    S: RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + AppConfigRuntimeState
        + TaskQueueRuntimeState
        + MetricsRuntimeState,
{
    if texture.texture_type != MinecraftTextureType::Skin {
        return Err(texture_preview_not_found("non-skin texture"));
    }
    texture_preview_lookup(state, &texture.hash, texture.texture_model).await
}

/// The shared preview serving pipeline behind both entry points: derive the
/// current variant file name, answer from the in-process cache or object
/// storage, and enqueue the render task on a miss.
async fn texture_preview_lookup<S>(
    state: &S,
    hash: &str,
    texture_model: MinecraftTextureModel,
) -> Result<TexturePreviewLookup>
where
    S: RuntimeConfigRuntimeState
        + TextureStorageRuntimeState
        + AppConfigRuntimeState
        + TaskQueueRuntimeState
        + MetricsRuntimeState,
{
    let policy = state.runtime_config().texture_preview();
    let expected_file_name = preview_file_name(&policy.spec, texture_model);
    let storage_key = preview_storage_key(hash, &expected_file_name);
    if let Some(cached_bytes) = preview_cache::get_preview_bytes(&storage_key) {
        state
            .metrics()
            .record_cache_event("texture_preview_bytes", "hit");
        tracing::debug!(
            hash,
            storage_key,
            "served in-process cached texture preview"
        );
        return Ok(TexturePreviewLookup::Ready(TexturePreviewBytes {
            bytes: cached_bytes,
            storage_key,
        }));
    }
    state
        .metrics()
        .record_cache_event("texture_preview_bytes", "miss");
    if state.texture_storage().exists(&storage_key).await? {
        let bytes = Bytes::from(read_object_storage_key(state, &storage_key).await?);
        preview_cache::store_preview_bytes(&storage_key, bytes.clone());
        tracing::debug!(
            hash,
            storage_key,
            size = bytes.len(),
            "served cached texture preview"
        );
        return Ok(TexturePreviewLookup::Ready(TexturePreviewBytes {
            bytes,
            storage_key,
        }));
    }

    let task_state = crate::services::ops::task::texture_preview::ensure_texture_preview_task(
        state,
        &TexturePreviewGenerateTaskPayload {
            texture_hash: hash.to_string(),
            texture_model,
        },
        &expected_file_name,
    )
    .await?;
    match task_state {
        crate::services::ops::task::texture_preview::TexturePreviewTaskState::Pending => {
            tracing::debug!(
                hash,
                outcome = "accepted",
                "texture preview lookup completed"
            );
            Ok(TexturePreviewLookup::Accepted)
        }
        crate::services::ops::task::texture_preview::TexturePreviewTaskState::Failed => {
            tracing::debug!(
                hash,
                reason = "task_failed",
                "texture preview lookup rejected"
            );
            Err(texture_preview_not_found("texture preview"))
        }
    }
}

/// Outcome of the worker-side generation.
#[derive(Debug)]
pub struct GeneratedPreviewOutcome {
    pub file_name: String,
    pub reused_existing: bool,
}

/// Renders the preview PNG and writes it to object storage. Runs on the
/// worker process as the `texture_preview_generate` task body.
/// Renders the preview PNG and writes it to object storage. Runs on the
/// worker process as the `texture_preview_generate` task body.
///
/// The task's `texture_model` is the variant contract, not a stale-snapshot
/// guess: the bytes are the hash-addressed PNG (the same object whatever the
/// row's current model) and the file name derives from the same payload, so
/// the run always publishes exactly the variant its target names. Refusing a
/// run whose row model drifted instead marked that variant's task `Failed`
/// terminally — and a user switching back to the old model later could then
/// never regenerate it.
pub async fn generate_preview_object(
    state: &AppState,
    payload: &TexturePreviewGenerateTaskPayload,
) -> Result<GeneratedPreviewOutcome> {
    let source = resolve_preview_source(state, &payload.texture_hash).await?;

    let policy = state.runtime_config().texture_preview();
    let expected_file_name = preview_file_name(&policy.spec, payload.texture_model);
    let storage_key = preview_storage_key(&payload.texture_hash, &expected_file_name);
    if state.texture_storage().exists(&storage_key).await? {
        tracing::debug!(
            hash = payload.texture_hash,
            "texture preview generation reused an existing object"
        );
        return Ok(GeneratedPreviewOutcome {
            file_name: expected_file_name,
            reused_existing: true,
        });
    }

    let bytes =
        render_preview_png(source.bytes, payload.texture_model, policy.spec.clone()).await?;
    let temp_path = preview_temp_path(state, &payload.texture_hash, &expected_file_name);
    write_preview_temp_file(&temp_path, &bytes).await?;
    let put_result = state
        .texture_storage()
        .put_file(&storage_key, &temp_path)
        .await;
    aster_forge_utils::fs::cleanup_temp_file(&temp_path).await;
    put_result?;

    tracing::info!(
        hash = payload.texture_hash,
        storage_key,
        size = bytes.len(),
        "rendered and cached texture preview"
    );
    Ok(GeneratedPreviewOutcome {
        file_name: expected_file_name,
        reused_existing: false,
    })
}

struct PreviewSource {
    bytes: Vec<u8>,
}

/// Resolves the preview render model for a public hash-keyed request:
/// which model the request may render, or an error shaped for the route's 404.
///
/// The serving judgment runs **per hash**, exactly like the byte route: one
/// hash can hold several rows (the same image bound by different players
/// under different skin models), and the judgment — an active binding or a
/// published round — does not distinguish them. The model therefore cannot
/// come from "the" row: it comes from the request itself. A preview file name
/// already encodes the model twice (the model segment and the render
/// fingerprint), so the declared model is recovered by matching the request
/// against each model's canonical file name; no row field and no URL-shaped
/// query parameter is involved. A hash whose granted rows contain a skin thus
/// serves any model's canonical file name, which is what makes a second
/// player's model URL resolve instead of dying against the first row's model
/// (review 2026-12-21 m6).
///
/// Hashes without granted rows fall back to the embedded default skins,
/// which pin their own model.
async fn resolve_preview_texture_model<S>(
    state: &S,
    hash: &str,
    file_name: &str,
) -> Result<MinecraftTextureModel>
where
    S: DatabaseRuntimeState + RuntimeConfigRuntimeState,
{
    // Owner and staff preview reads go through `texture_preview_for_texture`,
    // keyed by texture id behind their own auth checks. This public entry
    // keeps the serving judgment: a hash is only resolvable here while a
    // protocol grant applies.
    let textures = crate::services::texture::serving_textures_by_hash(state, hash).await?;
    if !textures.is_empty() {
        if textures
            .iter()
            .all(|texture| texture.texture_type != MinecraftTextureType::Skin)
        {
            return Err(texture_preview_not_found("non-skin texture"));
        }
        return declared_preview_model(state, file_name);
    }
    match default_skin::by_hash(hash) {
        Some(skin) => {
            let policy = state.runtime_config().texture_preview();
            if preview_file_name(&policy.spec, skin.model) == file_name {
                Ok(skin.model)
            } else {
                Err(texture_preview_not_found("texture preview variant"))
            }
        }
        None => Err(texture_preview_not_found("texture")),
    }
}

/// The render model a preview file name declares, matched in full against
/// each model's canonical name (engine, model, fingerprint) so a stale or
/// forged name never resolves.
fn declared_preview_model<S: RuntimeConfigRuntimeState>(
    state: &S,
    file_name: &str,
) -> Result<MinecraftTextureModel> {
    let policy = state.runtime_config().texture_preview();
    let matches = |model| preview_file_name(&policy.spec, model) == file_name;
    // One arm per `MinecraftTextureModel` variant: a new model becomes
    // publicly servable only by adding it here.
    if matches(MinecraftTextureModel::Default) {
        return Ok(MinecraftTextureModel::Default);
    }
    if matches(MinecraftTextureModel::Slim) {
        return Ok(MinecraftTextureModel::Slim);
    }
    tracing::debug!(
        file_name,
        "texture preview filename does not match current render spec"
    );
    Err(texture_preview_not_found("texture preview variant"))
}

async fn resolve_preview_source<S>(state: &S, hash: &str) -> Result<PreviewSource>
where
    S: DatabaseRuntimeState + TextureStorageRuntimeState,
{
    // The worker executes what the public endpoint admitted: the endpoint
    // resolves the texture through the serving judgment before enqueueing,
    // and the serve path re-judges every request, so a hash that lost its
    // grant mid-queue renders an object that is simply never served (the
    // preview-object lifecycle is the tracked #251 blind spot). Judging
    // here instead would fail the queued task permanently and leave a
    // republished texture unable to regenerate its preview without manual
    // intervention.
    if let Some(texture) = crate::services::texture::texture_by_hash(state, hash).await? {
        return preview_source_from_texture(state, texture).await;
    }
    if let Some(default_skin) = default_skin::by_hash(hash) {
        return Ok(PreviewSource {
            bytes: default_skin.bytes.to_vec(),
        });
    }
    Err(texture_preview_not_found("texture"))
}

async fn preview_source_from_texture<S>(
    state: &S,
    texture: minecraft_texture_repo::TextureAsset,
) -> Result<PreviewSource>
where
    S: TextureStorageRuntimeState,
{
    if texture.texture_type != MinecraftTextureType::Skin {
        return Err(texture_preview_not_found("non-skin texture"));
    }
    let bytes = read_object_storage_key(state, &texture.storage_key).await?;
    Ok(PreviewSource { bytes })
}

async fn read_object_storage_key<S>(state: &S, storage_key: &str) -> Result<Vec<u8>>
where
    S: TextureStorageRuntimeState,
{
    let mut stream = state.texture_storage().get_stream(storage_key).await?;
    let mut bytes = Vec::new();
    stream
        .read_to_end(&mut bytes)
        .await
        .map_aster_err_ctx("read texture preview object", AsterError::internal_error)?;
    Ok(bytes)
}

async fn render_preview_png(
    source: Vec<u8>,
    texture_model: MinecraftTextureModel,
    spec: TexturePreviewSpec,
) -> Result<Vec<u8>> {
    tokio::task::spawn_blocking(move || {
        let decoded = DecodedSkin::from_png_bytes(&source).map_err(render_error)?;
        let options = spec.renderer_options();
        let model = renderer_skin_model(texture_model);
        let mut workspace = RenderWorkspace::new();
        let preview =
            render_decoded_preview_with_workspace(&decoded, model, &options, &mut workspace)
                .map_err(render_error)?;
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(Cursor::new(&mut bytes))
            .write_image(
                preview.as_raw(),
                preview.width(),
                preview.height(),
                ExtendedColorType::Rgba8,
            )
            .map_err(|error| {
                AsterError::internal_error_code(
                    AsterErrorCode::MinecraftTextureInvalidPng,
                    format!("failed to encode texture preview PNG: {error}"),
                )
            })?;
        Ok(bytes)
    })
    .await
    .map_aster_err_ctx("render texture preview task", AsterError::internal_error)?
}

fn render_error(error: aster_yggdrasil_render::RenderError) -> AsterError {
    // A render failure is deterministic (the source PNG is corrupt or
    // unsupported): mapping it to validation keeps the background task's
    // retry policy from burning attempts on data that will fail again.
    AsterError::validation_error_code(
        AsterErrorCode::MinecraftTextureInvalidPng,
        format!("failed to render texture preview: {error}"),
    )
}

async fn write_preview_temp_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await.map_aster_err_ctx(
            "create texture preview temp dir",
            AsterError::internal_error,
        )?;
    }
    tokio::fs::write(path, bytes).await.map_aster_err_ctx(
        "write texture preview temp file",
        AsterError::internal_error,
    )
}

fn preview_temp_path<S>(state: &S, hash: &str, file_name: &str) -> PathBuf
where
    S: AppConfigRuntimeState,
{
    PathBuf::from(&state.config().server.temp_dir)
        .join("texture-previews")
        .join(format!("{hash}-{file_name}"))
}

fn renderer_skin_model(model: MinecraftTextureModel) -> SkinModel {
    match model {
        MinecraftTextureModel::Default => SkinModel::Default,
        MinecraftTextureModel::Slim => SkinModel::Slim,
    }
}

fn preview_file_name(spec: &TexturePreviewSpec, model: MinecraftTextureModel) -> String {
    format!(
        "{}-{}-{}.png",
        spec.engine.as_str(),
        model.as_str(),
        preview_fingerprint(spec, model)
    )
}

/// Object-storage prefix every rendered preview object lives under
/// (`{prefix}{hash}/{file_name}`). The maintenance sweep matches orphaned
/// previews against it (review 2026-12-20 m8).
pub(crate) const TEXTURE_PREVIEW_STORAGE_PREFIX: &str = "texture-previews/";

fn preview_storage_key(hash: &str, file_name: &str) -> String {
    format!("{TEXTURE_PREVIEW_STORAGE_PREFIX}{hash}/{file_name}")
}

fn preview_fingerprint(spec: &TexturePreviewSpec, model: MinecraftTextureModel) -> String {
    #[derive(Serialize)]
    struct Fingerprint<'a> {
        version: u8,
        format: &'static str,
        model: &'static str,
        spec: &'a TexturePreviewSpec,
    }

    let payload = match serde_json::to_vec(&Fingerprint {
        version: 1,
        format: "png",
        model: model.as_str(),
        spec,
    }) {
        Ok(payload) => payload,
        Err(error) => {
            tracing::warn!(
                error = %error,
                "failed to serialize texture preview fingerprint payload"
            );
            format!("v1:png:{}:{spec:?}", model.as_str()).into_bytes()
        }
    };
    let digest = sha2::Sha256::digest(payload);
    hex::encode(digest).chars().take(16).collect()
}

fn texture_preview_not_found(message: impl Into<String>) -> AsterError {
    AsterError::record_not_found_code(AsterErrorCode::MinecraftTextureNotFound, message)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod task_and_lookup_tests;

#[cfg(test)]
mod variant_identity_tests;

#[cfg(test)]
mod execution_paths_tests;

#[cfg(test)]
mod multi_model_tests;
