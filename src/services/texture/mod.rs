//! Minecraft texture validation, storage and lookup.

mod asset;
mod builtin;
mod cache;
mod error;
mod library;
mod preview;
mod shared;
mod types;
mod upload;
mod validation;
mod wardrobe;

pub use asset::image::{
    TextureImage, admin_texture_image, admin_texture_preview, wardrobe_texture_image,
    wardrobe_texture_preview,
};
pub use asset::maintenance::{
    OrphanTextureCleanupResult, TextureStoreConsistencyIssue, TextureStoreConsistencyIssueKind,
    TextureStoreConsistencyReport, check_texture_storage_consistency, cleanup_orphan_texture_blobs,
};
pub(in crate::services::texture) use asset::metadata::latest_round_texture_library_metadata_by_texture_ids;
pub use asset::metadata::{
    admin_texture_library_metadata, admin_texture_library_metadata_by_texture_ids,
    admin_texture_library_metadata_from_rows, default_skin_metadata,
    public_texture_library_metadata_for_published, texture_metadata, texture_metadata_for_profile,
    texture_tag_info, textures_for_profile, wardrobe_texture_metadata,
    wardrobe_texture_metadata_by_texture_ids, wardrobe_texture_metadata_from_rows,
    wardrobe_texture_metadata_with_tags_on,
};
pub use asset::query::{
    read_texture_blob_bytes, serving_texture_blob_by_hash, serving_textures_by_hash,
    texture_blob_by_hash, texture_by_hash,
};
pub use builtin::{
    DefaultSkin as EmbeddedDefaultSkin, by_hash as embedded_default_skin_by_hash,
    for_profile_uuid as default_skin_for_profile_uuid,
};
pub use error::{TextureError, TextureErrorKind};
pub(crate) use preview::generate_preview_object;
pub use preview::{
    TEXTURE_PREVIEW_CACHE_CONTROL, TexturePreviewBytes, TexturePreviewLookup,
    current_texture_preview_url, texture_preview_by_hash, texture_preview_for_texture,
};
// Test hook: only the crate's dev-dependency on itself enables `test-support`, so the
// release build never exposes it.
#[cfg(feature = "test-support")]
pub use preview::clear_texture_byte_caches_for_tests;
pub use types::{
    DeletedMinecraftTexture, MinecraftTextureMetadata, MinecraftTextureMetadataSource,
    MinecraftTextureTagInfo, MinecraftTextureUploaderInfo, MinecraftWardrobeTextureMetadata,
    PublicTextureLibraryTextureMetadata, StoredTexture, StoredWardrobeTexture, TextureBlob,
    TextureBlobBytes, TextureEvidenceSnapshot, TextureImageUrlAudience, TextureListCursor,
    TextureReportInfo, TextureReportUserInfo, WardrobeRegistrationResult,
};
pub use upload::processing::{TextureProcessingResult, process_texture_file, sanitize_png_texture};
pub use validation::normalize_texture_display_name;

pub(crate) use asset::deletion::{
    TEXTURE_TRANSACTIONS, delete_all_assets_for_user_on, delete_all_textures_for_profile_on,
};
pub(crate) use asset::maintenance::cleanup_texture_blob_if_unreferenced;
pub(crate) use shared::{
    TEXTURE_CACHE_CONTROL, TEXTURE_IMAGE_CACHE_CONTROL, ensure_upload_allowed,
    invalidate_profile_texture_caches, invalidate_texture_hash_caches, is_valid_texture_hash,
};

pub use shared::texture_site_image_url;

pub use crate::db::repository::minecraft_texture_repo::{
    AdminTextureLibraryListFilter, TextureListPosition,
};
pub use crate::db::repository::minecraft_texture_report_repo::AdminTextureReportListFilter;
pub use asset::deletion::{
    delete_texture, delete_texture_for_profile, delete_texture_for_profile_unchecked,
    delete_textures_by_hash,
};
pub use library::catalog::{
    copy_public_texture_to_wardrobe, get_public_texture_library_texture,
    list_public_texture_library_cursor,
};
pub use library::report_state;
pub use library::report_state::{
    Decision as ReportDecision, Effect as ReportEffect, Event as ReportEvent,
    Refusal as ReportRefusal, State as ReportState, Transition as ReportTransition,
};
pub(crate) use library::reports::inherit_pending_reports_for_content_on;
pub use library::reports::reject_texture_library_report;
pub use library::reports::{
    accept_texture_library_report, create_texture_library_report, get_admin_texture_library_report,
    list_admin_texture_library_reports_cursor,
};
pub use library::review::{approve_texture_library_texture, withdraw_texture_library_submission};
pub use library::review::{
    delete_texture_library_texture, get_admin_texture_library_texture,
    list_admin_texture_library_textures_cursor, reject_texture_library_texture,
    submit_texture_library_review, unpublish_texture_library_texture,
};
pub use library::tags::{
    create_texture_library_tag, delete_texture_library_tag, list_texture_library_tags,
    list_texture_library_tags_paginated, update_texture_library_tag,
};
pub use shared::DeletedTextureLibraryTexture;
pub use shared::MinecraftTextureTagMutationResult;
pub use shared::UnpublishedTextureLibraryTexture;
pub use shared::{parse_skin_model, parse_texture_type};
pub use upload::multipart::{
    ReceivedMultipartTextureUpload, TextureUploadFieldSet, receive_multipart_texture_upload,
};
pub use upload::{
    authenticate_texture_access, register_bound_textures_in_wardrobe, store_texture,
    store_wardrobe_texture, write_multipart_texture_field_to_file,
};
pub use wardrobe::{
    WardrobeTextureListFilter, bind_wardrobe_texture_to_profile, delete_wardrobe_texture,
    list_wardrobe_textures_cursor, replace_wardrobe_texture_tags, update_wardrobe_texture_metadata,
    wardrobe_texture_display_name, wardrobe_texture_metadata_from_writer,
};
