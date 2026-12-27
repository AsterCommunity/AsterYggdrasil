//! Current-user Minecraft wardrobe texture routes.

pub(crate) mod library_submission;
pub(crate) mod textures;

use actix_web::web;

pub use library_submission::{
    list_library_tags_for_wardrobe, submit_texture_library_review,
    withdraw_texture_library_submission,
};
pub use textures::{
    copy_public_texture, delete_wardrobe_texture, get_wardrobe_texture_image,
    get_wardrobe_texture_preview, list_wardrobe_textures, replace_wardrobe_texture_tags,
    update_wardrobe_texture, upload_wardrobe_texture,
};

/// Registers the current-user `/wardrobe` scope (under `/me`) where the
/// logged-in user manages their own skins and capes, their tags, their
/// texture library submissions, and copies of published library textures.
/// The `/me` scope carries the `JwtAuth` and `api`-tier wraps; this scope adds
/// none of its own.
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/wardrobe")
            .route("/tags", web::get().to(list_library_tags_for_wardrobe))
            .route("/textures", web::get().to(list_wardrobe_textures))
            .route(
                "/textures/{texture_type}",
                web::post().to(upload_wardrobe_texture),
            )
            .route(
                "/textures/{texture_id}/image",
                web::get().to(get_wardrobe_texture_image),
            )
            .route(
                "/textures/{texture_id}/preview",
                web::get().to(get_wardrobe_texture_preview),
            )
            .route(
                "/textures/{texture_id}",
                web::patch().to(update_wardrobe_texture),
            )
            .route(
                "/textures/{texture_id}/tags",
                web::put().to(replace_wardrobe_texture_tags),
            )
            .route(
                "/textures/{texture_id}/library-submission",
                web::post().to(submit_texture_library_review),
            )
            .route(
                "/textures/{texture_id}/library-submission",
                web::delete().to(withdraw_texture_library_submission),
            )
            .route(
                "/textures/{texture_id}/copy",
                web::post().to(copy_public_texture),
            )
            .route(
                "/textures/{texture_id}",
                web::delete().to(delete_wardrobe_texture),
            ),
    );
}
