//! Public generated texture preview routes.

use actix_web::{HttpRequest, HttpResponse, web};

use crate::api::cache::{conditional_response, weak_etag_for_sha256_hash};
use crate::api::routes::texture_images::texture_preview_accepted;
use crate::errors::Result;
use crate::runtime::AppState;
use crate::services::texture;

/// Registers the public `/texture-previews` scope (under `/pub`) serving rendered
/// preview PNGs by texture hash.
///
/// No per-IP tier: previews are content-addressed images the library and wardrobe grids
/// request in bulk (one page shows more of them than the `public` burst), browsers revalidate
/// them with `ETag`, and the render work behind a miss is bounded by the deduplicated preview
/// task queue (`202` + `Retry-After` while it runs), not by request rate.
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(web::scope("/texture-previews").route(
        "/{hash}/{file_name}",
        web::get().to(texture_preview_by_hash),
    ));
}

#[aster_forge_api_docs_macros::path(
    get,
    path = "/api/v1/pub/texture-previews/{hash}/{file_name}",
    tag = "texture-preview",
    operation_id = "texture_preview_by_hash",
    params(
        ("hash" = String, Path, description = "Texture SHA-256 hash"),
        ("file_name" = String, Path, description = "Generated preview variant filename"),
    ),
    responses(
        (status = 200, description = "Cached texture preview PNG bytes", content_type = "image/png"),
        (status = 202, description = "Preview generation is queued or running; retry after the indicated delay"),
        (status = 404, description = "Texture or preview variant not found, or generation previously failed"),
    ),
)]
/// Returns the cached PNG preview for the given texture hash and variant, with conditional
/// request support; responds 202 with `Retry-After` while the preview render is still queued or running.
pub async fn texture_preview_by_hash(
    state: web::Data<AppState>,
    req: HttpRequest,
    path: web::Path<(String, String)>,
) -> Result<HttpResponse> {
    let (hash, file_name) = path.into_inner();
    match texture::texture_preview_by_hash(state.get_ref(), &hash, &file_name).await? {
        texture::TexturePreviewLookup::Ready(preview) => {
            // The preview is a deterministic render of the content-addressed
            // texture, so the URL's texture hash doubles as the ETag and no
            // per-request digest pass over the PNG is needed.
            let etag = weak_etag_for_sha256_hash(&hash);
            Ok(conditional_response(
                &req,
                preview.bytes,
                &etag,
                "image/png",
                texture::TEXTURE_PREVIEW_CACHE_CONTROL,
            ))
        }
        // AsterDrive thumbnail parity: the render runs in the worker process's
        // background task lane, so a cache miss asks the client to come back.
        // The 202 + Retry-After answer is the shared `texture_preview_accepted`
        // constructor, the same one the wardrobe and admin library routes use.
        texture::TexturePreviewLookup::Accepted => Ok(texture_preview_accepted()),
    }
}
