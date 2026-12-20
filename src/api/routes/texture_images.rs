//! Shared byte serving for the authenticated site-scoped texture image
//! endpoints (wardrobe owner reads and admin review reads).
//!
//! Responses follow from the caller's identity, so the cache policy is
//! `private`: shared caches and CDNs must never store an identity-derived
//! body. The one-day window keeps panel image grids from re-fetching on every
//! navigation. The image validator is the texture content hash, which the
//! caller already received in the texture metadata, so conditional requests
//! skip the byte read path; the preview validator is the served object's
//! storage key, which carries the hash, the skin model, and the render
//! fingerprint.

use crate::api::cache::{not_modified_response, request_etag_matches, weak_etag_for_sha256_hash};
use crate::errors::Result;
use crate::services::texture::{TEXTURE_IMAGE_CACHE_CONTROL, TextureImage, TexturePreviewBytes};
use actix_web::{HttpRequest, HttpResponse, http::header};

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
