//! The one multipart upload reader shared by the Yggdrasil protocol upload and
//! the wardrobe upload: field dispatch, PNG content-type check, bounded temp
//! file write, and the required-file check live here once.

use actix_multipart::Multipart;
use futures::StreamExt;
use std::path::PathBuf;

use crate::runtime::{AppConfigRuntimeState, RuntimeConfigRuntimeState};
use crate::services::texture::{TextureError, TextureErrorKind, parse_skin_model};
use aster_yggdrasil_model::types::yggdrasil::{
    MinecraftTextureModel, MinecraftTextureType, MinecraftTextureVisibility,
};

/// Which multipart fields the upload form accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureUploadFieldSet {
    /// The Yggdrasil protocol form: `model` and `file`. Every other field is
    /// drained, as the protocol endpoint always tolerated extra fields.
    Protocol,
    /// The wardrobe form: additionally `visibility` and `name`/`display_name`.
    Wardrobe,
}

/// A validated multipart upload: the parsed form fields and the temp file
/// holding the PNG bytes. The caller owns the file and cleans it up.
pub struct ReceivedMultipartTextureUpload {
    /// Parsed `model` field (forced to default for capes).
    pub texture_model: MinecraftTextureModel,
    /// Parsed `visibility` field; private for the protocol form.
    pub visibility: MinecraftTextureVisibility,
    /// Parsed `name`/`display_name` field; `None` for the protocol form.
    pub display_name: Option<String>,
    /// Temp file with the uploaded PNG bytes.
    pub file_path: PathBuf,
}

/// Reads the texture upload form: validates the PNG content type, streams the
/// file into a bounded temp file, and parses the form fields of `fields`.
pub async fn receive_multipart_texture_upload<S>(
    state: &S,
    mut payload: Multipart,
    texture_type: MinecraftTextureType,
    fields: TextureUploadFieldSet,
) -> std::result::Result<ReceivedMultipartTextureUpload, TextureError>
where
    S: AppConfigRuntimeState + RuntimeConfigRuntimeState,
{
    let policy = state.runtime_config().yggdrasil();
    let mut texture_model = MinecraftTextureModel::Default;
    let mut visibility = MinecraftTextureVisibility::Private;
    let mut display_name = None;
    let mut file_path = None;
    let mut field_count = 0_u64;
    tracing::debug!(
        texture_type = ?texture_type,
        fields = ?fields,
        max_texture_upload_bytes = policy.max_texture_upload_bytes,
        "receiving texture upload multipart payload"
    );

    while let Some(field) = payload.next().await {
        field_count = field_count.saturating_add(1);
        let mut field = field.map_err(|error| {
            TextureError::with_detail(
                TextureErrorKind::InvalidPng,
                format!("Invalid multipart payload: {error}"),
            )
        })?;
        let field_name = field.name().map(ToOwned::to_owned);
        match (fields, field_name.as_deref()) {
            (_, Some("file")) => {
                if !is_png_field(&field) {
                    tracing::debug!(field_count, "texture upload rejected non-png file field");
                    return Err(TextureError::new(TextureErrorKind::InvalidContentType));
                }
                let path = texture_upload_temp_path(state);
                tracing::debug!(field_count, "writing texture upload file field");
                super::write_multipart_texture_field_to_file(
                    &mut field,
                    &path,
                    policy.max_texture_upload_bytes,
                )
                .await?;
                file_path = Some(path);
            }
            (_, Some("model")) => {
                tracing::debug!(field_count, "reading texture upload model field");
                let text = read_small_text_field(&mut field).await?;
                texture_model = parse_skin_model(Some(&text))?;
                tracing::debug!(
                    field_count,
                    texture_model = ?texture_model,
                    "parsed texture upload model field"
                );
            }
            (TextureUploadFieldSet::Wardrobe, Some("visibility")) => {
                tracing::debug!(field_count, "reading wardrobe texture visibility field");
                let text = read_small_text_field(&mut field).await?;
                visibility =
                    MinecraftTextureVisibility::parse_form_value(&text).ok_or_else(|| {
                        TextureError::with_detail(
                            TextureErrorKind::InvalidDimensions,
                            "Invalid texture visibility.",
                        )
                    })?;
                tracing::debug!(
                    field_count,
                    visibility = ?visibility,
                    "parsed wardrobe texture visibility field"
                );
            }
            (TextureUploadFieldSet::Wardrobe, Some("name") | Some("display_name")) => {
                tracing::debug!(field_count, "reading wardrobe texture display name field");
                display_name = Some(read_small_text_field(&mut field).await?);
            }
            (_, _) => {
                tracing::debug!(
                    field_count,
                    field = field_name.as_deref().unwrap_or("<unnamed>"),
                    "draining ignored texture upload multipart field"
                );
                drain_field(&mut field).await?
            }
        }
    }

    if texture_type == MinecraftTextureType::Cape {
        texture_model = MinecraftTextureModel::Default;
    }

    let Some(file_path) = file_path else {
        tracing::debug!(
            field_count,
            "texture upload rejected because file field is missing"
        );
        return Err(TextureError::new(TextureErrorKind::MissingFile));
    };
    tracing::debug!(
        field_count,
        texture_type = ?texture_type,
        texture_model = ?texture_model,
        visibility = ?visibility,
        has_display_name = display_name.is_some(),
        "received texture upload multipart payload"
    );
    Ok(ReceivedMultipartTextureUpload {
        texture_model,
        visibility,
        display_name,
        file_path,
    })
}

async fn read_small_text_field(
    field: &mut actix_multipart::Field,
) -> std::result::Result<String, TextureError> {
    let bytes = field.bytes(128).await.map_err(|_| {
        TextureError::with_detail(
            TextureErrorKind::InvalidDimensions,
            "Multipart text field is too large.",
        )
    })?;
    let bytes = bytes.map_err(|error| {
        TextureError::with_detail(
            TextureErrorKind::InvalidPng,
            format!("Invalid multipart text field: {error}"),
        )
    })?;
    let text = String::from_utf8(bytes.to_vec()).map_err(|error| {
        TextureError::with_detail(
            TextureErrorKind::InvalidDimensions,
            format!("Multipart text field is not UTF-8: {error}"),
        )
    })?;
    tracing::debug!(len = text.len(), "read texture upload text multipart field");
    Ok(text)
}

async fn drain_field(field: &mut actix_multipart::Field) -> std::result::Result<(), TextureError> {
    let mut chunk_count = 0_u64;
    while let Some(chunk) = field.next().await {
        chunk.map_err(|error| {
            TextureError::with_detail(
                TextureErrorKind::InvalidPng,
                format!("Invalid multipart field: {error}"),
            )
        })?;
        chunk_count = chunk_count.saturating_add(1);
    }
    tracing::debug!(chunk_count, "drained texture upload multipart field");
    Ok(())
}

fn texture_upload_temp_path(state: &impl AppConfigRuntimeState) -> std::path::PathBuf {
    std::path::PathBuf::from(aster_forge_utils::paths::runtime_temp_file_path(
        &state.config().server.temp_dir,
        &format!("texture-upload-{}.png", uuid::Uuid::new_v4().simple()),
    ))
}

fn is_png_field(field: &actix_multipart::Field) -> bool {
    field
        .content_type()
        .map(|mime| mime.type_().as_str() == "image" && mime.subtype().as_str() == "png")
        .unwrap_or(false)
}
