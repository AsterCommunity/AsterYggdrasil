use serde::Serialize;

use crate::db::repository::minecraft_profile_texture_repo;
use crate::db::repository::minecraft_texture_repo;
use crate::services::user::profile::AvatarInfo;
use aster_yggdrasil_model::entities::minecraft_profile;
use aster_yggdrasil_model::types::{
    yggdrasil::MinecraftTextureLibraryStatus, yggdrasil::MinecraftTextureModel,
    yggdrasil::MinecraftTextureReportReason, yggdrasil::MinecraftTextureReportStatus,
    yggdrasil::MinecraftTextureType,
};

/// Cursor of texture listings and searches: the last item of the previous
/// page. Send `value`, `id` and (for searches) `rank` back as
/// `after_updated_at`, `after_id` and `after_rank`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct TextureListCursor {
    /// `updated_at` of the last item.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub value: chrono::DateTime<chrono::Utc>,
    /// Id of the last item, the tie breaker.
    pub id: i64,
    /// Relevance tier of the last item, present only when the listing has a
    /// search query `q`: 3 display name, 2 tag, 1 uploader name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<i64>,
}

impl TextureListCursor {
    /// Parses the `after_*` query parameters of a texture listing: all absent
    /// for the first page, otherwise `after_updated_at` and `after_id`, plus
    /// `after_rank` exactly when the listing has a search query.
    pub fn parse_after(
        searching: bool,
        after_updated_at: Option<chrono::DateTime<chrono::Utc>>,
        after_id: Option<i64>,
        after_rank: Option<i64>,
    ) -> crate::errors::Result<Option<minecraft_texture_repo::TextureListPosition>> {
        let invalid = |message: &str| {
            crate::errors::AsterError::validation_error_code(
                crate::api::error_code::AsterErrorCode::ValidationCursorInvalid,
                message,
            )
        };
        match (after_updated_at, after_id, after_rank, searching) {
            (None, None, None, _) => Ok(None),
            (Some(updated_at), Some(id), rank, searching) => {
                if id <= 0 {
                    return Err(invalid("after_id must be a positive integer"));
                }
                match (rank, searching) {
                    (None, false) => Ok(Some(minecraft_texture_repo::TextureListPosition {
                        updated_at,
                        id,
                        rank: None,
                    })),
                    (Some(rank), true) if rank >= 0 => {
                        Ok(Some(minecraft_texture_repo::TextureListPosition {
                            updated_at,
                            id,
                            rank: Some(rank),
                        }))
                    }
                    (Some(_), true) => Err(invalid("after_rank must not be negative")),
                    (None, true) => Err(invalid("a search cursor requires after_rank")),
                    (Some(_), false) => Err(invalid("after_rank requires a search query q")),
                }
            }
            _ => Err(invalid(
                "texture cursor requires both after_updated_at and after_id",
            )),
        }
    }
}

impl From<minecraft_texture_repo::TextureListPosition> for TextureListCursor {
    fn from(position: minecraft_texture_repo::TextureListPosition) -> Self {
        Self {
            value: position.updated_at,
            id: position.id,
            rank: position.rank,
        }
    }
}

/// Where a profile's texture metadata came from: a texture actually bound to
/// the profile, or the built-in default skin substituted for a missing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MinecraftTextureMetadataSource {
    /// A texture binding stored on the profile itself.
    Bound,
    /// The embedded default skin standing in for an unbound slot.
    Default,
}

/// A profile texture binding joined with its owning profile and wardrobe asset.
#[derive(Debug, Clone)]
pub struct StoredTexture {
    /// The profile-to-texture binding row (which slot this texture fills).
    pub texture: minecraft_profile_texture_repo::ProfileTexture,
    /// The Minecraft profile the binding belongs to.
    pub profile: minecraft_profile::Model,
    /// The wardrobe texture asset the binding points at.
    pub wardrobe_texture: minecraft_texture_repo::TextureAsset,
}

/// A wardrobe-owned texture asset without any profile binding attached.
#[derive(Debug, Clone)]
pub struct StoredWardrobeTexture {
    /// The stored texture asset row.
    pub texture: minecraft_texture_repo::TextureAsset,
}

/// Which texture byte and preview URLs a metadata projection carries.
///
/// Both audiences carry site-scoped URLs: the panel must never load the
/// launcher protocol pair under `/api/yggdrasil`. They differ in who judges
/// the request: the public library pair goes through the public serving
/// judgment (active binding or published round) on the hash-keyed image
/// route, while the admin projection must render textures in every review
/// state, so it carries the site-scoped authenticated pair judged by the
/// admin capability instead of the public serving judgment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureImageUrlAudience {
    /// The public texture library: site-scoped public image/preview URLs
    /// (`/api/v1/texture-images/{hash}`, `/api/v1/pub/texture-previews/…`).
    PublicLibrary,
    /// The admin texture library: site-scoped authenticated URLs
    /// (`/api/v1/admin/textures/{id}/image|preview`).
    Admin,
}

/// Serialized metadata for the texture currently bound to a profile slot.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct MinecraftTextureMetadata {
    /// Texture binding row id.
    pub id: i64,
    /// Wardrobe texture asset id the binding points at.
    pub texture_id: i64,
    /// Internal asset name assigned at upload time.
    pub name: String,
    /// Optional user-facing name; falls back to [`Self::name`] when unset.
    pub display_name: Option<String>,
    /// Owning Minecraft profile row id.
    pub profile_id: i64,
    /// Owning profile's UUID in the unhyphenated 32-char form Yggdrasil uses
    /// as the player identifier.
    pub profile_uuid: String,
    /// Profile name at the time this metadata was built.
    pub profile_name: String,
    /// SHA-256 hash of the texture PNG, lowercase hex (64 chars); doubles as
    /// the content address used in texture URLs and de-duplication.
    pub hash: String,
    /// Which body slot this texture fills (skin or cape).
    pub texture_type: MinecraftTextureType,
    /// Skin arm model (`default`/`slim`); irrelevant for capes.
    pub texture_model: MinecraftTextureModel,
    /// Image width in pixels.
    pub width: i32,
    /// Image height in pixels.
    pub height: i32,
    /// Encoded PNG size in bytes.
    pub file_size: i64,
    /// MIME type; always `image/png` for accepted uploads.
    pub mime_type: String,
    /// Site-scoped public image URL for the texture bytes
    /// (`/api/v1/texture-images/{hash}`); never a launcher protocol route.
    pub url: String,
    /// Rendered preview image URL, if a preview has been generated.
    pub preview_url: Option<String>,
    /// Whether this metadata describes a real binding or a default-skin
    /// stand-in.
    pub source: MinecraftTextureMetadataSource,
    /// When the binding was created (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// When the binding was last updated (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Metadata for a texture sitting in a user's wardrobe, including its public
/// library submission state and tags.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct MinecraftWardrobeTextureMetadata {
    /// Wardrobe texture asset row id.
    pub id: i64,
    /// Internal asset name assigned at upload time.
    pub name: String,
    /// Optional user-facing name; falls back to [`Self::name`] when unset.
    pub display_name: Option<String>,
    /// SHA-256 hash of the texture PNG, lowercase hex (64 chars).
    pub hash: String,
    /// Which body slot this texture fills (skin or cape).
    pub texture_type: MinecraftTextureType,
    /// Skin arm model (`default`/`slim`); irrelevant for capes.
    pub texture_model: MinecraftTextureModel,
    /// Lifecycle state of the asset's submission to the public texture library.
    pub library_status: MinecraftTextureLibraryStatus,
    /// Latest review round for this texture; review decisions address this
    /// id (`None` when the texture never joined the library).
    pub library_round_id: Option<i64>,
    /// Reviewer note attached when the library submission was approved or
    /// rejected; `None` while unreviewed.
    pub library_review_note: Option<String>,
    /// When the asset was submitted to the library, if it was.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub library_submitted_at: Option<chrono::DateTime<chrono::Utc>>,
    /// When a moderator decided on the library submission, if one has.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub library_reviewed_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Library tags attached to this texture.
    pub tags: Vec<MinecraftTextureTagInfo>,
    /// Image width in pixels.
    pub width: i32,
    /// Image height in pixels.
    pub height: i32,
    /// Encoded PNG size in bytes.
    pub file_size: i64,
    /// MIME type; always `image/png` for accepted uploads.
    pub mime_type: String,
    /// Site-scoped authenticated image URL for the texture bytes
    /// (`/api/v1/me/wardrobe/textures/{id}/image`).
    pub url: String,
    /// Rendered preview image URL, if a preview has been generated.
    pub preview_url: Option<String>,
    /// When the asset was uploaded (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// When the asset was last updated (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Publicly displayable information about the user who uploaded a library
/// texture; omits internal identifiers.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct MinecraftTextureUploaderInfo {
    /// Uploader's user row id.
    pub id: i64,
    /// Uploader's account username.
    pub username: String,
    /// Random public UUID (unhyphenated 32-char hex) identifying the user in
    /// external contexts instead of the internal row id.
    pub public_uuid: String,
    /// Display name shown on the site.
    pub name: String,
    /// Avatar image metadata for the uploader.
    pub avatar: AvatarInfo,
}

/// Metadata for a texture listed in the public texture library.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct PublicTextureLibraryTextureMetadata {
    /// Wardrobe texture asset row id.
    pub id: i64,
    /// Internal asset name assigned at upload time.
    pub name: String,
    /// Optional user-facing name; falls back to [`Self::name`] when unset.
    pub display_name: Option<String>,
    /// SHA-256 hash of the texture PNG, lowercase hex (64 chars).
    pub hash: String,
    /// Which body slot this texture fills (skin or cape).
    pub texture_type: MinecraftTextureType,
    /// Skin arm model (`default`/`slim`); irrelevant for capes.
    pub texture_model: MinecraftTextureModel,
    /// Lifecycle state of the asset's submission to the public texture library.
    pub library_status: MinecraftTextureLibraryStatus,
    /// Latest review round for this texture; review decisions address this
    /// id (`None` when the texture never joined the library).
    pub library_round_id: Option<i64>,
    /// Reviewer note attached when the library submission was approved or
    /// rejected; `None` while unreviewed.
    pub library_review_note: Option<String>,
    /// When the asset was submitted to the library, if it was.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub library_submitted_at: Option<chrono::DateTime<chrono::Utc>>,
    /// When a moderator decided on the library submission, if one has.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub library_reviewed_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Library tags attached to this texture.
    pub tags: Vec<MinecraftTextureTagInfo>,
    /// Who uploaded the texture, when the uploader should be shown publicly.
    pub uploader: Option<MinecraftTextureUploaderInfo>,
    /// Image width in pixels.
    pub width: i32,
    /// Image height in pixels.
    pub height: i32,
    /// Encoded PNG size in bytes.
    pub file_size: i64,
    /// MIME type; always `image/png` for accepted uploads.
    pub mime_type: String,
    /// Site-scoped public image URL for the texture bytes
    /// (`/api/v1/texture-images/{hash}`); never a launcher protocol route.
    pub url: String,
    /// Rendered preview image URL, if a preview has been generated.
    pub preview_url: Option<String>,
    /// When the asset was uploaded (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// When the asset was last updated (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Minimal public identity of a user involved in a texture report (reporter
/// or handling admin).
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct TextureReportUserInfo {
    /// Random public UUID (unhyphenated 32-char hex) identifying the user.
    pub public_uuid: String,
    /// Display name shown on the site.
    pub name: String,
}

/// Content evidence captured when a texture report was filed; survives
/// deletion of the texture asset and its stored blob.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct TextureEvidenceSnapshot {
    /// Current texture asset the report targets; re-pointed to the new asset
    /// when an unresolved report inherits re-uploaded content.
    pub texture_id: i64,
    /// Account id that owned the reported texture.
    pub owner_user_id: i64,
    /// Owner identity when the account still exists.
    pub owner: Option<TextureReportUserInfo>,
    /// SHA-256 hash of the texture PNG, lowercase hex (64 chars).
    pub hash: String,
    /// Which body slot the texture fills (skin or cape).
    pub texture_type: MinecraftTextureType,
    /// Skin arm model (`default`/`slim`); irrelevant for capes.
    pub texture_model: MinecraftTextureModel,
    /// Wardrobe display name at filing time, when one existed.
    pub display_name: Option<String>,
    /// Admin-scoped evidence image URL when the moderation bytes may be
    /// retained (Admin audience only); absent for public/reporter responses.
    pub image_url: Option<String>,
}

/// A public-library texture report with its moderation state and participants.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct TextureReportInfo {
    /// Report row id.
    pub id: i64,
    /// Current target texture asset id; pending reports re-point this when
    /// they inherit re-uploaded or resubmitted content.
    pub texture_id: i64,
    /// Publication round this report targets, absent on unresolvable legacy rows.
    pub round_id: Option<i64>,
    /// Categorized reason the reporter selected.
    pub reason: MinecraftTextureReportReason,
    /// Free-form explanation supplied by the reporter, if any.
    pub message: Option<String>,
    /// Moderation lifecycle state (pending/handled).
    pub status: MinecraftTextureReportStatus,
    /// Note left by the handling admin; hidden from the reporter unless the
    /// API chooses to expose it.
    pub admin_note: Option<String>,
    /// Reported texture metadata, when the live texture still exists.
    pub texture: Option<PublicTextureLibraryTextureMetadata>,
    /// Content evidence captured at filing time; present after texture deletion.
    pub texture_snapshot: TextureEvidenceSnapshot,
    /// Who filed the report, when resolvable.
    pub reporter: Option<TextureReportUserInfo>,
    /// Admin who handled the report, once handled.
    pub handler: Option<TextureReportUserInfo>,
    /// When the report was handled (UTC), if handled.
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub handled_at: Option<chrono::DateTime<chrono::Utc>>,
    /// When the report was filed (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// When the report was last updated (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// A library tag that can be attached to public texture library entries.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(all(debug_assertions, feature = "openapi"), derive(utoipa::ToSchema))]
pub struct MinecraftTextureTagInfo {
    /// Tag row id.
    pub id: i64,
    /// Tag label shown to users.
    pub name: String,
    /// CSS color used when rendering the tag.
    pub color: String,
    /// Position of the tag in ordering; lower values sort first.
    pub sort_order: i32,
    /// When the tag was created (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// When the tag was last updated (UTC).
    #[cfg_attr(all(debug_assertions, feature = "openapi"), schema(value_type = String))]
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Reference to a texture blob in object storage, addressed by content hash.
#[derive(Debug, Clone)]
pub struct TextureBlob {
    /// Object-storage key of the blob (hash-prefix path, `.png` extension).
    pub storage_key: String,
}

/// Raw texture blob bytes ready to serve, resolved through the in-process
/// LRU (see [`read_texture_blob_bytes`](crate::services::texture::asset::query::read_texture_blob_bytes)).
#[derive(Debug, Clone)]
pub struct TextureBlobBytes {
    /// PNG payload of the texture.
    pub bytes: actix_web::web::Bytes,
    /// Response `Content-Type` as reported by object storage.
    pub content_type: String,
}

/// A profile texture binding that was deleted, together with its owner.
#[derive(Debug, Clone)]
pub struct DeletedMinecraftTexture {
    /// The binding row as it looked right before deletion.
    pub texture: minecraft_profile_texture_repo::ProfileTexture,
    /// The profile the deleted binding belonged to.
    pub profile: minecraft_profile::Model,
}

/// Counters produced when migrating legacy per-profile texture rows into
/// wardrobe-owned textures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WardrobeRegistrationResult {
    /// Number of existing profile texture bindings inspected.
    pub scanned_bindings: u64,
    /// Bindings whose texture row was newly converted into a wardrobe texture.
    pub converted_textures: u64,
    /// Bindings re-pointed at the wardrobe texture after conversion.
    pub rebound_bindings: u64,
    /// Duplicate texture rows (same hash) that were merged away.
    pub removed_duplicate_textures: u64,
}
