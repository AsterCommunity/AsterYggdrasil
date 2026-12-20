//! Texture image serving for the site surfaces.
//!
//! Two cache policies live here. The hash-keyed public route
//! (`/texture-images/{hash}`) reuses the launcher protocol route's serving
//! judgment (active profile binding or published library round) and its
//! `public` cache policy: the bytes are content-addressed, so the response
//! does not follow from the caller's identity. The shared helpers below serve
//! the authenticated site-scoped endpoints (wardrobe owner reads and admin
//! review reads); responses follow from the caller's identity, so their cache
//! policy is `private` and shared caches and CDNs must never store them. The
//! one-day window keeps panel image grids from re-fetching on every
//! navigation. The image validator is the texture content hash, which the
//! caller already received in the texture metadata, so conditional requests
//! skip the byte read path; the preview validator is the served object's
//! storage key, which carries the hash, the skin model, and the render
//! fingerprint.

use crate::api::cache::{not_modified_response, request_etag_matches, weak_etag_for_sha256_hash};
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::texture;
use crate::services::texture::{TEXTURE_IMAGE_CACHE_CONTROL, TextureImage, TexturePreviewBytes};
use actix_web::{HttpRequest, HttpResponse, http::header, web};

/// Registers the public `/texture-images` scope serving full texture bytes by
/// texture hash.
///
/// No per-IP tier, same rationale as the `/texture-previews` scope: the bytes
/// are content-addressed images the library and profile views request in
/// bulk, browsers revalidate them with `ETag`, and every request passes the
/// same per-request serving judgment as the launcher protocol route, so the
/// exposure is identical to `/api/yggdrasil/textures/{hash}`.
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/texture-images").route("/{hash}", web::get().to(texture_image_by_hash)),
    );
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/texture-images/{hash}",
    tag = "texture-image",
    operation_id = "texture_image_by_hash",
    params(("hash" = String, Path, description = "Texture SHA-256 hash")),
    responses(
        (status = 200, description = "Texture PNG bytes", content_type = "image/png"),
        (status = 404, description = "Texture not found or not served: the hash has no active profile binding and no published library round"),
    ),
)]
/// Serves a stored texture PNG by its SHA-256 hash through the site surface,
/// with the protocol route's serving judgment and cache semantics.
///
/// This is the panel's image source: the public library catalog and the
/// profile metadata point here instead of the launcher protocol pair under
/// `/api/yggdrasil`, whose routes belong to launchers. Served for a hash with
/// an active profile binding or a published library round, and for the
/// embedded default skins; a denied hash answers 404 without cacheable
/// headers so a withdrawn or private texture is never cached.
pub async fn texture_image_by_hash(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let hash = path.into_inner();
    tracing::debug!(hash, "received site texture image by hash request");
    let etag = weak_etag_for_sha256_hash(&hash);
    let Some(blob) = texture::serving_texture_blob_by_hash(state.get_ref(), &hash).await? else {
        // Same fallback as the protocol route: embedded default skins have no
        // texture row, so the serving judgment alone would deny the stand-in
        // skin entries the profile metadata carries.
        if let Some(default_skin) = texture::embedded_default_skin_by_hash(&hash) {
            if request_etag_matches(&req, &etag) {
                return Ok(not_modified_response(etag, texture::TEXTURE_CACHE_CONTROL));
            }
            tracing::debug!(
                hash,
                size = default_skin.bytes.len(),
                "serving embedded default skin through the site image route"
            );
            return Ok(HttpResponse::Ok()
                .insert_header((header::CONTENT_TYPE, "image/png"))
                .insert_header((header::CACHE_CONTROL, texture::TEXTURE_CACHE_CONTROL))
                .insert_header((header::ETAG, etag))
                .insert_header((header::CONTENT_LENGTH, default_skin.bytes.len().to_string()))
                .body(default_skin.bytes));
        }
        tracing::debug!(hash, "site texture image by hash not served");
        return Ok(HttpResponse::NotFound().finish());
    };
    if request_etag_matches(&req, &etag) {
        return Ok(not_modified_response(etag, texture::TEXTURE_CACHE_CONTROL));
    }
    let blob_bytes = texture::read_texture_blob_bytes(state.get_ref(), &hash, &blob).await?;
    tracing::debug!(
        hash,
        content_type = %blob_bytes.content_type,
        size = blob_bytes.bytes.len(),
        "site texture image by hash served"
    );
    Ok(HttpResponse::Ok()
        .insert_header((header::CONTENT_TYPE, blob_bytes.content_type))
        .insert_header((header::CACHE_CONTROL, texture::TEXTURE_CACHE_CONTROL))
        .insert_header((header::ETAG, etag))
        .insert_header((header::CONTENT_LENGTH, blob_bytes.bytes.len().to_string()))
        .body(blob_bytes.bytes))
}

/// 200/304 serving of full texture bytes.
pub(crate) fn serve_texture_image(req: &HttpRequest, image: TextureImage) -> Result<HttpResponse> {
    let etag = weak_etag_for_sha256_hash(&image.texture.hash);
    if request_etag_matches(req, &etag) {
        return Ok(not_modified_response(etag, TEXTURE_IMAGE_CACHE_CONTROL));
    }
    tracing::debug!(
        texture_id = image.texture.id,
        hash = %image.texture.hash,
        content_type = %image.bytes.content_type,
        size = image.bytes.bytes.len(),
        "served authenticated texture image"
    );
    Ok(HttpResponse::Ok()
        .insert_header((header::CONTENT_TYPE, image.bytes.content_type))
        .insert_header((header::CACHE_CONTROL, TEXTURE_IMAGE_CACHE_CONTROL))
        .insert_header((header::ETAG, etag))
        .insert_header((header::CONTENT_LENGTH, image.bytes.bytes.len().to_string()))
        .body(image.bytes.bytes))
}

/// 200/304 serving of a rendered preview PNG. The validator names the served
/// object, not the texture row: the preview storage key carries the hash plus
/// the spec-derived variant file name (skin model and render fingerprint), so
/// the same object keeps matching while a model switch or render-config
/// change that produces a different object yields a new validator and body.
pub(crate) fn serve_texture_preview(
    req: &HttpRequest,
    preview: TexturePreviewBytes,
) -> Result<HttpResponse> {
    let etag = format!(
        "W/\"sha256-{}\"",
        aster_forge_crypto::sha256_hex(preview.storage_key.as_bytes())
    );
    if request_etag_matches(req, &etag) {
        return Ok(not_modified_response(etag, TEXTURE_IMAGE_CACHE_CONTROL));
    }
    Ok(HttpResponse::Ok()
        .insert_header((header::CONTENT_TYPE, "image/png"))
        .insert_header((header::CACHE_CONTROL, TEXTURE_IMAGE_CACHE_CONTROL))
        .insert_header((header::ETAG, etag))
        .insert_header((header::CONTENT_LENGTH, preview.bytes.len().to_string()))
        .body(preview.bytes))
}

/// The shared 202 answer while a preview render is queued or running, same
/// contract as the public preview route: the render runs in the worker
/// process's background task lane, so a cache miss asks the client to come back.
pub(crate) fn texture_preview_accepted() -> HttpResponse {
    HttpResponse::Accepted()
        .insert_header(("Retry-After", "2"))
        .finish()
}
